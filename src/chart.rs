//! One chart cell: price pane, indicator panes, axes, crosshair, drawings.

use crate::extras::{self, Tag};
use crate::motion;
use crate::theme::{bold, mono, ui_font, Palette, BUY, SELL};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};
use egui_phosphor::regular as icon;
use openview::core::{Bar, Source, TIMEFRAMES};
use openview::draw::{self, Anchor, Drawing, Prim, Tool};
use openview::custom::{self, Custom};
use openview::indicators::{by_id, Art, Output, Style, Zone};
use openview::overlays::{self, Range};
use openview::smc::Smc;
use openview::state::{ChartType, Pane};

/// Set from the settings each frame: chart times in UTC.
pub static UTC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The narrowest price axis; long prices make it wider.
const AXIS_W: f32 = 86.0;
const AXIS_W_NARROW: f32 = 56.0;
/// From one indicator name to the next on a touch screen.
const LEGEND_FINGER: f32 = 30.0;
const TIME_H: f32 = 22.0;

/// Empty bars right of the newest one at first: room for the level and Fib tags, as on
/// a TradingView chart with its labels on the right.
const ROOM: f32 = 46.0;

/// A chart narrower than this writes prices without their names on the axis.
const NARROW: f32 = 500.0;

/// Per-cell view state that is not saved.

/// Empty bars kept right of the newest one: `ROOM`, but a third of the chart at the most.
fn room(width: f32, bar_w: f32) -> f32 {
    (width / bar_w / 3.0).floor().clamp(0.0, ROOM)
}

pub struct View {
    /// Pixels per bar, and the value it eases toward.
    pub bar_w: f32,
    pub bar_w_to: f32,
    /// Empty bars to the right of the newest one (negative: scrolled back).
    pub offset: f32,
    /// The offset this view set for itself; the person has not panned while `offset` equals it.
    auto: f32,
    /// Pixels left of the price axis that a zoom keeps still.
    anchor: f32,
    /// Bars per second the chart keeps sliding after a flick.
    fling: f32,
    /// Vertical pixels of the drag in progress.
    lifted: f32,
    /// Manual price range; None follows the visible bars.
    pub manual: Option<(f64, f64)>,
    /// Bars shown in replay mode.
    pub replay: Option<usize>,
    /// Each drawing as last painted: its handles and strokes, for grabbing.
    hits: Vec<(Vec<(f32, f32)>, Vec<Prim>)>,
    grab: Option<Grab>,
    /// Waiting for a click on the bar replay starts from.
    pub pick: bool,
    pub playing: bool,
    pub studies: Vec<Output>,
    pub dirty: bool,
    /// First and one-past-last candle on screen.
    pub visible: (usize, usize),
    /// Swing zones, swing Fibonacci and automatic key levels.
    pub range: Option<Range>,
    pub fib: Option<(usize, usize, f64, f64)>,
    pub ext: Option<([usize; 3], f64, f64, f64)>,
    pub levels: [Option<f64>; 7],
    /// The day those came from.
    pub day: Option<Bar>,
    /// Breaks of structure, order blocks and gaps, and named swing points.
    pub breaks: Vec<Zone>,
    pub blocks: Vec<Zone>,
    pub gaps: Vec<Zone>,
    pub swings: Vec<(usize, f64, bool, &'static str)>,
    /// Per study: crossover marks or divergence lines, and the RSI signal line.
    pub notes: Vec<Note>,
    /// When this symbol and timeframe appeared, for the fade-in.
    pub born: std::time::Instant,
    /// When the chart was last waiting for history, so the progress bar can fade out.
    waiting: Option<std::time::Instant>,
    /// The source said it has no candles, so the fade-in must start again when some come.
    empty: bool,
}

impl Default for View {
    fn default() -> Self {
        View { bar_w: 8.0, bar_w_to: 8.0, offset: ROOM, auto: ROOM, anchor: 0.0, fling: 0.0, lifted: 0.0, manual: None, replay: None, pick: false, playing: false, studies: Vec::new(), dirty: true, visible: (0, 0), range: None, fib: None, levels: [None; 7], day: None, ext: None, breaks: Vec::new(), blocks: Vec::new(), gaps: Vec::new(), swings: Vec::new(), notes: Vec::new(), born: std::time::Instant::now(), waiting: None, empty: false, hits: Vec::new(), grab: None }
    }
}

impl View {
    pub fn reset(&mut self) {
        *self = View::default();
    }
    /// Back to the newest candle, default zoom and automatic price scale.
    pub fn home(&mut self) {
        self.bar_w_to = 8.0;
        self.anchor = 0.0;
        self.offset = ROOM;
        self.auto = ROOM;
        self.fling = 0.0;
        self.manual = None;
    }
    pub fn zoom(&mut self, factor: f32, anchor: f32) {
        self.anchor = anchor;
        self.bar_w_to = (self.bar_w_to * factor).clamp(1.0, 60.0);
    }
    /// `locks`: candles of other timeframes (by `TIMEFRAMES` index) for studies locked to one.
    pub fn recompute(&mut self, pane: &Pane, bars: &[Bar], smc: &Smc, customs: &[Custom], locks: &[(usize, &[Bar])]) {
        let shown = &bars[..self.replay.unwrap_or(bars.len()).min(bars.len())];
        self.studies = pane
            .studies
            .iter()
            .map(|s| {
                // Support / Resistance locked to a timeframe uses that timeframe's own candles,
                // so its numbers stay the same on every chart.
                let lock = (!s.hidden_on(pane.tf)).then(|| openview::indicators::pivot_lock_of(&s.id, &s.params)).flatten();
                match lock.and_then(|tf| locks.iter().find(|l| l.0 == tf)) {
                    Some((_, candles)) if !candles.is_empty() && !shown.is_empty() && s.id == "smc" => openview::indicators::smc_output(shown, Some(candles), &s.params),
                    Some((_, candles)) if !candles.is_empty() && !shown.is_empty() => openview::indicators::sr_locked(shown, candles, &s.params),
                    _ => openview::study::run(customs, s, shown, pane.tf),
                }
            })
            .collect();
        self.range = overlays::swing_range(shown, smc.range_len);
        self.fib = overlays::swing_fib(shown, smc.fib_deviation, smc.fib_depth);
        self.ext = overlays::swing_ext(shown, smc.fib_deviation, smc.fib_depth);
        let zones = |id: &str, params: &[usize]| {
            let p: Vec<f64> = params.iter().map(|&v| v as f64).collect();
            by_id(id).map(|i| i.run(shown, &p).zones).unwrap_or_default()
        };
        // Switched-off items keep their last shapes so they can fade out.
        if smc.bos.on || smc.choch.on {
            self.breaks = zones("bos", &[smc.bos_len, smc.swing_structure_len]);
        }
        if smc.order_blocks.on {
            self.blocks = zones("orderblocks", &[smc.ob_len, smc.ob_show]);
        }
        if smc.fvg.on {
            self.gaps = zones("fvg", &[smc.fvg_show]);
        }
        if smc.swings.on {
            self.swings = overlays::swing_labels(shown, smc.swing_len);
        }
        self.notes = pane.studies.iter().zip(&self.studies).map(|(s, o)| Note::of(&s.id, o, shown)).collect();
        self.dirty = false;
    }
}

/// A drawing being dragged: one point of it, or all of it.
struct Grab {
    drawing: usize,
    point: Option<usize>,
    from: Vec<Anchor>,
}

/// What a study shows besides its series.
#[derive(Default)]
pub struct Note {
    crosses: Vec<(usize, bool)>,
    divergences: Vec<(usize, usize, bool)>,
}
impl Note {
    fn of(id: &str, o: &Output, bars: &[Bar]) -> Note {
        let mut n = Note::default();
        match (id, o.plots.as_slice()) {
            ("ema_cross" | "sma_cross", [fast, slow, ..]) => n.crosses = overlays::crosses(&fast.values, &slow.values),
            ("rsi", [rsi, ..]) => {
                n.divergences = overlays::divergences(bars, &rsi.values);
            }
            _ => {}
        }
        n
    }
}

/// What the person did on the chart this frame.
pub enum Action {
    Focus,
    RemoveStudy(usize),
    EditStudy(usize),
    RemoveCompare,
    ToolDone,
    Volume(f64),
    MoveTicket([f32; 2]),
    MoveTags([f32; 2]),
    AddAlert(f64),
    OpenSettings,
    Trade(crate::app::trade::Ask),
    ToggleStudy(usize),
    HideFib(bool),
    OpenFib,
    FibFill,
}

/// What a MetaTrader chart can trade.
pub struct Trade {
    pub positions: Vec<openview::mt5::Position>,
    pub volume: f64,
    pub step: f64,
    /// Money per lot per 1.0 move; 0 until the terminal has said.
    pub per_unit: f64,
}

pub struct Ctx<'a> {
    pub pal: Palette,
    /// Candles of the timeframes that locked studies use, by `TIMEFRAMES` index.
    pub locks: Vec<(usize, &'a [Bar])>,
    pub hide_tags: bool,
    pub hide_ticket: bool,
    pub ticket_at: Option<[f32; 2]>,
    pub tags_at: Option<[f32; 2]>,
    pub bars: &'a [Bar],
    pub compare: Option<&'a [Bar]>,
    pub drawings: &'a mut Vec<Drawing>,
    pub selected: &'a mut Option<usize>,
    pub pending: &'a mut Vec<Anchor>,
    pub tool: Option<Tool>,
    pub magnet: bool,
    pub alerts: Vec<f64>,
    /// How much of the history has arrived, 0 to 1, where the source says.
    pub loading: Option<f32>,
    pub active: bool,
    pub index: usize,
    pub smc: &'a Smc,
    pub custom: &'a [Custom],
    /// Hand-set key levels; 0 keeps the automatic one.
    pub levels: [f64; 6],
    /// Draw the grid lines.
    pub grid: bool,
    /// Show the pivot table.
    pub table: bool,
    pub bid_ask: Option<(f64, f64)>,
    /// Change since the day (or 24 h) open, in percent.
    pub change: Option<f64>,
    pub trade: Option<Trade>,
    /// Why there will be no candles, when the source has said.
    pub nodata: Option<&'a str>,
}

/// `clamp` that gives the middle instead of a panic when there is no room.
fn within(v: f32, lo: f32, hi: f32) -> f32 {
    if lo > hi {
        (lo + hi) / 2.0
    } else {
        v.clamp(lo, hi)
    }
}

pub fn decimals(p: f64) -> usize {
    let a = p.abs();
    if a >= 1000.0 {
        2
    } else if a >= 10.0 {
        3
    } else if a >= 0.1 {
        5
    } else {
        8
    }
}
pub fn price(p: f64) -> String {
    format!("{p:.*}", decimals(p))
}
fn compact(v: f64) -> String {
    let a = v.abs();
    if a >= 1e9 {
        format!("{:.2}B", v / 1e9)
    } else if a >= 1e6 {
        format!("{:.2}M", v / 1e6)
    } else if a >= 1e4 {
        format!("{:.2}K", v / 1e3)
    } else if a >= 100.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.*}", if a >= 1.0 { 2 } else { 5 })
    }
}

/// Local time label for an axis or the crosshair.
pub fn time_label(t: i64, tf: i64, full: bool) -> String {
    use chrono::TimeZone;
    let zone = if UTC.load(std::sync::atomic::Ordering::Relaxed) { chrono::FixedOffset::east_opt(0) } else { chrono::Local.timestamp_opt(t, 0).single().map(|d| *d.offset()) };
    let Some(d) = zone.and_then(|z| z.timestamp_opt(t, 0).single()) else { return String::new() };
    let f = if tf >= 86400 {
        if full { "%a %d %b %Y" } else { "%d %b %y" }
    } else if full {
        "%a %d %b  %H:%M"
    } else {
        "%d %b %H:%M"
    };
    d.format(f).to_string()
}

/// Fractional bar index of a time; extrapolates with the timeframe outside the data.
fn index_of(bars: &[Bar], tf: i64, t: i64) -> f32 {
    let n = bars.len();
    if n == 0 {
        return 0.0;
    }
    if t >= bars[n - 1].t {
        return (n - 1) as f32 + (t - bars[n - 1].t) as f32 / tf as f32;
    }
    if t <= bars[0].t {
        return (t - bars[0].t) as f32 / tf as f32;
    }
    match bars.binary_search_by_key(&t, |b| b.t) {
        Ok(i) => i as f32,
        Err(i) => (i - 1) as f32 + (t - bars[i - 1].t) as f32 / (bars[i].t - bars[i - 1].t) as f32,
    }
}
fn time_of(bars: &[Bar], tf: i64, i: f32) -> i64 {
    let n = bars.len();
    if n == 0 {
        return 0;
    }
    if i >= (n - 1) as f32 {
        bars[n - 1].t + ((i - (n - 1) as f32) * tf as f32) as i64
    } else if i <= 0.0 {
        bars[0].t + (i * tf as f32) as i64
    } else {
        let (a, f) = (i.floor() as usize, i.fract());
        bars[a].t + ((bars[a + 1].t - bars[a].t) as f32 * f) as i64
    }
}

fn heikin(bars: &[Bar]) -> Vec<Bar> {
    let mut out: Vec<Bar> = Vec::with_capacity(bars.len());
    for b in bars {
        let c = (b.o + b.h + b.l + b.c) / 4.0;
        let o = out.last().map(|p| (p.o + p.c) / 2.0).unwrap_or((b.o + b.c) / 2.0);
        out.push(Bar { o, c, h: b.h.max(o).max(c), l: b.l.min(o).min(c), ..*b });
    }
    out
}

/// Candles in the progress bar.
const STEPS: usize = 20;

/// Grey candles that pulse, and a bar made of candles that fills as history arrives.
/// `progress` is None where the source does not say how far it is.
fn skeleton(ui: &egui::Ui, painter: &egui::Painter, rect: Rect, pal: Palette, id: egui::Id, progress: Option<f32>) {
    let t = ui.input(|i| i.time) as f32;
    let count = ((rect.width() - 40.0) / 14.0).max(1.0) as usize;
    for i in 0..count {
        let k = i as f32;
        let mid = rect.center().y + (k * 0.21).sin() * rect.height() * 0.16 + (k * 0.57).sin() * rect.height() * 0.05;
        let tall = 14.0 + (k * 1.7).sin().abs() * 34.0;
        let glow = 0.35 + 0.25 * (t * 3.0 - k * 0.12).sin();
        let body = Rect::from_center_size(pos2(rect.left() + 24.0 + k * 14.0, mid), vec2(8.0, tall));
        painter.rect_filled(body, 2.0, pal.line.gamma_multiply(glow + 0.3));
        painter.vline(body.center().x, body.top() - 8.0..=body.bottom() + 8.0, Stroke::new(1.0, pal.line.gamma_multiply(glow + 0.3)));
    }
    // Eases towards what has really arrived, so it never jumps.
    let shown = ui.ctx().animate_value_with_time(id.with("loaded"), progress.unwrap_or(0.0), 0.25);
    let base = rect.bottom() - 30.0;
    for k in 0..STEPS {
        let at = k as f32;
        let x = rect.center().x + (at - (STEPS - 1) as f32 / 2.0) * 11.0;
        let rise = |n: f32| n * 0.7 + (n * 1.3).sin() * 4.0;
        let (open, close) = (base - rise(at), base - rise(at + 1.0) - 5.0);
        let body = Rect::from_x_y_ranges(x - 3.5..=x + 3.5, open.min(close)..=open.max(close) + 4.0);
        let fill = match progress {
            Some(_) => (shown * STEPS as f32 - at).clamp(0.0, 1.0),
            // Unknown: a soft wave runs along the empty candles.
            None => (t * 2.5 - at * 0.3).sin().max(0.0) * 0.6,
        };
        painter.rect_filled(body, 1.5, pal.panel2);
        if fill > 0.0 {
            let [from, to] = crate::theme::chart_soft(if ui.visuals().dark_mode { 0.0 } else { 1.0 });
            let color = from.lerp_to_gamma(to, at / (STEPS - 1) as f32);
            // Each candle grows up from its foot.
            let grown = Rect::from_x_y_ranges(body.x_range(), body.bottom() - body.height() * fill..=body.bottom());
            painter.rect_filled(grown, 1.5, color.gamma_multiply(fill));
            painter.vline(x, grown.top() - 3.0 * fill..=grown.bottom() + 3.0 * fill, Stroke::new(1.0, color.gamma_multiply(fill)));
        }
    }
    let label = match progress {
        Some(_) => format!("Loading candles  {:.0}%", shown * 100.0),
        None => "Loading candles".to_string(),
    };
    painter.text(pos2(rect.center().x, base - 38.0), Align2::CENTER_CENTER, label, ui_font(12.0), pal.mute);
    ui.ctx().request_repaint();
}

fn rgba(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// A drawing's words, in its own size, weight, alignment and backing.
fn label(p: &egui::Painter, at: Pos2, text: &str, look: draw::Look, ink: Color32, right: f32) {
    let font = if look.bold { bold(look.size) } else { ui_font(look.size) };
    crate::theme::need_glyphs(p.ctx(), text);
    let words = p.layout_no_wrap(text.to_string(), font, ink);
    let size = words.size();
    let shift = match look.align {
        1 => size.x / 2.0,
        2 => size.x,
        _ if at.x + size.x > right => size.x,
        _ => 0.0,
    };
    let min = pos2(at.x - shift, at.y - 2.0 - size.y);
    if let Some(back) = look.back {
        p.rect_filled(Rect::from_min_size(min, size).expand2(vec2(6.0, 3.0)), 6.0, rgba(back));
    }
    p.galley(min, words, ink);
}

/// What a pasted script draws besides its lines.
/// `behind` paints what belongs under the candles and lines; otherwise what lies on top.
/// A pivot point's full name and colours (line, text, diamond), as on the person's
/// TradingView chart: maroon resistance, yellow pivot, blue support. Dark themes get
/// lighter shades of the same colours.
fn pivot_look(label: &str, light: bool) -> (String, Color32, Color32, Color32) {
    let rgb = Color32::from_rgb;
    let orange = rgb(245, 124, 0);
    match label.as_bytes().first() {
        Some(b'R') => {
            let (line, ink) = if light { (rgb(122, 31, 45), rgb(142, 35, 70)) } else { (rgb(214, 70, 92), rgb(240, 106, 128)) };
            (format!("RESISTANCE #{}", &label[1..]), line, ink, orange)
        }
        Some(b'S') => {
            let (line, ink) = if light { (rgb(11, 90, 121), rgb(13, 90, 156)) } else { (rgb(63, 169, 214), rgb(93, 182, 240)) };
            (format!("SUPPORT #{}", &label[1..]), line, ink, rgb(30, 136, 229))
        }
        _ => ("PIVOT POINT".into(), rgb(238, 194, 73), orange, orange),
    }
}

fn paint_art(p: &egui::Painter, art: &[Art], behind: bool, x: &dyn Fn(f64) -> f32, y: &dyn Fn(f64) -> f32, half: f32) {
    let area = p.clip_rect();
    let at = |q: (f64, f64)| pos2(x(q.0), y(q.1));
    for a in art.iter().filter(|a| behind == matches!(a, Art::Back(_) | Art::Fill { .. } | Art::Box { .. })) {
        match a {
            Art::Back(colors) => {
                for (i, c) in colors.iter().enumerate() {
                    let Some(c) = c else { continue };
                    let mid = x(i as f64);
                    if mid >= area.left() - half * 2.0 && mid <= area.right() + half * 2.0 {
                        let step = (x(1.0) - x(0.0)) / 2.0;
                        p.rect_filled(Rect::from_x_y_ranges(mid - step..=mid + step, area.y_range()), 0.0, rgba(*c));
                    }
                }
            }
            Art::Fill { a, b, colors } => {
                for i in 1..a.len().min(b.len()).min(colors.len()) {
                    let (Some(c), true) = (colors[i], [a[i - 1], a[i], b[i - 1], b[i]].iter().all(|v| v.is_finite())) else { continue };
                    let (l, r) = (x(i as f64 - 1.0), x(i as f64));
                    if r < area.left() || l > area.right() {
                        continue;
                    }
                    let quad = vec![pos2(l, y(a[i - 1])), pos2(r, y(a[i])), pos2(r, y(b[i])), pos2(l, y(b[i - 1]))];
                    p.add(Shape::convex_polygon(quad, rgba(c), Stroke::NONE));
                }
            }
            Art::Box { a, b, fill, border, text, ink, halign } => {
                let r = Rect::from_two_pos(at(*a), at(*b));
                if let Some(c) = fill {
                    p.rect_filled(r, 0.0, rgba(*c));
                }
                if let Some(c) = border {
                    p.rect_stroke(r, 0.0, Stroke::new(1.0, rgba(*c)), StrokeKind::Inside);
                }
                // Text only where the box is tall enough to hold it.
                if !text.is_empty() && r.height() >= 12.0 {
                    let (spot, align) = match halign {
                        -1 => (r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER),
                        1 => (r.right_center() - vec2(4.0, 0.0), Align2::RIGHT_CENTER),
                        _ => (r.center(), Align2::CENTER_CENTER),
                    };
                    p.text(spot, align, text, ui_font(13.0), rgba(*ink));
                }
            }
            Art::Line { a, b, color, width, left, right } => {
                let (mut from, mut to) = (at(*a), at(*b));
                if from.x > to.x {
                    std::mem::swap(&mut from, &mut to);
                }
                let slope = if (to.x - from.x).abs() > 0.5 { (to.y - from.y) / (to.x - from.x) } else { 0.0 };
                if *left {
                    from = pos2(area.left(), from.y - (from.x - area.left()) * slope);
                }
                if *right {
                    to = pos2(area.right(), to.y + (area.right() - to.x) * slope);
                }
                p.line_segment([from, to], Stroke::new(width.clamp(0.5, 6.0), rgba(*color)));
            }
            Art::Text { at: q, text, ink, back, side } => {
                let point = at(*q);
                if !area.expand(40.0).contains(point) {
                    continue;
                }
                let g = p.layout_no_wrap(text.clone(), mono(11.0), rgba(*ink));
                let box_ = Rect::from_center_size(point - vec2(0.0, f32::from(*side) * (g.size().y / 2.0 + 7.0)), g.size() + vec2(8.0, 4.0));
                if let Some(c) = back {
                    p.rect_filled(box_, 3.0, rgba(*c));
                }
                p.galley(box_.min + vec2(4.0, 2.0), g, rgba(*ink));
            }
            Art::Tint { .. } | Art::Candles(_) | Art::Note(_) => {}
        }
    }
}

/// A plot whose colour changes from bar to bar.
#[allow(clippy::too_many_arguments)]
fn tinted(p: &egui::Painter, values: &[f64], colors: &[Option<[u8; 4]>], from: usize, to: usize, x: impl Fn(usize) -> f32, s: Scale, style: Style, half: f32, width: f32, dash: u8) {
    for i in from..to.min(values.len()).min(colors.len()) {
        let Some(c) = colors[i].map(rgba) else { continue };
        if !values[i].is_finite() {
            continue;
        }
        match style {
            Style::Histogram => {
                let base = s.y(0.0f64.clamp(s.lo, s.hi));
                let top = s.y(values[i]);
                p.rect_filled(Rect::from_x_y_ranges(x(i) - half..=x(i) + half, top.min(base)..=top.max(base)), 0.0, c);
            }
            Style::Line if i > 0 && values[i - 1].is_finite() => {
                extras::stroked(p, vec![pos2(x(i - 1), s.y(values[i - 1])), pos2(x(i), s.y(values[i]))], Stroke::new(width, c), dash);
            }
            Style::Line => {}
            Style::Marks => {
                p.circle_filled(pos2(x(i), s.y(values[i])), half.clamp(1.5, 3.5), c);
            }
        }
    }
}

fn tint(o: &Output, plot: usize) -> Option<&[Option<[u8; 4]>]> {
    o.art.iter().find_map(|a| match a {
        Art::Tint { plot: k, colors } if *k == plot => Some(colors.as_slice()),
        _ => None,
    })
}

/// Value scale of one pane.
#[derive(Clone, Copy)]
struct Scale {
    lo: f64,
    hi: f64,
    top: f32,
    bottom: f32,
    log: bool,
}
impl Scale {
    fn f(&self, v: f64) -> f64 {
        if self.log {
            v.max(1e-12).ln()
        } else {
            v
        }
    }
    fn y(&self, v: f64) -> f32 {
        let (a, b) = (self.f(self.lo), self.f(self.hi));
        let k = if b > a { (self.f(v) - a) / (b - a) } else { 0.5 };
        self.bottom - (self.bottom - self.top) * k as f32
    }
    fn value(&self, y: f32) -> f64 {
        let (a, b) = (self.f(self.lo), self.f(self.hi));
        let v = a + (b - a) * ((self.bottom - y) / (self.bottom - self.top)) as f64;
        if self.log {
            v.exp()
        } else {
            v
        }
    }
    /// Round grid values.
    fn ticks(&self, n: usize) -> Vec<f64> {
        let span = self.hi - self.lo;
        if !(span > 0.0) || !span.is_finite() {
            return Vec::new();
        }
        let raw = span / n.max(1) as f64;
        let mag = 10f64.powf(raw.log10().floor());
        let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag);
        let mut v = (self.lo / step).ceil() * step;
        let mut out = Vec::new();
        while v <= self.hi && out.len() < 50 {
            out.push(v);
            v += step;
        }
        out
    }
}

/// The least height of an indicator's own pane.
const PANE_LEAST: f32 = 28.0;

/// The height of each indicator pane in a chart `avail` tall: the share the person set, else
/// the standard one. The price pane keeps at least 80.
fn pane_heights(set: &[Option<f32>], avail: f32) -> Vec<f32> {
    if set.is_empty() {
        return Vec::new();
    }
    let n = set.len() as f32;
    // A short chart (a phone on its side) leaves the price pane most of the height.
    let standard = if avail < 360.0 { (avail * 0.34 / n).min(avail * 0.2).max(PANE_LEAST) } else { (avail * 0.5 / n).min(avail * 0.2).max(40.0) };
    let mut high: Vec<f32> = set.iter().map(|h| h.map_or(standard, |h| (h * avail).max(PANE_LEAST))).collect();
    let (sum, room) = (high.iter().sum::<f32>(), (avail - 80.0).max(PANE_LEAST * n));
    if sum > room {
        high.iter_mut().for_each(|h| *h *= room / sum);
    }
    high
}

/// Move the edge over pane `k` by `by`: what one side loses the other gets. `spare` is how much
/// the price pane, above the first one, can give.
fn move_edge(high: &mut [f32], k: usize, by: f32, spare: f32) {
    let up = if k == 0 { spare } else { high[k - 1] - PANE_LEAST };
    let by = by.min(high[k] - PANE_LEAST).max(-up.max(0.0));
    high[k] -= by;
    if k > 0 {
        high[k - 1] += by;
    }
}

fn range(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    let (lo, hi) = values.filter(|v| v.is_finite()).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    if lo > hi {
        None
    } else if lo == hi {
        Some((lo - 1.0, hi + 1.0))
    } else {
        Some((lo, hi))
    }
}

fn tag(painter: &egui::Painter, at: Pos2, text: &str, fill: Color32, ink: Color32) {
    let galley = painter.layout_no_wrap(text.to_string(), mono(11.0), ink);
    let r = Rect::from_min_size(pos2(at.x, at.y - 9.0), vec2(galley.size().x + 10.0, 18.0));
    painter.rect_filled(r, 3.0, fill);
    painter.galley(pos2(r.left() + 5.0, r.center().y - galley.size().y / 2.0), galley, ink);
}

#[allow(clippy::too_many_arguments)]
fn series(painter: &egui::Painter, values: &[f64], from: usize, to: usize, x: impl Fn(usize) -> f32, s: Scale, color: Color32, style: Style, half: f32, width: f32, dash: u8) {
    match style {
        Style::Line => {
            let mut run: Vec<Pos2> = Vec::new();
            for i in from..to.min(values.len()) {
                if values[i].is_finite() {
                    run.push(pos2(x(i), s.y(values[i])));
                } else if run.len() > 1 {
                    extras::stroked(painter, std::mem::take(&mut run), Stroke::new(width, color), dash);
                } else {
                    run.clear();
                }
            }
            if run.len() > 1 {
                extras::stroked(painter, run, Stroke::new(width, color), dash);
            }
        }
        Style::Histogram => {
            let base = s.y(0.0f64.clamp(s.lo, s.hi));
            for i in from..to.min(values.len()) {
                if values[i].is_finite() {
                    let y = s.y(values[i]);
                    let r = Rect::from_x_y_ranges(x(i) - half..=x(i) + half, y.min(base)..=y.max(base));
                    painter.rect_filled(r, 0.0, color.gamma_multiply(0.6));
                }
            }
        }
        Style::Marks => {
            let d = half.clamp(1.0, 2.0);
            for i in from..to.min(values.len()) {
                let v = values[i];
                if !v.is_finite() {
                    continue;
                }
                let same = |j: usize| values.get(j).is_some_and(|w| *w == v);
                if i > 0 && same(i - 1) {
                    painter.line_segment([pos2(x(i - 1), s.y(v)), pos2(x(i), s.y(v))], Stroke::new(1.0, color.gamma_multiply(0.7)));
                } else if !same(i + 1) {
                    painter.circle_filled(pos2(x(i), s.y(v)), d, color.gamma_multiply(0.8));
                }
            }
        }
    }
}

pub fn show(ui: &mut egui::Ui, rect: Rect, pane: &mut Pane, view: &mut View, cx: Ctx) -> Vec<Action> {
    let mut actions = Vec::new();
    let pal = cx.pal;
    let mut painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, pal.panel);
    let ctx = ui.ctx().clone();
    let id = egui::Id::unique(("chart", cx.index));
    let total = view.replay.unwrap_or(cx.bars.len()).min(cx.bars.len());
    let raw = &cx.bars[..total];
    if !raw.is_empty() && std::mem::take(&mut view.empty) {
        view.born = std::time::Instant::now();
    }
    let shown = motion::entered(&ctx, view.born.elapsed().as_secs_f32(), 0.45);
    painter.multiply_opacity(0.15 + 0.85 * shown);
    if cx.active {
        painter.hline(rect.x_range().shrink(rect.width() * 0.35), rect.top() + 1.5, Stroke::new(3.0, pal.accent));
    }
    let tf = TIMEFRAMES[pane.tf].2;
    let load = ui.scope_id().with(("load", cx.index, &pane.symbol.name, pane.tf));
    if !raw.is_empty() {
        let gone = view.waiting.map_or(1.0, |t| t.elapsed().as_secs_f32() / 0.35);
        if gone < 1.0 {
            let mut fading = ui.painter_at(rect);
            fading.multiply_opacity(1.0 - gone);
            skeleton(ui, &fading, rect, pal, load, Some(1.0));
        }
    } else {
        match cx.nodata {
            // An answer, not a wait: nothing here moves, so nothing asks for a repaint.
            Some(_) => {
                view.empty = true;
                view.waiting = None;
                let source = match pane.symbol.src {
                    Source::Binance => "Binance",
                    Source::Mt5 => "MetaTrader 5",
                };
                // Both lines wrap, so a small chart shows them whole.
                let lines = [(format!("{source} has no candles for this timeframe"), bold(14.0), pal.ink), ("Try a smaller timeframe.".to_string(), ui_font(12.0), pal.mute)].map(|(text, font, ink)| {
                    let mut job = egui::text::LayoutJob::simple(text, font, ink, (rect.width() - 24.0).max(60.0));
                    job.halign = egui::Align::Center;
                    painter.layout_job(job)
                });
                let mut y = rect.center().y - lines.iter().map(|g| g.size().y + 6.0).sum::<f32>() / 2.0;
                for g in lines {
                    let high = g.size().y;
                    painter.galley(pos2(rect.center().x, y), g, pal.ink);
                    y += high + 6.0;
                }
            }
            None => {
                view.born = std::time::Instant::now();
                view.waiting = Some(view.born);
                skeleton(ui, &ui.painter_at(rect), rect, pal, load, cx.loading);
            }
        }
        painter.text(rect.left_top() + vec2(34.0, 8.0), Align2::LEFT_TOP, &pane.symbol.name, bold(14.0), pal.ink);
        if ui.interact(rect, ui.scope_id().with(("cell", cx.index)), Sense::click()).clicked() {
            actions.push(Action::Focus);
        }
        return actions;
    }
    if view.dirty {
        view.recompute(pane, cx.bars, cx.smc, cx.custom, &cx.locks);
    }
    let ha;
    let bars: &[Bar] = if pane.kind == ChartType::HeikinAshi {
        ha = heikin(raw);
        &ha
    } else {
        raw
    };

    // Wide enough for the longest tag. Counted in characters, so it does not move with each tick.
    let narrow = rect.width() < NARROW;
    let prefix = if narrow { 0 } else if cx.smc.extremes.on { "High ".len() } else { "Ask ".len() };
    let alert = if narrow { 0 } else { "Alert ".len() };
    let chars = cx.alerts.iter().map(|&a| alert + price(a).len()).chain(bars.last().map(|b| prefix + price(b.c).len())).max().unwrap_or(0);
    let axis_w = (painter.layout_no_wrap("0".repeat(chars), mono(11.0), pal.mute).size().x + 12.0).max(if narrow { AXIS_W_NARROW } else { AXIS_W });
    let plot_right = (rect.right() - axis_w).max(rect.left());
    let width = (plot_right - rect.left()).max(50.0);
    // Oscillator panes under the price pane.
    let subs: Vec<usize> = pane
        .studies
        .iter()
        .enumerate()
        .filter(|(i, s)| *i < view.studies.len() && !s.hidden_on(pane.tf) && custom::info(cx.custom, &s.id).is_some_and(|d| !d.1))
        .map(|(i, _)| i)
        .collect();
    let avail = rect.height() - TIME_H;
    let sub_h = pane_heights(&subs.iter().map(|&i| pane.studies[i].height).collect::<Vec<_>>(), avail);
    let price_bottom = (rect.bottom() - TIME_H - sub_h.iter().sum::<f32>()).max(rect.top() + 80.0);
    // Where each pane starts, and where the last one ends.
    let mut sub_y = vec![price_bottom];
    for h in &sub_h {
        sub_y.push(sub_y[sub_y.len() - 1] + h);
    }
    let main = Rect::from_min_max(rect.min, pos2(plot_right, price_bottom));
    let plot = Rect::from_min_max(rect.min, pos2(plot_right, rect.bottom() - TIME_H));
    let resp = ui.interact(plot, ui.scope_id().with(("plot", cx.index)), Sense::click_and_drag());
    // The edge over each pane drags: that pane takes from the one above it, or gives to it.
    let mut edge_lit = None;
    for k in 0..subs.len() {
        let edge = Rect::from_x_y_ranges(rect.x_range(), sub_y[k] - 4.0..=sub_y[k] + 4.0);
        let res = ui.interact(edge, id.with(("pane-edge", k)), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
        if res.hovered() || res.dragged() {
            edge_lit = Some(k);
        }
        if res.double_clicked() {
            subs.iter().for_each(|&i| pane.studies[i].height = None);
        } else if let Some(p) = res.interact_pointer_pos().filter(|_| res.dragged()) {
            let mut next = sub_h.clone();
            move_edge(&mut next, k, p.y - sub_y[k], price_bottom - rect.top() - 80.0);
            for (&i, h) in subs.iter().zip(next) {
                pane.studies[i].height = Some(h / avail.max(1.0));
            }
            ctx.request_repaint();
        }
    }
    let axis = Rect::from_min_max(pos2(plot_right, rect.top()), pos2(rect.right(), price_bottom));
    let axis_resp = ui.interact(axis, ui.scope_id().with(("axis", cx.index)), Sense::click_and_drag());

    // As on TradingView: the wheel zooms about the right edge, Ctrl+wheel about the
    // pointer, Shift+wheel slides.
    let time_axis = Rect::from_min_max(pos2(rect.left(), rect.bottom() - TIME_H), pos2(plot_right, rect.bottom()));
    let time_resp = ui.interact(time_axis, ui.scope_id().with(("time", cx.index)), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| plot.contains(*p) && resp.contains_pointer());
    let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
    if let Some(p) = hover {
        if pinch != 1.0 {
            view.zoom(pinch, plot_right - p.x);
        }
        if scroll.y != 0.0 {
            view.zoom((scroll.y * 0.0025).exp(), 0.0);
        }
        view.offset -= scroll.x / view.bar_w;
    }
    if time_resp.contains_pointer() && scroll.y != 0.0 {
        view.zoom((scroll.y * 0.0025).exp(), 0.0);
    }
    if time_resp.dragged() {
        view.zoom((time_resp.drag_delta().x * 0.006).exp(), 0.0);
    }
    if time_resp.double_clicked() {
        view.home();
    }
    if (view.bar_w - view.bar_w_to).abs() > 0.001 {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        let still = ctx.global_style().animation_time <= 0.0;
        let next = if still { view.bar_w_to } else { view.bar_w + (view.bar_w_to - view.bar_w) * (1.0 - (-22.0 * dt).exp()) };
        view.offset += view.anchor / next - view.anchor / view.bar_w;
        view.bar_w = next;
        ui.ctx().request_repaint();
    } else {
        view.bar_w = view.bar_w_to;
    }
    if view.fling != 0.0 {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        view.offset += view.fling * dt;
        view.fling *= (-4.5 * dt).exp();
        if view.fling.abs() * view.bar_w < 12.0 {
            view.fling = 0.0;
        }
        ui.ctx().request_repaint();
    }
    let n = bars.len();
    if view.offset == view.auto {
        // A narrow chart keeps less room, or it would open on a handful of candles.
        view.offset = room(width, view.bar_w);
        view.auto = view.offset;
    }
    view.offset = view.offset.clamp(-(n as f32 - 5.0).max(0.0), (width / view.bar_w - 5.0).max(0.0));
    let bw = view.bar_w;
    let off = view.offset;
    let x = move |i: f32| plot_right - ((n as f32 - 1.0 + off - i) + 0.5) * bw;
    let index_at = move |px: f32| n as f32 - 1.0 + off - ((plot_right - px) / bw - 0.5);
    let to = (index_at(plot_right).ceil().max(0.0) as usize + 1).min(n);
    // In a pane with no room for a plot, the left edge can fall after the right one.
    let from = (index_at(rect.left()).floor().max(0.0) as usize).min(to);
    let half = (bw * 0.35).max(0.5);
    view.visible = (from, to);

    // Price scale from bars, overlays and compare line.
    let compare: Vec<f64> = match cx.compare {
        // Rebase the other symbol onto this one at the first visible bar.
        Some(other) if !other.is_empty() && from < to => {
            let at = |t: i64| match other.binary_search_by_key(&t, |b| b.t) {
                Ok(i) => Some(other[i].c),
                Err(0) => None,
                Err(i) => Some(other[i - 1].c),
            };
            let mut base = None;
            let mut v = vec![f64::NAN; n];
            for i in from..to {
                if let Some(c) = at(bars[i].t) {
                    let b = *base.get_or_insert((c, bars[i].c));
                    v[i] = b.1 * c / b.0;
                }
            }
            v
        }
        _ => Vec::new(),
    };
    let overlay_values = pane
        .studies
        .iter()
        .zip(&view.studies)
        .filter(|(s, _)| !s.hidden_on(pane.tf) && custom::info(cx.custom, &s.id).is_some_and(|d| d.1))
        .flat_map(|(_, o)| o.plots.iter().flat_map(|p| p.values.iter().skip(from).take(to.saturating_sub(from)).copied()));
    let visible = bars[from..to].iter().flat_map(|b| [b.h, b.l]);
    let (mut lo, mut hi) = range(visible.clone()).unwrap_or((0.0, 1.0));
    // Indicators may widen the scale a little, never flatten the candles.
    if let Some((a, b)) = range(overlay_values.chain(compare.iter().copied())) {
        let room = (hi - lo) * 0.3;
        lo = lo.min(a.max(lo - room));
        hi = hi.max(b.min(hi + room));
    }
    let pad = (hi - lo) * 0.07;
    let auto = (lo - pad, hi + pad * 1.6);
    let glide = |k: &str, v: f64| motion::follow(&ctx, id.with((k, &pane.symbol.name, pane.tf)), v, 14.0);
    let (lo, hi) = view.manual.unwrap_or_else(|| (glide("lo", auto.0), glide("hi", auto.1)));
    let scale = Scale { lo, hi, top: main.top(), bottom: main.bottom(), log: pane.log && lo > 0.0 };

    // Drag: pan in time and price. A clear vertical move frees the price scale.
    let drawing_tool = cx.tool.is_some();
    let press = ui.input(|i| i.pointer.press_origin());
    let under = |p: Pos2| {
        let at = (p.x, p.y);
        let handle = |h: &(f32, f32)| (h.0 - at.0).hypot(h.1 - at.1) <= 12.0;
        let selected = cx.selected.filter(|&i| view.hits.get(i).is_some_and(|d| d.0.iter().any(handle)));
        selected
            .or_else(|| view.hits.iter().rposition(|d| d.0.iter().any(handle) || draw::hit(&d.1, at)))
            .map(|i| (i, view.hits[i].0.iter().position(handle)))
    };
    if resp.drag_started_by(egui::PointerButton::Primary) && !drawing_tool {
        if let Some((i, point)) = press.and_then(under).filter(|g| g.0 < cx.drawings.len()) {
            if !cx.drawings[i].look.locked {
                view.grab = Some(Grab { drawing: i, point, from: cx.drawings[i].at.clone() });
            }
            *cx.selected = Some(i);
        }
    } else if !drawing_tool && view.grab.is_none() && hover.and_then(under).is_some() {
        ctx.set_cursor_icon(egui::CursorIcon::Grab);
    }
    let grabbing = view.grab.is_some();
    if resp.is_pointer_button_down_on() {
        view.fling = 0.0;
    }
    if resp.drag_started() {
        view.lifted = 0.0;
    }
    if resp.dragged_by(egui::PointerButton::Primary) && !drawing_tool && !grabbing {
        let d = resp.drag_delta();
        view.offset -= d.x / bw;
        view.lifted += d.y;
        let mut moved = d.y;
        if view.manual.is_none() && view.lifted.abs() > 10.0 {
            view.manual = Some((lo, hi));
            moved = view.lifted;
        }
        if let Some((a, b)) = view.manual {
            let k = moved as f64 / main.height() as f64 * (b - a);
            view.manual = Some((a + k, b + k));
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if resp.drag_stopped() && !drawing_tool && !grabbing && ctx.global_style().animation_time > 0.0 {
        // A flick keeps sliding; a slow release stays where it is.
        let speed = ui.input(|i| i.pointer.velocity().x);
        if speed.abs() > 250.0 {
            view.fling = -speed / bw;
        }
    }
    let axis_wheel = if axis_resp.contains_pointer() { scroll.y } else { 0.0 };
    if axis_resp.dragged() || axis_wheel != 0.0 {
        let k = (axis_resp.drag_delta().y as f64 * 0.005 - axis_wheel as f64 * 0.002).exp();
        let mid = (lo + hi) / 2.0;
        view.manual = Some((mid - (mid - lo) * k, mid + (hi - mid) * k));
    }
    let axis_resp = axis_resp.on_hover_cursor(egui::CursorIcon::ResizeVertical);
    if axis_resp.double_clicked() {
        view.manual = None;
    }
    if resp.clicked() || resp.drag_started() || resp.secondary_clicked() || axis_resp.clicked() {
        actions.push(Action::Focus);
    }

    // Right click: the things to do at this price.
    let held = id.with("menu-price");
    if resp.secondary_clicked() {
        if let Some(p) = resp.interact_pointer_pos().filter(|p| main.contains(*p)) {
            ctx.data_mut(|d| d.insert_temp(held, scale.value(p.y)));
        }
    }
    resp.context_menu(|ui| {
        let at: f64 = ctx.data(|d| d.get_temp(held)).unwrap_or_default();
        let item = |ui: &mut egui::Ui, glyph: &str, text: String| {
            let hit = ui.button(format!("{glyph}  {text}")).clicked();
            if hit {
                ui.close();
            }
            hit
        };
        if cx.trade.is_some() {
            if item(ui, icon::ARROW_UP, "Buy at market".into()) {
                actions.push(Action::Trade(crate::app::trade::Ask::Open { symbol: pane.symbol.name.clone(), buy: true, volume: None, sl: 0.0, tp: 0.0 }));
            }
            if item(ui, icon::ARROW_DOWN, "Sell at market".into()) {
                actions.push(Action::Trade(crate::app::trade::Ask::Open { symbol: pane.symbol.name.clone(), buy: false, volume: None, sl: 0.0, tp: 0.0 }));
            }
            ui.separator();
        }
        if at > 0.0 && item(ui, icon::BELL, format!("Alert at {}", price(at))) {
            actions.push(Action::AddAlert(at));
        }
        if at > 0.0 && item(ui, icon::COPY, format!("Copy price {}", price(at))) {
            ui.ctx().copy_text(price(at));
        }
        if item(ui, icon::ARROW_COUNTER_CLOCKWISE, "Reset chart   Alt+R".into()) {
            view.home();
        }
        if item(ui, if pane.log { icon::CHECK } else { icon::CHART_LINE_UP }, "Log scale   Alt+L".into()) {
            pane.log = !pane.log;
        }
        if item(ui, if pane.percent { icon::CHECK } else { icon::PERCENT }, "Percent scale   Alt+P".into()) {
            pane.percent = !pane.percent;
        }
        ui.separator();
        if item(ui, icon::GEAR_SIX, "Settings".into()) {
            actions.push(Action::OpenSettings);
        }
    });

    // Grid and price axis.
    let grid = Stroke::new(1.0, pal.line.gamma_multiply(if cx.grid { 0.55 } else { 0.0 }));
    let base_close = bars[from.min(n - 1)].c;
    for v in scale.ticks((main.height() / 48.0) as usize) {
        let y = scale.y(v);
        painter.hline(main.x_range(), y, grid);
        let label = if pane.percent && base_close != 0.0 { format!("{:+.2}%", (v / base_close - 1.0) * 100.0) } else { price(v) };
        painter.text(pos2(plot_right + 6.0, y), Align2::LEFT_CENTER, label, mono(11.0), pal.mute);
    }
    let every = (96.0 / bw).ceil().max(1.0) as usize;
    for i in (from..to).filter(|i| i % every == 0) {
        let px = x(i as f32);
        if px > rect.left() + 30.0 && px < plot_right - 30.0 {
            painter.vline(px, plot.y_range(), grid);
            painter.text(pos2(px, rect.bottom() - TIME_H / 2.0), Align2::CENTER_CENTER, time_label(bars[i].t, tf, false), mono(11.0), pal.mute);
        }
    }

    let clip = painter.with_clip_rect(main);
    let area = extras::Area { painter: &clip, pal, main };
    let smc = cx.smc;
    // Every item eases in and out on its own.
    let show_of = |what: &str, item: openview::smc::Item| (item, motion::presence(&ctx, id.with(what), item.on));
    let (mark, mark_in) = show_of("watermark", smc.watermark);
    if mark_in > 0.0 {
        let source = format!("{:?}", pane.symbol.src).replace("Mt5", "MetaTrader 5");
        let under = if mark.label { source } else { String::new() };
        extras::watermark(&area, &format!("{}, {}", pane.symbol.name, TIMEFRAMES[pane.tf].0), &under, extras::rgb(mark.color), mark_in);
    }
    let zone_items = [show_of("premium", smc.premium), show_of("equilibrium", smc.equilibrium), show_of("discount", smc.discount), show_of("extremes", smc.extremes)];
    if let Some(r) = view.range.filter(|_| zone_items.iter().any(|z| z.1 > 0.0)) {
        extras::zones(&area, r, x(r.start as f32), |v| scale.y(v), zone_items);
    }
    let (ext, ext_in) = show_of("fib-ext", smc.fib_ext);
    if let Some(([i, j, k], a, b, c)) = view.ext.filter(|_| ext_in > 0.0) {
        let swing = [pos2(x(i as f32), scale.y(a)), pos2(x(j as f32), scale.y(b)), pos2(x(k as f32), scale.y(c))];
        // Extension levels start at the third point.
        let from = [pos2(swing[2].x, swing[2].y)];
        let step = if smc.fib_ext_style.reverse { a - b } else { b - a };
        let end = swing[2].x + (swing[1].x - swing[0].x).abs().max(120.0);
        extras::fib(&area, &from, end, |r| c + step * r, &openview::smc::shown(&smc.fib_levels, true), |v| scale.y(v), &smc.fib_ext_style, ext.label, ext_in, Some(x(n as f32 - 1.0 + 13.0)));
        let mut p = clip.clone();
        p.multiply_opacity(ext_in);
        if smc.fib_ext_style.trend {
            p.extend(Shape::dashed_line(&swing, Stroke::new(1.0, pal.mute), 5.0, 4.0));
        }
    }
    // Structure: order blocks, gaps, breaks and swing names.
    let end_x = |z: &Zone| if z.end + 1 >= n { plot_right } else { x(z.end as f32) };
    let breaks = [(show_of("bos", smc.bos), "BOS"), (show_of("choch", smc.choch), "CHoCH")];
    let boxes = [(show_of("ob", smc.order_blocks), &view.blocks), (show_of("fvg", smc.fvg), &view.gaps)];
    for ((item, fade), zones) in boxes.into_iter().filter(|b| b.0 .1 > 0.0) {
        let mut p = clip.clone();
        p.multiply_opacity(fade);
        for z in zones.iter().filter(|z| z.end < n) {
            let r = Rect::from_x_y_ranges(x(z.start as f32)..=end_x(z), scale.y(z.top)..=scale.y(z.bottom));
            extras::zone(&p, r, extras::rgb(item.color), if item.label { z.label } else { "" }, (item.width, item.dash));
        }
    }
    for ((item, fade), name) in breaks.into_iter().filter(|b| b.0 .1 > 0.0) {
        let mut p = clip.clone();
        p.multiply_opacity(fade);
        for z in view.breaks.iter().filter(|z| z.label == name && z.end < n) {
            let y = scale.y(z.top);
            let r = Rect::from_x_y_ranges(x(z.start as f32)..=x(z.end as f32), y..=y);
            // Internal breaks are dashed, as on TradingView.
            extras::zone(&p, r, extras::rgb(item.color), if item.label { name } else { "" }, (item.width, if z.minor { 1 } else { item.dash }));
        }
    }
    let (sw, sw_in) = show_of("swings", smc.swings);
    if sw_in > 0.0 {
        let mut p = clip.clone();
        p.multiply_opacity(sw_in);
        for &(i, v, high, name) in view.swings.iter().filter(|s| s.0 >= from && s.0 < to) {
            let at = pos2(x(i as f32), scale.y(v) + if high { -9.0 } else { 9.0 });
            if sw.label {
                p.text(at, Align2::CENTER_CENTER, name, bold(11.0), extras::rgb(sw.color));
            } else {
                p.circle_filled(at, 2.5, extras::rgb(sw.color));
            }
        }
    }
    // Zones under the candles. Pivot levels of the running period also give a price tag
    // on the axis, added with the others further down.
    let mut level_tags: Vec<Tag> = Vec::new();
    let mut names: Vec<extras::Named> = Vec::new();
    let light = pal.bg.r() as u32 + pal.bg.g() as u32 + pal.bg.b() as u32 > 3 * 128;
    for (s, o) in pane.studies.iter().zip(&view.studies) {
        if !custom::info(cx.custom, &s.id).is_some_and(|d| d.1) {
            continue;
        }
        // The level before, for shading between levels.
        let mut before: Option<f32> = None;
        // The last label written: (its line's first bar, its y). A label too close above or
        // below it on the same set of lines is left out.
        let mut written = (usize::MAX, f32::NAN);
        for z in &o.zones {
            let look = s.style(o.plots.len() + usize::from(!z.bullish));
            if look.hidden {
                continue;
            }
            let own = z.color.map(extras::rgb);
            let color = look.color.map(extras::rgb).or(own).unwrap_or(if z.bullish { pal.up } else { pal.down });
            // Zones that are still open run to the price axis.
            let open = z.end + 1 >= n;
            let (a, b) = (x(z.start as f32), if open { plot_right } else { x(z.end as f32) });
            if z.level && !z.fill {
                // Pivot points, drawn like the person's TradingView levels: the running
                // period's lines reach the price axis with "◆ RESISTANCE #1 ◆" on the right.
                let y = scale.y(z.top);
                let (name, line, ink, diamond) = pivot_look(z.label, light);
                let line = look.color.map_or(line, extras::rgb);
                let ink = look.color.map_or(ink, extras::rgb);
                if open {
                    let w = look.width.unwrap_or(if z.label == "P" { 4.0 } else { 2.4 });
                    extras::stroked(&clip, vec![pos2(a, y), pos2(plot_right, y)], Stroke::new(w, line), look.dash);
                    if y > main.top() && y < main.bottom() {
                        names.push(extras::Named { x: a, y, name, ink, diamond });
                    }
                    if y > main.top() && y < main.bottom() {
                        level_tags.push(Tag { y, text: price(z.top), fill: line, ink: if z.label == "P" { Color32::BLACK } else { Color32::WHITE } });
                    }
                } else {
                    extras::stroked(&clip, vec![pos2(a, y), pos2(b, y)], Stroke::new(look.width.unwrap_or(1.4), line.gamma_multiply(0.7)), look.dash);
                }
            } else if z.level {
                let y = scale.y(z.top);
                let fill = if z.fill { before } else { None };
                let text = format!("{}({})", z.label, price(z.top));
                let show = written.0 != z.start || !((y - written.1).abs() < 13.0);
                extras::level(&clip, a..=b, y, fill, color, if show { &text } else { "" }, (look.width.unwrap_or(0.0), look.dash));
                if show {
                    written = (z.start, y);
                }
                before = Some(y);
            } else if z.top == z.bottom && matches!(z.label, "BOS" | "CHoCH") {
                // LuxAlgo's breaks: the label in the middle, above a rising break and below a
                // falling one; internal ones dashed and smaller.
                let ink = look.color.map(extras::rgb).unwrap_or(match (z.bullish, light) {
                    (true, true) => Color32::from_rgb(28, 61, 143),
                    (false, true) => Color32::from_rgb(142, 35, 70),
                    (true, false) => Color32::from_rgb(8, 153, 129),
                    (false, false) => Color32::from_rgb(242, 54, 69),
                });
                extras::structure_break(&clip, a..=x(z.end as f32), scale.y(z.top), ink, z.label, z.minor, z.bullish, look.width.unwrap_or(0.0));
            } else {
                // LuxAlgo draws its order blocks and gaps as plain boxes, with no name; swing
                // (major) order blocks fill stronger than internal ones.
                let label = if matches!(z.label, "OB" | "FVG") { "" } else { z.label };
                let r = Rect::from_x_y_ranges(a..=b, scale.y(z.top)..=scale.y(z.bottom));
                if z.label == "OB" && !z.minor {
                    clip.rect_filled(r, 0.0, color.gamma_multiply(0.45));
                } else {
                    extras::zone(&clip, r, color, label, (look.width.unwrap_or(0.0), look.dash));
                }
            }
        }
    }

    // Auto Fib over the zones and level lines, so its labels stay readable.
    let (fib, fib_in) = show_of("fib", smc.fib);
    if let Some((i, j, a, b)) = view.fib.filter(|_| fib_in > 0.0) {
        let swing = [pos2(x(i as f32), scale.y(a)), pos2(x(j as f32), scale.y(b))];
        let style = &smc.fib_style;
        let (from, to) = if style.reverse { (b, a) } else { (a, b) };
        extras::fib(&area, &swing, swing[1].x, |r| to + (from - to) * r, &openview::smc::shown(&smc.fib_levels, false), |v| scale.y(v), style, fib.label, fib_in, Some(x(n as f32 - 1.0 + 13.0)));
    }

    // The newest candle shows the real price at once: a glide would show prices that never traded.
    let last = bars[n - 1];

    // Price.
    let closes = || (from..to).map(|i| pos2(x(i as f32), scale.y(bars[i].c)));
    for (s, o) in pane.studies.iter().zip(&view.studies) {
        if custom::info(cx.custom, &s.id).is_some_and(|d| d.1) {
            paint_art(&clip, &o.art, true, &|i| x(i as f32), &|v| scale.y(v), half);
        }
    }
    match pane.kind {
        ChartType::Candles | ChartType::Hollow | ChartType::HeikinAshi | ChartType::Bars => {
            // Scripts may recolour candles; the last one that does wins.
            let recolor = view.studies.iter().flat_map(|o| &o.art).filter_map(|a| if let Art::Candles(c) = a { Some(c) } else { None }).last();
            // New history is drawn in from the left.
            let drawn = motion::entered(&ctx, view.born.elapsed().as_secs_f32(), 0.7);
            for i in from..from + ((to.saturating_sub(from)) as f32 * drawn).ceil() as usize {
                let b = &bars[i];
                let up = b.c >= b.o;
                let [color, wick, border] = recolor.and_then(|c| c.get(i).copied().flatten()).map_or(pal.candle[usize::from(!up)], |c| [rgba(c); 3]);
                let cx_ = x(i as f32).round() + 0.5;
                if pane.kind == ChartType::Bars {
                    let s = Stroke::new(1.2, color);
                    clip.vline(cx_, scale.y(b.h)..=scale.y(b.l), s);
                    clip.hline(cx_ - half..=cx_, scale.y(b.o), s);
                    clip.hline(cx_..=cx_ + half, scale.y(b.c), s);
                    continue;
                }
                let (top, bottom) = (scale.y(b.o.max(b.c)), scale.y(b.o.min(b.c)));
                clip.vline(cx_, scale.y(b.h)..=top, Stroke::new(1.0, wick));
                clip.vline(cx_, bottom..=scale.y(b.l), Stroke::new(1.0, wick));
                let body = Rect::from_x_y_ranges(cx_ - half..=cx_ + half, top..=bottom.max(top + 1.0));
                if pane.kind == ChartType::Hollow && up {
                    clip.rect_stroke(body, 0.0, Stroke::new(1.0, border), StrokeKind::Inside);
                } else {
                    clip.rect_filled(body, 0.0, color);
                    if border != color {
                        clip.rect_stroke(body, 0.0, Stroke::new(1.0, border), StrokeKind::Inside);
                    }
                }
            }
        }
        ChartType::Line => {
            clip.add(Shape::line(closes().collect(), Stroke::new(1.8, pal.accent)));
        }
        ChartType::StepLine => {
            let mut pts: Vec<Pos2> = Vec::new();
            for p in closes() {
                if let Some(last) = pts.last() {
                    pts.push(pos2(p.x, last.y));
                }
                pts.push(p);
            }
            clip.add(Shape::line(pts, Stroke::new(1.6, pal.accent)));
        }
        ChartType::Area | ChartType::Baseline => {
            let base_value = if pane.kind == ChartType::Baseline { (auto.0 + auto.1) / 2.0 } else { lo };
            let base_y = scale.y(base_value);
            let pts: Vec<Pos2> = closes().collect();
            for w in pts.windows(2) {
                let above = pane.kind == ChartType::Area || w[1].y <= base_y;
                let color = if pane.kind == ChartType::Area { pal.accent } else { pal.candle[usize::from(!above)][0] };
                if pane.kind == ChartType::Area {
                    // The theme's gradient across the chart, fading out toward the floor.
                    let [from, to] = crate::theme::chart_soft(if ui.visuals().dark_mode { 0.0 } else { 1.0 });
                    let at = |p: Pos2| from.lerp_to_gamma(to, ((p.x - main.left()) / main.width()).clamp(0.0, 1.0)).gamma_multiply(0.4);
                    let mut mesh = egui::Mesh::default();
                    for (p, c) in [(w[0], at(w[0])), (w[1], at(w[1])), (pos2(w[1].x, base_y), Color32::TRANSPARENT), (pos2(w[0].x, base_y), Color32::TRANSPARENT)] {
                        mesh.colored_vertex(p, c);
                    }
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(0, 2, 3);
                    clip.add(Shape::mesh(mesh));
                } else {
                    clip.add(Shape::convex_polygon(vec![w[0], w[1], pos2(w[1].x, base_y), pos2(w[0].x, base_y)], color.gamma_multiply(0.14), Stroke::NONE));
                }
                clip.line_segment([w[0], w[1]], Stroke::new(1.6, color));
            }
            if pane.kind == ChartType::Baseline {
                clip.hline(main.x_range(), base_y, Stroke::new(1.0, pal.mute));
            }
        }
    }

    // Overlay indicators.
    let mut ci = 0;
    for (s, o) in pane.studies.iter().zip(&view.studies) {
        if !custom::info(cx.custom, &s.id).is_some_and(|d| d.1) {
            continue;
        }
        let cross = s.id.ends_with("_cross");
        for (j, p) in o.plots.iter().enumerate() {
            let look = s.style(j);
            if look.hidden {
                ci += 1;
                continue;
            }
            // The crossover pair reads as on TradingView: thick red (fast) and yellow (slow).
            if cross && j < 2 {
                let run: Vec<Pos2> = (from..to.min(p.values.len())).filter(|&i| p.values[i].is_finite()).map(|i| pos2(x(i as f32), scale.y(p.values[i]))).collect();
                extras::stroked(&clip, run, Stroke::new(look.width.unwrap_or(2.4), look.color.map_or(pal.cross[j], extras::rgb)), look.dash);
            } else {
                match tint(o, j).filter(|_| look.color.is_none()) {
                    Some(colors) => tinted(&clip, &p.values, colors, from, to, |i| x(i as f32), scale, p.style, half, look.width.unwrap_or(1.4), look.dash),
                    None => series(&clip, &p.values, from, to, |i| x(i as f32), scale, look.color.map_or(pal.series[ci % 6], extras::rgb), p.style, half, look.width.unwrap_or(1.4), look.dash),
                }
            }
            ci += 1;
        }
    }
    for (s, o) in pane.studies.iter().zip(&view.studies) {
        if custom::info(cx.custom, &s.id).is_some_and(|d| d.1) {
            paint_art(&clip, &o.art, false, &|i| x(i as f32), &|v| scale.y(v), half);
        }
    }
    for (o, note) in view.studies.iter().zip(&view.notes) {
        for &(i, _) in note.crosses.iter().filter(|c| c.0 >= from && c.0 < to) {
            let c = pos2(x(i as f32), scale.y(o.plots[0].values[i]));
            for d in [vec2(5.0, 0.0), vec2(0.0, 5.0)] {
                clip.line_segment([c - d, c + d], Stroke::new(3.0, if pal.bg.r() > 128 { Color32::from_rgb(28, 61, 143) } else { pal.ink }));
            }
        }
    }
    if !compare.is_empty() {
        series(&clip, &compare, from, to, |i| x(i as f32), scale, pal.series[3], Style::Line, half, 1.4, 0);
    }

    // Alert levels.
    for level in &cx.alerts {
        let y = scale.y(*level);
        if y > main.top() && y < main.bottom() {
            painter.line_segment([pos2(rect.left(), y), pos2(plot_right, y)], Stroke::new(1.0, pal.series[0].gamma_multiply(0.8)));
            tag(&painter, pos2(plot_right, y), &named_price(rect.width() < NARROW, "Alert", *level), pal.series[0], pal.panel);
        }
    }

    // Key levels, then every price label on the axis, last price included.
    let level_items = [show_of("resistance", smc.resistance), show_of("pivot", smc.pivot), show_of("support", smc.support)];
    let values: [Option<f64>; 7] = std::array::from_fn(|k| cx.levels.get(k).copied().filter(|v| *v > 0.0).or(view.levels[k]));
    let mut list = extras::levels(&area, values, |v| scale.y(v), level_items, &mut names);
    extras::level_names(&painter.with_clip_rect(main), pal.bg, plot_right, names);
    let table = cx.table && smc.pivot.on && view.day.is_some();
    let shown = motion::presence(ui.ctx(), egui::Id::unique(("pivot-table", cx.index)), table);
    if let Some(d) = view.day.filter(|_| shown > 0.0) {
        extras::pivot_table(&area, d, values, shown);
    }
    let inside = |v: f64| scale.y(v) > main.top() && scale.y(v) < main.bottom();
    if smc.extremes.on {
        if let Some((lo_, hi_)) = range(visible.clone()) {
            for (name, v) in [("High", hi_), ("Low", lo_)] {
                list.push(Tag { y: scale.y(v), text: named_price(narrow, name, v), fill: pal.cross[1], ink: Color32::BLACK });
            }
        }
    }
    if let Some((bid, ask)) = cx.bid_ask.filter(|_| view.replay.is_none()) {
        for (name, v, fill) in [("Ask", ask, pal.down), ("Bid", bid, pal.accent)] {
            if inside(v) {
                list.push(Tag { y: scale.y(v), text: named_price(narrow, name, v), fill, ink: pal.panel });
            }
        }
    }
    let color = pal.candle[usize::from(last.c < last.o)][0];
    let y = scale.y(last.c);
    if inside(last.c) {
        painter.line_segment([pos2(rect.left(), y), pos2(plot_right, y)], Stroke::new(1.0, color.gamma_multiply(0.45)));
        let mut text = price(last.c);
        if let Some(c) = cx.change {
            text += &format!("\n{c:+.2}%");
        }
        // Time left in the forming candle.
        let left = last.t + tf - chrono::Utc::now().timestamp();
        if view.replay.is_none() && left > 0 && left <= tf {
            let (h, m, s) = (left / 3600, left / 60 % 60, left % 60);
            text += &if h >= 48 { format!("\n{}d {}h", h / 24, h % 24) } else if h > 0 { format!("\n{h}:{m:02}:{s:02}") } else { format!("\n{m:02}:{s:02}") };
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        list.push(Tag { y, text, fill: color, ink: pal.panel });
    }
    list.extend(level_tags);
    extras::tags(&painter, plot_right, list, main.top(), main.bottom());

    // Choosing where replay starts: what would be hidden is greyed.
    if view.pick {
        if let Some(p) = hover {
            let i = within(index_at(p.x).round(), 1.0, (n - 1) as f32);
            let at = x(i) + bw / 2.0;
            painter.rect_filled(Rect::from_min_max(pos2(at, rect.top()), pos2(plot_right, rect.bottom() - TIME_H)), 0.0, pal.bg.gamma_multiply(0.72));
            painter.vline(at, rect.top()..=rect.bottom() - TIME_H, Stroke::new(2.0, pal.accent));
            painter.text(pos2(at, rect.top() + 14.0), Align2::CENTER_CENTER, format!("{}  Replay from here", icon::SCISSORS), ui_font(12.0), pal.ink);
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                view.replay = Some(i as usize + 1);
                view.pick = false;
                view.dirty = true;
                view.offset = 12.0;
            }
        }
    }

    // Open positions: entry, stop and target lines that drag like MetaTrader's.
    if let Some(t) = cx.trade.as_ref().filter(|_| view.replay.is_none()) {
        for p in &t.positions {
            let side = if p.buy { "Buy" } else { "Sell" };
            let total = p.profit + p.swap;
            for (k, (value, color, name)) in [(p.open, pal.accent, side), (p.sl, pal.down, "SL"), (p.tp, pal.up, "TP")].into_iter().enumerate() {
                if value <= 0.0 {
                    continue;
                }
                let held = ui.scope_id().with((cx.index, "line", p.ticket, k));
                let dragged = ctx.data(|d| d.get_temp::<f32>(held));
                let y = dragged.unwrap_or_else(|| scale.y(value));
                if y < main.top() || y > main.bottom() {
                    continue;
                }
                let line = Rect::from_x_y_ranges(rect.left() + 180.0..=plot_right, y - 5.0..=y + 5.0);
                let res = ui.interact(line, held.with("hit"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
                if res.dragged() {
                    if let Some(at) = res.interact_pointer_pos() {
                        ctx.data_mut(|d| d.insert_temp(held, at.y.clamp(main.top(), main.bottom())));
                    }
                }
                if res.drag_stopped() {
                    ctx.data_mut(|d| d.remove::<f32>(held));
                    let to = scale.value(y);
                    // Dragging the entry line sets the target on the winning side and the stop on the other.
                    let (sl, tp) = match k {
                        1 => (to, p.tp),
                        2 => (p.sl, to),
                        _ if (to > p.open) == p.buy => (p.sl, to),
                        _ => (to, p.tp),
                    };
                    actions.push(Action::Trade(crate::app::trade::Ask::Modify { ticket: p.ticket, sl, tp }));
                }
                let stroke = Stroke::new(if res.hovered() || dragged.is_some() { 1.8 } else { 1.0 }, color);
                painter.line_segment([pos2(rect.left(), y), pos2(plot_right, y)], stroke);
                let text = match k {
                    0 => format!("{side} {}   {total:+.2}", crate::app::trade::lots(p.volume)),
                    _ => {
                        let at = scale.value(y);
                        let money = (at - p.open) * if p.buy { 1.0 } else { -1.0 } * p.volume * t.per_unit;
                        if t.per_unit > 0.0 { format!("{name} {}   {}{}", price(at), if money >= 0.005 { "+" } else { "" }, openview::core::money(money)) } else { format!("{name} {}", price(at)) }
                    }
                };
                let g = painter.layout_no_wrap(text, mono(11.0), pal.panel);
                let at = Rect::from_min_size(pos2(plot_right - g.size().x - 40.0, y - 9.0), vec2(g.size().x + 10.0, 18.0));
                painter.rect_filled(at, 3.0, color);
                painter.galley(at.min + vec2(5.0, (18.0 - g.size().y) / 2.0), g, pal.panel);
                if k == 0 {
                    let close = Rect::from_min_size(pos2(at.right() + 4.0, y - 9.0), vec2(18.0, 18.0));
                    let res = ui.interact(close, held.with("close"), Sense::click()).on_hover_text("Close position");
                    painter.rect_filled(close, 3.0, if res.hovered() { pal.down } else { pal.panel2 });
                    painter.text(close.center(), Align2::CENTER_CENTER, icon::X, ui_font(11.0), pal.ink);
                    if res.clicked() {
                        actions.push(Action::Trade(crate::app::trade::Ask::Close(p.ticket)));
                    }
                }
            }
        }
    }

    // Indicator panes.
    let mut readout: Vec<(Rect, Scale)> = Vec::new();
    for (k, &si) in subs.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left(), sub_y[k]), vec2(width, sub_h[k]));
        painter.hline(rect.x_range(), r.top(), Stroke::new(4.0, if edge_lit == Some(k) { pal.accent } else { pal.bg }));
        let o = &view.studies[si];
        let vals = o.plots.iter().flat_map(|p| p.values.iter().skip(from).take(to.saturating_sub(from)).copied()).chain(o.levels.iter().copied());
        let Some((mut a, mut b)) = range(vals) else { continue };
        if o.plots.iter().any(|p| p.style == Style::Histogram) {
            a = a.min(0.0);
            b = b.max(0.0);
        }
        let pad = (b - a) * 0.1;
        let s = Scale { lo: a - pad, hi: b + pad, top: r.top() + 2.0, bottom: r.bottom() - 2.0, log: false };
        let c = painter.with_clip_rect(r);
        for (k, &level) in o.levels.iter().enumerate() {
            let mut look = pane.studies[si].level_styles.get(k).copied().unwrap_or_default();
            if look.hidden {
                continue;
            }
            // TradingView's level lines are dashed unless the person picked a look.
            if look.color.is_none() && look.width.is_none() && look.dash == 0 {
                look.dash = 1;
            }
            let ink = look.color.map_or(pal.mute.gamma_multiply(0.8), extras::rgb);
            extras::stroked(&c, vec![pos2(r.left(), s.y(level)), pos2(r.right(), s.y(level))], Stroke::new(look.width.unwrap_or(1.0), ink), look.dash);
            painter.text(pos2(plot_right + 6.0, s.y(level)), Align2::LEFT_CENTER, compact(level), mono(11.0), pal.mute);
        }
        paint_art(&c, &o.art, true, &|i| x(i as f32), &|v| s.y(v), half);
        let rsi = pane.studies[si].id == "rsi";
        // TradingView fills Stochastic's band in a light blue.
        if pane.studies[si].id == "stoch" {
            if let (Some(&top), Some(&bottom)) = (o.levels.iter().max_by(|a, b| a.total_cmp(b)), o.levels.iter().min_by(|a, b| a.total_cmp(b))) {
                let band = Rect::from_x_y_ranges(r.left()..=plot_right, s.y(top)..=s.y(bottom));
                c.rect_filled(band, 0.0, Color32::from_rgb(33, 150, 243).gamma_multiply(0.08));
            }
        }
        if rsi {
            if let (Some(&top), Some(&bottom)) = (o.levels.iter().max_by(|a, b| a.total_cmp(b)), o.levels.iter().min_by(|a, b| a.total_cmp(b))) {
                let band = Rect::from_x_y_ranges(r.left()..=plot_right, s.y(top)..=s.y(bottom));
                // TradingView's RSI fills its band with a light purple.
                c.rect_filled(band, 0.0, Color32::from_rgb(126, 87, 194).gamma_multiply(0.09));
            }
        }
        for (j, p) in o.plots.iter().enumerate() {
            let look = pane.studies[si].style(j);
            if look.hidden {
                continue;
            }
            if pane.studies[si].id == "volume" && p.style == Style::Histogram {
                for i in from..to.min(p.values.len()) {
                    let col = pal.candle[usize::from(bars[i].c < bars[i].o)][0];
                    let rr = Rect::from_x_y_ranges(x(i as f32) - half..=x(i as f32) + half, s.y(p.values[i])..=s.y(0.0));
                    c.rect_filled(rr, 0.0, col.gamma_multiply(0.55));
                }
            } else if let Some(colors) = tint(o, j).filter(|_| look.color.is_none()) {
                tinted(&c, &p.values, colors, from, to, |i| x(i as f32), s, p.style, half, look.width.unwrap_or(1.4), look.dash);
            } else {
                series(&c, &p.values, from, to, |i| x(i as f32), s, look.color.map_or(pal.series[(j + si) % 6], extras::rgb), p.style, half, look.width.unwrap_or(1.4), look.dash);
            }
        }
        paint_art(&c, &o.art, false, &|i| x(i as f32), &|v| s.y(v), half);
        if let Some(note) = view.notes.get(si).filter(|_| rsi) {
            for &(a, z, bull) in note.divergences.iter().filter(|d| d.1 >= from && d.0 < to) {
                let v = &o.plots[0].values;
                let color = pal.candle[usize::from(!bull)][0];
                let (from_at, to_at) = (pos2(x(a as f32), s.y(v[a])), pos2(x(z as f32), s.y(v[z])));
                c.line_segment([from_at, to_at], Stroke::new(2.0, color));
                let dir = if bull { 1.0 } else { -1.0 };
                let at = pos2(to_at.x, (to_at.y + 14.0 * dir).clamp(r.top() + 9.0, r.bottom() - 9.0));
                c.rect_filled(Rect::from_center_size(at, vec2(32.0, 15.0)), 3.0, color);
                c.text(at, Align2::CENTER_CENTER, if bull { "Bull" } else { "Bear" }, bold(11.0), pal.panel);
            }
        }
        if o.levels.is_empty() {
            painter.text(pos2(plot_right + 6.0, r.top() + 10.0), Align2::LEFT_CENTER, compact(b), mono(11.0), pal.mute);
        }
        readout.push((r, s));
    }

    // Drawings.
    let to_px = |a: &Anchor| (x(index_of(bars, tf, a.t)), scale.y(a.p));
    let area = (main.left(), main.top(), main.right(), main.bottom());
    let pointer = ui.input(|i| i.pointer.interact_pos()).filter(|p| main.contains(*p) && (resp.hovered() || resp.dragged() || resp.clicked()));
    let snap = |p: Pos2| {
        let i = index_at(p.x);
        let mut a = Anchor { t: time_of(bars, tf, i), p: scale.value(p.y) };
        let k = i.round();
        if cx.magnet && k >= 0.0 && (k as usize) < n {
            let b = &bars[k as usize];
            let best = [b.o, b.h, b.l, b.c].into_iter().min_by(|u, v| (scale.y(*u) - p.y).abs().total_cmp(&(scale.y(*v) - p.y).abs())).unwrap_or(a.p);
            a = Anchor { t: b.t, p: best };
        }
        a
    };
    if let Some(g) = &view.grab {
        let now = ui.input(|i| i.pointer.interact_pos());
        if let (Some(now), Some(start), Some(d)) = (now, press, cx.drawings.get_mut(g.drawing)) {
            match g.point {
                Some(k) if k < d.at.len() => d.at[k] = snap(now),
                _ => {
                    let by = now - start;
                    for (a, from) in d.at.iter_mut().zip(&g.from) {
                        let p = pos2(x(index_of(bars, tf, from.t)), scale.y(from.p)) + by;
                        *a = Anchor { t: time_of(bars, tf, index_at(p.x)), p: scale.value(p.y) };
                    }
                }
            }
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if !resp.dragged() {
            view.grab = None;
        }
    }
    view.hits.clear();
    let mut shapes: Vec<(Drawing, bool)> = cx.drawings.iter().enumerate().map(|(i, d)| (d.clone(), *cx.selected == Some(i))).collect();
    if let Some(tool) = cx.tool {
        if let Some(p) = pointer {
            let at = snap(p);
            if tool == Tool::Brush {
                if resp.drag_started() {
                    cx.pending.clear();
                }
                if resp.dragged() {
                    cx.pending.push(Anchor { t: at.t, p: scale.value(p.y) });
                }
                if resp.drag_stopped() && cx.pending.len() > 1 {
                    cx.drawings.push(Drawing { tool, at: std::mem::take(cx.pending), text: String::new(), look: Default::default() });
                    actions.push(Action::ToolDone);
                }
            } else {
                // A press-drag-release places both ends of a two-point tool. The press
                // point is only known while the button is down.
                if resp.drag_started() && cx.pending.is_empty() {
                    if let Some(o) = press {
                        cx.pending.push(snap(o));
                    }
                }
                if resp.clicked() || resp.drag_stopped() {
                    cx.pending.push(at);
                    if cx.pending.len() >= tool.points() {
                        let text = if tool == Tool::Text { "Text".to_string() } else { String::new() };
                        cx.drawings.push(Drawing { tool, at: std::mem::take(cx.pending), text, look: Default::default() });
                        *cx.selected = Some(cx.drawings.len() - 1);
                        actions.push(Action::ToolDone);
                    }
                }
                let mut preview = cx.pending.clone();
                if !preview.is_empty() {
                    preview.push(at);
                }
                if !preview.is_empty() {
                    shapes.push((Drawing { tool, at: preview, text: String::new(), look: Default::default() }, true));
                }
            }
        }
        if tool == Tool::Brush && !cx.pending.is_empty() {
            shapes.push((Drawing { tool, at: cx.pending.clone(), text: String::new(), look: Default::default() }, true));
        }
    }
    let mut hit = None;
    for (i, (d, selected)) in shapes.iter().enumerate() {
        let pts: Vec<(f32, f32)> = d.at.iter().map(to_px).collect();
        let prims = draw::primitives(d, &pts, area, &cx.smc.fib_levels, &cx.smc.fib_drawn, |p| scale.y(p));
        if cx.tool.is_none() && resp.clicked() && pointer.is_some_and(|p| draw::hit(&prims, (p.x, p.y))) {
            hit = Some(i);
        }
        let look = d.look;
        let rgba = |c: [u8; 4]| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
        let line = look.color.map_or(pal.accent, rgba);
        let ink = look.text.map_or(pal.ink, rgba);
        let width = look.width.clamp(0.5, 8.0);
        let stroke = |points: &[Pos2], color: Color32| match look.dash {
            1 => clip.add(Shape::Vec(Shape::dashed_line(points, Stroke::new(width, color), 7.0, 5.0))),
            2 => clip.add(Shape::Vec(Shape::dashed_line(points, Stroke::new(width, color), width.max(1.0), 3.0))),
            _ => clip.add(Shape::line(points.to_vec(), Stroke::new(width, color))),
        };
        let pt = |p: &(f32, f32)| pos2(p.0, p.1);
        for s in &prims {
            match s {
                Prim::Line(a, b) => {
                    stroke(&[pt(a), pt(b)], line);
                }
                Prim::Level(a, b, k) => {
                    stroke(&[pt(a), pt(b)], extras::rgb(cx.smc.fib_levels[*k].color));
                }
                Prim::Fill(q) | Prim::Wash(q) => {
                    clip.add(Shape::convex_polygon(q.iter().map(pt).collect(), line.gamma_multiply(0.12), Stroke::NONE));
                }
                Prim::Band(q, k) => {
                    clip.add(Shape::convex_polygon(q.iter().map(pt).collect(), extras::rgb(cx.smc.fib_levels[*k].color).gamma_multiply(0.14), Stroke::NONE));
                }
                Prim::Tag(a, t, k, before) => {
                    let (at, side) = if *before { (pos2(a.0 - 6.0, a.1 - 1.0), Align2::RIGHT_BOTTOM) } else { (pos2(a.0 + 8.0, a.1 - 1.0), Align2::LEFT_BOTTOM) };
                    clip.text(at, side, t, mono(11.0), look.text.map_or(extras::rgb(cx.smc.fib_levels[*k].color), rgba));
                }
                Prim::Path(v) => {
                    stroke(&v.iter().map(pt).collect::<Vec<_>>(), line);
                }
                Prim::Label(a, t) => {
                    // The words and price of a horizontal line always end at the right edge.
                    let look = if d.tool == Tool::HLine { draw::Look { align: 2, ..look } } else { look };
                    label(&clip, pos2(a.0, a.1), t, look, ink, plot_right);
                }
            }
        }
        // Words typed on any other drawing sit at the middle of its first two points.
        let own = cx.drawings.get(i).filter(|d| !matches!(d.tool, Tool::Text | Tool::HLine | Tool::PriceLabel) && !d.text.is_empty());
        if let (Some(d), Some(a)) = (own, pts.first()) {
            let b = pts.get(1).unwrap_or(a);
            label(&clip, pos2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), &d.text, look, ink, plot_right);
        }
        if *selected {
            for p in pts.iter().take(8) {
                clip.circle(pos2(p.0, p.1), 5.0, pal.panel, Stroke::new(1.5, pal.accent));
            }
        }
        if i < cx.drawings.len() {
            view.hits.push((pts, prims));
        }
    }
    if cx.tool.is_none() && resp.clicked() {
        *cx.selected = hit;
    }

    // Crosshair.
    let mut hovered_index = n - 1;
    if let Some(p) = hover {
        let i = index_at(p.x).round();
        let px = x(i);
        let st = Stroke::new(1.0, pal.mute.gamma_multiply(0.8));
        painter.extend(Shape::dashed_line(&[pos2(px, plot.top()), pos2(px, plot.bottom())], st, 4.0, 3.0));
        painter.extend(Shape::dashed_line(&[pos2(plot.left(), p.y), pos2(plot_right, p.y)], st, 4.0, 3.0));
        if i >= 0.0 && (i as usize) < n {
            hovered_index = i as usize;
        }
        let value = if p.y <= main.bottom() {
            Some(price(scale.value(p.y)))
        } else {
            readout.iter().find(|(r, _)| r.contains(p)).map(|(_, s)| compact(s.value(p.y)))
        };
        if let Some(v) = value {
            tag(&painter, pos2(plot_right, p.y), &v, pal.ink, pal.panel);
        }
        let label = time_label(time_of(bars, tf, i), tf, true);
        let g = painter.layout_no_wrap(label, mono(11.0), pal.panel);
        let r = Rect::from_center_size(pos2(within(px, rect.left() + 70.0, plot_right - 40.0), rect.bottom() - TIME_H / 2.0), g.size() + vec2(10.0, 4.0));
        painter.rect_filled(r, 3.0, pal.ink);
        painter.galley(r.min + vec2(5.0, 2.0), g, pal.panel);
    }

    // Legend.
    let b = bars[hovered_index];
    let color = pal.candle[usize::from(b.c < b.o)][0];
    let mut pos = rect.left_top() + vec2(10.0, 8.0);
    let title = painter.layout_no_wrap(format!("{}  {}", pane.symbol.name, TIMEFRAMES[pane.tf].0), bold(14.0), pal.ink);
    let change = if hovered_index > 0 { (b.c / bars[hovered_index - 1].c - 1.0) * 100.0 } else { 0.0 };
    let wide = rect.width() > 560.0;
    let ohlc = if wide { format!("O {}  H {}  L {}  C {}  {change:+.2}%", price(b.o), price(b.h), price(b.l), price(b.c)) } else { format!("C {}  {change:+.2}%", price(b.c)) };
    let ohlc = painter.layout_no_wrap(ohlc, mono(11.5), color);
    // A backing, so that zones and level lines do not run through the words.
    let back = pal.bg.gamma_multiply(0.82);
    let title_at = pos + vec2(24.0, 0.0);
    let ohlc_at = if wide { pos2(title_at.x + title.size().x + 12.0, pos.y + 2.0) } else { pos + vec2(0.0, 19.0) };
    let head = Rect::from_min_size(pos, vec2(24.0 + title.size().x, title.size().y));
    let line = Rect::from_min_size(ohlc_at, ohlc.size());
    for r in if wide { vec![head.union(line)] } else { vec![head, line] } {
        painter.rect_filled(r.expand2(vec2(4.0, 2.0)).intersect(main), 4.0, back);
    }
    painter.galley(title_at, title, pal.ink);
    painter.galley(ohlc_at, ohlc, color);
    if !wide {
        pos.y += 17.0;
    }
    pos.y += 22.0;

    // A grip that moves a block of the chart; it snaps to the edges and the middle.
    // The blocks stay under the title, so they never cover it.
    let area = [rect.left() + 4.0, pos.y, plot_right - rect.left() - 8.0, price_bottom - pos.y - 4.0];
    let grip = |ui: &mut egui::Ui, at: Rect, what: &str, corner: Pos2, size: Vec2| -> Option<[f32; 2]> {
        let id = ui.scope_id().with((cx.index, "grip", what));
        let res = ui.interact(at, id, Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag to move");
        let color = if res.hovered() || res.dragged() { pal.ink } else { pal.mute.gamma_multiply(0.6) };
        ui.painter().text(at.center(), Align2::CENTER_CENTER, icon::DOTS_SIX_VERTICAL, ui_font(14.0), color);
        if res.drag_started() {
            ui.data_mut(|d| d.insert_temp(id, corner));
        }
        if !res.dragged() {
            return None;
        }
        let raw: Pos2 = ui.data(|d| d.get_temp(id)).unwrap_or(corner) + res.drag_delta();
        ui.data_mut(|d| d.insert_temp(id, raw));
        Some(openview::state::snapped([raw.x, raw.y], area, [size.x, size.y], 18.0))
    };
    let place = |at: [f32; 2], size: Vec2| {
        let [x, y] = openview::state::placed(at, area, [size.x, size.y]);
        pos2(x, y)
    };

    let mut pos_y = pos.y;
    // Where the order buttons are, so that the indicator names can make way for them.
    let mut ticket: Option<Rect> = None;
    // One press to the order box: sell at bid, volume, buy at ask.
    if let (Some(t), Some((bid, ask)), false) = (&cx.trade, cx.bid_ask, cx.hide_ticket) {
        if view.replay.is_none() && rect.width() > 320.0 && area[3] >= 48.0 {
            let button = |ui: &mut egui::Ui, at: Rect, label: &str, value: f64, fill: Color32| {
                let res = ui.interact(at, ui.scope_id().with((cx.index, label)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let down = res.is_pointer_button_down_on();
                let fill = if down { fill.lerp_to_gamma(Color32::BLACK, 0.35) } else if res.hovered() { fill.lerp_to_gamma(Color32::WHITE, 0.12) } else { fill };
                let body = if down { at.shrink(2.0) } else { at };
                let p = ui.painter();
                p.rect_filled(body, 6.0, fill);
                p.text(body.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, label, bold(15.0), Color32::WHITE);
                p.text(body.center() + vec2(0.0, 10.0), Align2::CENTER_CENTER, price(value), mono(13.0), Color32::WHITE);
                res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                res.clicked()
            };
            let wide = ((plot_right - pos.x - 100.0) / 2.0).clamp(90.0, 150.0);
            let size = vec2(wide, 48.0);
            let block = vec2(size.x * 2.0 + 92.0, 48.0);
            let below = pos.y + 54.0;
            let moved = cx.ticket_at;
            let pos = moved.map_or(pos, |at| place(at, block));
            ticket = Some(Rect::from_min_size(pos, block));
            if let Some(at) = grip(ui, Rect::from_min_size(pos + vec2(block.x - 14.0, 12.0), vec2(14.0, 24.0)), "ticket", pos, block) {
                actions.push(Action::MoveTicket(at));
            }
            if button(ui, Rect::from_min_size(pos, size), "SELL", bid, SELL) {
                actions.push(Action::Trade(crate::app::trade::Ask::Open { symbol: pane.symbol.name.clone(), buy: false, volume: None, sl: 0.0, tp: 0.0 }));
            }
            let mut v = t.volume;
            let step = if t.step > 0.0 { t.step } else { 0.01 };
            let at = Rect::from_min_size(pos + vec2(size.x + 6.0, 10.0), vec2(64.0, 28.0));
            if ui.put(at, egui::DragValue::new(&mut v).speed(step).range(step..=10_000.0).max_decimals(3)).on_hover_text("Volume in lots").changed() {
                actions.push(Action::Volume(v));
            }
            if button(ui, Rect::from_min_size(pos + vec2(size.x + 76.0, 0.0), size), "BUY", ask, BUY) {
                actions.push(Action::Trade(crate::app::trade::Ask::Open { symbol: pane.symbol.name.clone(), buy: true, volume: None, sl: 0.0, tp: 0.0 }));
            }
            if moved.is_none() {
                pos_y = below;
            }
        }
    }

    pos.y = pos_y;
    // A row that would lie under the order buttons slides below them.
    let clear = |at: Pos2, wide: f32| pos2(at.x, below(ticket, at, wide));
    // The indicator names, wherever they were put.
    if !cx.hide_tags && (!pane.studies.is_empty() || pane.compare.is_some() || smc.fib.on || smc.fib_ext.on) {
        let block = vec2(220.0, 90.0);
        if let Some(at) = cx.tags_at {
            pos = place(at, block);
        }
        pos = clear(pos - vec2(8.0, 0.0), block.x) + vec2(8.0, 0.0);
        if let Some(at) = grip(ui, Rect::from_min_size(pos - vec2(8.0, 0.0), vec2(10.0, 17.0)), "tags", pos, block) {
            actions.push(Action::MoveTags(at));
        }
        pos.x += 4.0;
    }

    // Rows stand further apart under a finger, and so do their buttons.
    let finger = crate::kit::finger();
    let step = if finger { LEGEND_FINGER } else { 18.0 };
    let button = if finger { vec2(40.0, LEGEND_FINGER - 1.0) } else { vec2(24.0, 18.0) };
    // Returns (eye, settings, remove); `on` is None for rows without an eye.
    // `cover`: the indicator's group, whose colour fills behind its name.
    let dark = pal.bg.r() as u32 + pal.bg.g() as u32 + pal.bg.b() as u32 <= 3 * 128;
    let legend = |ui: &mut egui::Ui, pos: Pos2, text: String, color: Color32, edit: bool, on: Option<bool>, cover: Option<&str>| -> (bool, bool, bool) {
        let color = match cover {
            Some(g) if on != Some(false) => crate::theme::group_ink(g, dark),
            _ if on == Some(false) => pal.mute.gamma_multiply(0.6),
            _ => color,
        };
        // Long rows stop at the price scale.
        let painter = painter.with_clip_rect(Rect::from_min_max(rect.min, pos2(plot_right - 2.0, rect.bottom())));
        let g = painter.layout_no_wrap(text, mono(11.0), color);
        let row = Rect::from_min_size(pos, vec2(g.size().x + 80.0, 17.0));
        // A finger has no hover: a tap on the name shows the row's buttons, another hides them.
        let picked = finger && {
            let id = ui.scope_id().with(("legend-pick", cx.index));
            let me = pos.y as i32;
            let mut now = ui.data(|d| d.get_temp::<i32>(id));
            let name = Rect::from_min_size(pos - vec2(3.0, 6.0), vec2(g.size().x + 10.0, LEGEND_FINGER - 1.0));
            if ui.interact(name, id.with(me), Sense::click()).clicked() {
                now = (now != Some(me)).then_some(me);
                match now {
                    Some(v) => _ = ui.data_mut(|d| d.insert_temp(id, v)),
                    None => _ = ui.data_mut(|d| d.remove::<i32>(id)),
                }
            }
            now == Some(me)
        };
        let over = if finger { picked } else { ui.rect_contains_pointer(row) };
        if over {
            painter.rect_filled(row.expand(2.0), 3.0, pal.panel2);
        }
        if let Some(group) = cover {
            let fade = if on == Some(false) { 0.08 } else { 0.2 };
            painter.rect_filled(Rect::from_min_size(pos - vec2(3.0, 1.0), vec2(g.size().x + 10.0, 18.0)), 6.0, crate::theme::group_colour(group).gamma_multiply(fade));
        }
        painter.galley(pos + vec2(2.0, 1.0), g.clone(), color);
        let (mut eye, mut e, mut r) = (false, false, false);
        // A switched-off row keeps its eye in view so it can be turned back on.
        if over || on == Some(false) {
            let mut bx = pos.x + g.size().x + 8.0;
            let eye_glyph = if on == Some(false) { icon::EYE_SLASH } else { icon::EYE };
            for (glyph, verb, show, out) in [(eye_glyph, "Show or hide", on.is_some(), &mut eye), (icon::GEAR_SIX, "Settings of", edit, &mut e), (icon::X, "Remove", true, &mut r)] {
                if !show {
                    continue;
                }
                let at = Rect::from_min_size(pos2(bx, pos.y - if finger { 6.0 } else { 0.0 }), button);
                let res = ui.interact(at, ui.scope_id().with((cx.index, pos.y as i32, glyph)), Sense::click());
                if finger {
                    painter.rect_filled(at.shrink(2.0), 6.0, pal.panel2);
                }
                painter.text(at.center(), Align2::CENTER_CENTER, glyph, ui_font(if finger { 16.0 } else { 12.0 }), if res.hovered() { pal.ink } else { pal.mute });
                res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{verb} {}", g.text())));
                *out = res.clicked();
                bx += button.x;
            }
        }
        (eye, e, r)
    };
    // Names stop at the bottom of the price area instead of running into the panes below.
    let full = |pos: Pos2| pos.y + 36.0 > price_bottom;
    let mut left_out = 0;
    if let Some(other) = pane.compare.as_ref().filter(|_| !cx.hide_tags) {
        let text = format!("Compare {}", other.name);
        pos = clear(pos, row_width(&painter, &text));
        let (_, _, remove) = legend(ui, pos, text, pal.series[3], false, None, None);
        if remove {
            actions.push(Action::RemoveCompare);
        }
        pos.y += step;
    }
    // The rows by group colour: yellow and orange, green and teal, then the others, each
    // colour together; within one, in the order they were added.
    let group_of = |i: usize| by_id(&pane.studies[i].id).map(|d| d.category);
    let mut order: Vec<usize> = (0..pane.studies.len().min(view.studies.len())).collect();
    order.sort_by_key(|&i| openview::indicators::legend_rank(group_of(i)));
    let structure = openview::indicators::legend_rank(Some("Structure"));
    let split = order.partition_point(|&i| openview::indicators::legend_rank(group_of(i)) < structure);
    // Its own pane's place, counted in the order the panes stand.
    let own_pane: Vec<Option<usize>> = (0..pane.studies.len()).map(|i| subs.iter().position(|&s| s == i)).collect();
    for (half, part) in [&order[..split], &order[split..]].into_iter().enumerate() {
    if half == 1 {
    for (ext, on, name) in [(false, smc.fib.on, "Auto Fibonacci Retracement"), (true, smc.fib_ext.on, "Auto Fibonacci Extension")] {
        if on && !cx.hide_tags {
            // Its Fill switch sits past the hover buttons.
            pos = clear(pos, row_width(&painter, name) + 38.0);
        }
        if on && !cx.hide_tags && !full(pos) {
            let (_, edit, remove) = legend(ui, pos, name.to_string(), pal.ink, true, None, Some("Structure"));
            if edit {
                actions.push(Action::OpenFib);
            }
            // One press leaves only the lines; it stays in view, past the hover buttons.
            let wide = painter.layout_no_wrap(name.to_string(), mono(11.0), pal.ink).size().x;
            // Past the hover buttons, which are wider under a finger.
            let at = Rect::from_min_size(pos2(pos.x + wide + if finger { 96.0 } else { 60.0 }, pos.y), vec2(58.0, 18.0));
            let res = ui.interact(at, ui.scope_id().with((cx.index, "fib-fill", ext)), Sense::click()).on_hover_text("Turn the colour between the lines on or off");
            painter.rect_filled(at, 8.0, pal.panel2);
            let (glyph, ink) = if smc.fib_style.fill { (icon::PAINT_BUCKET, pal.ink) } else { (icon::LINE_SEGMENTS, pal.mute) };
            painter.text(at.center(), Align2::CENTER_CENTER, format!("{glyph} {}", if smc.fib_style.fill { "Fill" } else { "Lines" }), ui_font(11.0), ink);
            if res.clicked() {
                actions.push(Action::FibFill);
            }
            if remove {
                actions.push(Action::HideFib(ext));
            }
            pos.y += step;
        }
    }
    }
    for &i in part {
        let (s, o) = (&pane.studies[i], &view.studies[i]);
        let Some((name, overlay)) = custom::info(cx.custom, &s.id) else { continue };
        let values: Vec<String> = o.plots.iter().take(6).filter_map(|p| p.values.get(hovered_index).filter(|v| v.is_finite()).map(|v| compact(*v))).collect();
        let mut params: Vec<String> = s.params.iter().map(|p| format!("{p}")).collect();
        // Support / Resistance names its timeframe and leaves out the numbers behind the menus.
        if s.id == "sr" {
            let code = s.params.first().map_or(2.0, |v| v.round());
            let tf = openview::indicators::structure::PIVOT_LOCKS.iter().find(|l| f64::from(l.0) == code).map_or("Daily", |l| l.1);
            params = vec![tf.to_string()];
        }
        // These two keep their switches as numbers, which say nothing in a legend.
        match s.id.as_str() {
            "smc" => params.clear(),
            "msb_ob" => params.truncate(2),
            _ => {}
        }
        let note = o.art.iter().find_map(|a| if let Art::Note(n) = a { Some(format!("   {n}")) } else { None }).unwrap_or_default();
        // TradingView's legend: the short title, the inputs, then the values.
        let name = openview::indicators::short_name(&s.id).unwrap_or(name);
        let inputs = if params.is_empty() { String::new() } else { format!(" {}", params.join(" ")) };
        let text = format!("{name}{inputs}   {}{note}", values.join("  "));
        if cx.hide_tags {
            continue;
        }
        let at = if overlay || s.hidden_on(pane.tf) {
            pos = clear(pos, row_width(&painter, &text));
            if full(pos) {
                left_out += 1;
                continue;
            }
            let at = pos;
            pos.y += step;
            at
        } else {
            let at = pos2(rect.left() + 10.0, sub_y[own_pane[i].unwrap_or(0)] + 4.0);
            at
        };
        // TradingView writes the overlay names in the text colour.
        let color = if overlay { pal.ink } else { pal.mute };
        let group = openview::indicators::by_id(&s.id).map(|d| d.category);
        let (eye, edit, remove) = legend(ui, at, text, color, true, Some(!s.off), group);
        if eye {
            actions.push(Action::ToggleStudy(i));
        }
        if edit {
            actions.push(Action::EditStudy(i));
        }
        if remove {
            actions.push(Action::RemoveStudy(i));
        }
    }
    }
    pos = clear(pos, 80.0);
    if left_out > 0 && pos.y + 16.0 <= price_bottom {
        painter.text(pos + vec2(2.0, 1.0), Align2::LEFT_TOP, format!("+{left_out} more"), mono(11.0), pal.mute);
    }
    if drawing_tool && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    actions
}

/// "Ask 99.10", or only the price where the axis has no room for the name.
fn named_price(narrow: bool, name: &str, v: f64) -> String {
    if narrow { price(v) } else { format!("{name} {}", price(v)) }
}

/// How wide a legend row is, with the buttons that show under the pointer.
fn row_width(painter: &egui::Painter, text: &str) -> f32 {
    painter.layout_no_wrap(text.to_string(), mono(11.0), Color32::WHITE).size().x + 80.0
}

/// The top for a 17 high row at `at`: below `block` if it would lie on it, else unchanged.
fn below(block: Option<Rect>, at: Pos2, wide: f32) -> f32 {
    match block {
        Some(b) if b.expand(3.0).intersects(Rect::from_min_size(at, vec2(wide, 17.0))) => b.bottom() + 4.0,
        _ => at.y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legend_rows_slide_below_the_order_buttons() {
        let buttons = Rect::from_min_size(pos2(10.0, 50.0), vec2(300.0, 48.0));
        let block = Some(buttons);
        for y in 0..160 {
            for x in [0.0, 12.0, 200.0, 320.0] {
                let at = pos2(x, y as f32);
                let row = Rect::from_min_size(pos2(x, below(block, at, 120.0)), vec2(120.0, 17.0));
                assert!(!row.intersects(buttons), "{at:?}");
            }
        }
        // Clear of them, a row stays put.
        assert_eq!(below(block, pos2(400.0, 60.0), 120.0), 60.0);
        assert_eq!(below(None, pos2(0.0, 60.0), 120.0), 60.0);
    }

    #[test]
    fn pane_edges_trade_height() {
        let mut h = pane_heights(&[None, Some(0.3)], 1000.0);
        assert_eq!(h, [200.0, 300.0]);
        // Down: the lower pane gives to the one above.
        move_edge(&mut h, 1, 50.0, 400.0);
        assert_eq!(h, [250.0, 250.0]);
        // The first pane takes from the price pane, no more than it can spare.
        move_edge(&mut h, 0, -900.0, 420.0);
        assert_eq!(h, [670.0, 250.0]);
        move_edge(&mut h, 1, 900.0, 0.0);
        assert_eq!(h[1], PANE_LEAST);
        // Saved shares that no longer fit shrink together.
        assert!((pane_heights(&[Some(0.6), Some(0.6)], 500.0).iter().sum::<f32>() - 420.0).abs() < 0.01);
    }

    #[test]
    fn time_and_index_round_trip() {
        let bars = openview::core::synthetic(10, 60, 600, 100.0, 1);
        for i in [-3.0f32, 0.0, 4.5, 9.0, 14.0] {
            assert!((index_of(&bars, 60, time_of(&bars, 60, i)) - i).abs() < 0.02, "{i}");
        }
    }

    #[test]
    fn within_never_panics_without_room() {
        assert_eq!(within(5.0, 0.0, 10.0), 5.0);
        assert_eq!(within(-5.0, 0.0, 10.0), 0.0);
        assert_eq!(within(5.0, 70.0, 20.0), 45.0);
    }

    #[test]
    fn scale_inverts_and_ticks_are_round() {
        for log in [false, true] {
            let s = Scale { lo: 90.0, hi: 210.0, top: 0.0, bottom: 300.0, log };
            assert!((s.value(s.y(150.0)) - 150.0).abs() < 1e-3);
        }
        let s = Scale { lo: 90.0, hi: 210.0, top: 0.0, bottom: 300.0, log: false };
        assert_eq!(s.ticks(5), vec![100.0, 125.0, 150.0, 175.0, 200.0]);
    }
}
