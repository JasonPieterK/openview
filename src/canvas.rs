//! The chart settings as painted: colours worked out from the settings and the theme, the
//! clock and decimals of the chart's labels, and the small buttons and marks on the chart.

use crate::chart::price;
use crate::extras::stroked;
use crate::theme::{self, bold, mono, ui_font, Palette};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use egui_phosphor::regular as icon;
use openview::chart_set::{self, ChartSet, Line, Rgba, Zone, DATES};
use openview::mt5::Deal;
use openview::state::State;
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
struct Labels {
    precision: Option<u8>,
    zone: Zone,
    weekday: bool,
    date: u8,
    half_day: bool,
}

thread_local! {
    /// How the window's labels are written; set from the settings each frame.
    static LABELS: Cell<Labels> = const { Cell::new(Labels { precision: None, zone: Zone(0), weekday: true, date: 0, half_day: false }) };
}

pub fn zone_of(s: &State) -> Zone {
    if s.utc { chart_set::UTC } else { s.chart.symbol.zone }
}

/// Take over the settings for this frame's labels.
pub fn begin(s: &State) {
    let c = &s.chart;
    LABELS.set(Labels { precision: c.symbol.precision, zone: zone_of(s), weekday: c.scales.weekday, date: c.scales.date, half_day: c.scales.half_day });
}

/// A price as the chart writes it, in the person's decimals. Never for a price that is sent.
pub fn label(p: f64) -> String {
    match LABELS.get().precision {
        Some(n) => format!("{p:.*}", usize::from(n)),
        None => price(p),
    }
}

/// A difference of two prices, with the decimals of the price `like`.
pub fn difference(by: f64, like: f64) -> String {
    let digits = LABELS.get().precision.map_or_else(|| crate::chart::decimals(like), usize::from);
    format!("{by:+.digits$}")
}

pub fn local(t: i64) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    use chrono::TimeZone;
    chrono::FixedOffset::east_opt(chart_set::ahead(LABELS.get().zone, t))?.timestamp_opt(t, 0).single()
}

/// The label of a time on the axis, or (`full`) under the pointer.
pub fn time_label(t: i64, tf: i64, full: bool) -> String {
    let Some(d) = local(t) else { return String::new() };
    let l = LABELS.get();
    let (_, short, long) = DATES[usize::from(l.date).min(DATES.len() - 1)];
    let day = if full && l.weekday { "%a " } else { "" };
    let format = if tf >= openview::core::MONTH {
        // A month's candle opens on its first day, a year's in January.
        (if tf >= 12 * openview::core::MONTH { "%Y" } else { "%b %Y" }).to_string()
    } else if tf >= 86_400 {
        format!("{day}{long}")
    } else if tf < 60 {
        // Seconds and ticks.
        format!("{day}{}{}{}", if full { long } else { "" }, if full { "  " } else { "" }, if l.half_day { "%-I:%M:%S %p" } else { "%H:%M:%S" })
    } else {
        format!("{day}{}{}{}", if full { long } else { short }, if full { "  " } else { " " }, if l.half_day { "%-I:%M %p" } else { "%H:%M" })
    };
    d.format(&format).to_string()
}

fn color(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Black or white, whichever reads on `fill`.
pub fn ink_on(fill: Color32) -> Color32 {
    if bright(fill) > 0.6 { Color32::from_rgb(15, 15, 15) } else { Color32::WHITE }
}

fn bright(c: Color32) -> f32 {
    (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.0
}

#[derive(Clone, Copy)]
pub struct Pen {
    pub stroke: Stroke,
    pub dash: u8,
}

impl Pen {
    fn of(l: &Line, standard: Color32) -> Pen {
        Pen { stroke: Stroke::new(l.width, l.color.map_or(standard, color)), dash: l.dash }
    }
    pub fn draw(&self, p: &egui::Painter, from: Pos2, to: Pos2) {
        if self.stroke.color.a() == 0 || self.stroke.width <= 0.0 {
            return;
        }
        // On the middle of a pixel, or a thin line across or down is drawn as two faint ones.
        let mid = |v: f32| v.floor() + 0.5;
        let (from, to) = if from.x == to.x {
            (pos2(mid(from.x), from.y), pos2(mid(to.x), to.y))
        } else if from.y == to.y {
            (pos2(from.x, mid(from.y)), pos2(to.x, mid(to.y)))
        } else {
            (from, to)
        };
        stroked(p, vec![from, to], self.stroke, self.dash);
    }
}

/// Every colour of the chart, settled.
#[derive(Clone, Copy)]
pub struct Paint {
    pub pal: Palette,
    pub back: [Color32; 2],
    pub vertical: Pen,
    pub horizontal: Pen,
    pub separators: Color32,
    pub cursor: Pen,
    pub text: Color32,
    pub text_size: f32,
    pub lines: Color32,
    /// The line of a line, step line or area chart.
    pub line: Pen,
    /// None: the colour of the newest candle.
    pub last: Option<Color32>,
    pub last_pen: Pen,
    pub previous: Pen,
    pub high_low: Pen,
    pub bid: Pen,
    pub ask: Pen,
    pub alerts: [Color32; 2],
    pub breaks: Pen,
    pub event: Pen,
}

pub fn paint(s: &State, light: f32) -> Paint {
    let set = &s.chart;
    let (c, y) = (&set.canvas, &set.symbol);
    // A background of the person's own decides whether the words on it are dark or light.
    let back = c.back.map(|b| b.map(|b| color([b[0], b[1], b[2], 255])));
    let light = match (back[0], back[1].filter(|_| c.gradient)) {
        (None, None) => light,
        (a, b) => {
            let own = theme::chart(light).with(&s.look).panel;
            let (a, b) = (a.unwrap_or(own), b.or(a).unwrap_or(own));
            f32::from(u8::from((bright(a) + bright(b)) / 2.0 > 0.5))
        }
    };
    let mut pal = theme::chart(light).with(&s.look);
    let day = light > 0.5;
    // The first theme is the one with the person's TradingView colours.
    let tv = s.theme % 4 == 0;
    let own = |slot: &str| s.look.contains_key(slot);
    let pick = |a: u32, b: u32| if day { hex(a) } else { hex(b) };
    for k in 0..2 {
        for (at, set) in [(0, y.body_color[k]), (1, y.wick_color[k]), (2, y.border_color[k])] {
            if let Some(v) = set {
                pal.candle[k][at] = color(v);
            }
        }
    }
    let first = back[0].unwrap_or(pal.panel);
    let back = [first, if c.gradient { back[1].unwrap_or(if day { hex(0xE3E8F2) } else { pal.bg }) } else { first }];
    if c.back[0].is_some() || c.gradient {
        pal.panel = back[0].lerp_to_gamma(back[1], 0.5);
        pal.bg = pal.panel;
    }
    let grid = if tv && !own("grid") { pick(0x2E2E2E, 0xF2F2F2).gamma_multiply(0.06) } else { pal.line.gamma_multiply(0.55) };
    let off = |on: bool, pen: Pen| if s.grid && on { pen } else { Pen { stroke: Stroke::NONE, ..pen } };
    let text = c.text.map_or(if tv && day && !own("text") { hex(0x0F0F0F) } else { pal.mute }, color);
    let quiet = pick(0xA3A3A3, 0x7A828E);
    let follows = set.scales.last_follows || (set.scales.last.style.color.is_none() && !tv);
    let last_pen = Pen::of(&set.scales.last.style, pick(0x006064, 0x00838F));
    Paint {
        pal,
        back,
        vertical: off(c.vertical, Pen::of(&c.vertical_line, grid)),
        horizontal: off(c.horizontal, Pen::of(&c.horizontal_line, grid)),
        separators: c.separators.map_or(if tv && day { hex(0xEBEBEB) } else { pal.line }, color),
        cursor: Pen::of(&c.cursor, if tv && day { hex(0x4A4A4A) } else { pal.mute }),
        text,
        text_size: c.text_size,
        lines: c.lines.map_or(if tv && day { Color32::BLACK } else { pal.line }, color),
        line: Pen::of(&y.line, pal.accent),
        last: (!follows).then_some(last_pen.stroke.color),
        last_pen,
        previous: Pen::of(&set.scales.previous.style, quiet),
        high_low: Pen::of(&set.scales.high_low.style, quiet),
        bid: Pen::of(&set.scales.bid, theme::BUY),
        ask: Pen::of(&set.scales.ask, theme::SELL),
        alerts: [set.alerts.colors[0].map_or(hex(0x22AB94), color), set.alerts.colors[1].map_or(hex(0xF7525F), color)],
        breaks: Pen::of(&set.events.break_line, pick(0x9DBBEC, 0x5B7DB8)),
        event: Pen::of(&set.events.event_line, quiet),
    }
}

/// What the chart is told about its symbol and what happened on it.
#[derive(Default)]
pub struct Info {
    pub name: String,
    /// None: nobody knows.
    pub open: Option<bool>,
    pub events: Vec<Mark>,
    pub latest: Option<Mark>,
    pub deals: Vec<Deal>,
}

/// A release of the economic calendar on the chart.
#[derive(Clone)]
pub struct Mark {
    pub at: i64,
    /// 1 to 3.
    pub weight: u8,
    pub currency: String,
    pub text: String,
}

pub fn background(p: &egui::Painter, rect: Rect, back: [Color32; 2]) {
    if back[0] == back[1] {
        p.rect_filled(rect, 4.0, back[0]);
        return;
    }
    let mut mesh = egui::Mesh::default();
    for (at, c) in [(rect.left_top(), back[0]), (rect.right_top(), back[0]), (rect.right_bottom(), back[1]), (rect.left_bottom(), back[1])] {
        mesh.colored_vertex(at, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}

/// Words set one after another, on as many lines as `wide` needs. Returns where each goes
/// and the height of all.
pub fn flow(sizes: &[Vec2], first: f32, wide: f32, gap: f32, high: f32) -> (Vec<Vec2>, f32) {
    let (mut x, mut y) = (first, 0.0);
    let out = sizes
        .iter()
        .map(|s| {
            if x > 0.0 && x + s.x > wide {
                (x, y) = (0.0, y + high);
            }
            let at = vec2(x, y);
            x += s.x + gap;
            at
        })
        .collect();
    (out, y + high)
}

/// A round button on the chart; true when pressed.
fn knob(ui: &egui::Ui, pal: Palette, r: Rect, id: egui::Id, glyph: &str, name: &str, lit: bool) -> bool {
    let res = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect_filled(r, 6.0, if res.hovered() { pal.line } else { pal.panel2.gamma_multiply(0.92) });
    p.text(r.center(), Align2::CENTER_CENTER, glyph, ui_font((r.height() * 0.58).min(18.0)), if lit { pal.accent } else { pal.ink });
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    res.on_hover_text(name).clicked()
}

/// Zoom, scroll and reset at the bottom of the chart: the button pressed, from the left.
pub fn navigation(ui: &egui::Ui, pal: Palette, main: Rect, id: egui::Id) -> Option<usize> {
    const ALL: [(&str, &str); 5] = [(icon::MINUS, "Zoom out"), (icon::PLUS, "Zoom in"), (icon::CARET_LEFT, "Scroll back"), (icon::CARET_RIGHT, "Scroll forward"), (icon::ARROW_COUNTER_CLOCKWISE, "Reset the chart")];
    let (side, gap) = (if crate::kit::finger() { 40.0 } else { 28.0 }, 4.0);
    let r = navigation_rect(main);
    let mut hit = None;
    for (k, (glyph, name)) in ALL.into_iter().enumerate() {
        let at = Rect::from_min_size(r.min + vec2(k as f32 * (side + gap), 0.0), Vec2::splat(side));
        if knob(ui, pal, at, id.with(("nav", k)), glyph, name, false) {
            hit = Some(k);
        }
    }
    hit
}

pub fn navigation_rect(main: Rect) -> Rect {
    let side = if crate::kit::finger() { 40.0 } else { 28.0 };
    let size = vec2(side * 5.0 + 16.0, side);
    Rect::from_min_size(pos2(main.center().x - size.x / 2.0, main.bottom() - 30.0 - side), size)
}

/// Up, down, fold and remove at the right of an indicator's own pane.
pub fn pane_buttons(ui: &egui::Ui, pal: Palette, pane: Rect, id: egui::Id, (first, last, folded): (bool, bool, bool)) -> Option<usize> {
    let side = if crate::kit::finger() { 36.0 } else { 20.0 };
    let fold = if folded { (icon::ARROWS_OUT_LINE_VERTICAL, "Unfold this pane") } else { (icon::ARROWS_IN_LINE_VERTICAL, "Fold this pane") };
    let all = [(icon::ARROW_UP, "Move this pane up", !first), (icon::ARROW_DOWN, "Move this pane down", !last), (fold.0, fold.1, true), (icon::X, "Remove this pane", true)];
    let mut x = pane.right() - 6.0;
    let mut hit = None;
    for (k, (glyph, name, on)) in all.into_iter().enumerate().rev() {
        if !on {
            continue;
        }
        x -= side;
        if knob(ui, pal, Rect::from_min_size(pos2(x, pane.top() + 4.0), Vec2::splat(side)), id.with(("pane", k)), glyph, name, false) {
            hit = Some(k);
        }
        x -= 3.0;
    }
    hit
}

/// A and L in the corner under the price scale: (A, L) pressed.
pub fn modes(ui: &egui::Ui, pal: Palette, corner: Rect, id: egui::Id, auto: bool, log: bool) -> (bool, bool) {
    let mut out = [false; 2];
    let w = (corner.width() / 2.0).min(30.0);
    for (k, (word, name, on)) in [("A", "Automatic price scale", auto), ("L", "Logarithmic price scale", log)].into_iter().enumerate() {
        let r = Rect::from_center_size(pos2(corner.center().x + (k as f32 - 0.5) * w, corner.center().y), vec2(w - 3.0, corner.height() - 3.0));
        let res = ui.interact(r, id.with(("mode", k)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let (lit, over) = (crate::motion::presence(ui.ctx(), res.id, on), crate::motion::hover(&res));
        if lit.max(over) > 0.0 {
            ui.painter().rect_filled(r, 4.0, pal.panel2.gamma_multiply(over).lerp_to_gamma(pal.accent.gamma_multiply(0.22), lit));
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, word, bold(12.0), if on { pal.accent } else { pal.mute });
        res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
        out[k] = res.on_hover_text(name).clicked();
    }
    (out[0], out[1])
}

/// The money and unit at the top of the price scale.
pub fn units(p: &egui::Painter, paint: &Paint, axis: Rect, symbol: &str) -> f32 {
    let (money, per) = chart_set::unit(symbol);
    let Some(money) = money else { return 0.0 };
    let text = per.map_or(money.to_string(), |u| format!("{money} / {u}"));
    let r = Rect::from_min_size(axis.min, vec2(axis.width(), 20.0));
    p.rect_filled(r.shrink2(vec2(1.0, 0.0)), 0.0, paint.back[0]);
    p.text(r.center(), Align2::CENTER_CENTER, text, mono(11.0), paint.text);
    20.0
}

/// Days begin where the clock of the chart passes midnight: indices of their first candles.
pub fn day_starts(times: &[i64], from: usize, to: usize) -> Vec<usize> {
    let day = |t: i64| (t + i64::from(chart_set::ahead(LABELS.get().zone, t))).div_euclid(86_400);
    (from.max(1)..to.min(times.len())).filter(|&i| day(times[i]) != day(times[i - 1])).collect()
}

/// Releases on the time axis, those of one spot together. True when one was pressed.
pub fn events(ui: &egui::Ui, paint: &Paint, main: Rect, id: egui::Id, marks: &[Mark], latest: Option<&Mark>, x: impl Fn(i64) -> f32, last_x: f32, breaks: Option<Rect>) -> bool {
    let mut spots: Vec<(f32, Vec<&Mark>, bool)> = Vec::new();
    for m in marks {
        let px = x(m.at);
        if !main.shrink2(vec2(8.0, 0.0)).x_range().contains(px) {
            continue;
        }
        match spots.last_mut().filter(|s| (px - s.0).abs() < 18.0) {
            Some(s) => s.1.push(m),
            None => spots.push((px, vec![m], false)),
        }
    }
    if let Some(m) = latest.filter(|_| main.shrink2(vec2(8.0, 0.0)).x_range().contains(last_x)) {
        spots.push((last_x, vec![m], true));
    }
    let mut hit = false;
    for (k, (px, all, news)) in spots.iter().enumerate() {
        let weight = all.iter().map(|m| m.weight).max().unwrap_or(1);
        let fill = if *news { hex(0x7E57C2) } else { [hex(0x787B86), hex(0xF9A825), hex(0xE53935)][usize::from(weight.clamp(1, 3)) - 1] };
        let c = pos2(*px, main.bottom() - if *news { 34.0 } else { 12.0 });
        if let Some(plot) = breaks.filter(|_| !*news) {
            paint.event.draw(ui.painter(), pos2(*px, plot.top()), pos2(*px, plot.bottom()));
        }
        let res = ui.interact(Rect::from_center_size(c, Vec2::splat(if crate::kit::finger() { 36.0 } else { 20.0 })), id.with(("event", k, *news)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().circle(c, 9.0 + crate::motion::hover(&res), fill, Stroke::new(1.5, paint.back[1]));
        let sign = if *news {
            icon::LIGHTNING.to_string()
        } else if all.len() > 1 {
            all.len().to_string()
        } else {
            match all[0].currency.as_str() {
                "USD" => "$".into(),
                "EUR" => "€".into(),
                "GBP" => "£".into(),
                "JPY" | "CNY" => "¥".into(),
                _ => "•".into(),
            }
        };
        ui.painter().text(c, Align2::CENTER_CENTER, sign, bold(11.0), Color32::WHITE);
        let words = all.iter().map(|m| m.text.as_str()).collect::<Vec<_>>().join("\n");
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words.clone()));
        hit |= res.on_hover_text(words).clicked();
    }
    hit
}

/// An arrow where each trade was done, with its volume and price.
pub fn deals(p: &egui::Painter, deals: &[Deal], words: bool, x: impl Fn(i64) -> f32, y: impl Fn(f64) -> f32) {
    let area = p.clip_rect().expand(20.0);
    for d in deals {
        let at = pos2(x(d.time), y(d.price));
        if !area.contains(at) {
            continue;
        }
        let way = if d.buy { 1.0 } else { -1.0 };
        let fill = theme::side(d.buy);
        let tip = at + vec2(0.0, 2.0 * way);
        p.add(Shape::convex_polygon(vec![tip, tip + vec2(5.0, 8.0 * way), tip + vec2(-5.0, 8.0 * way)], fill, Stroke::NONE));
        p.vline(at.x, (tip.y + 8.0 * way).min(tip.y + 15.0 * way)..=(tip.y + 8.0 * way).max(tip.y + 15.0 * way), Stroke::new(2.0, fill));
        if words {
            let side = if d.buy { Align2::CENTER_TOP } else { Align2::CENTER_BOTTOM };
            p.text(tip + vec2(0.0, 17.0 * way), side, format!("{} @ {}", crate::app::trade::lots(d.volume), label(d.price)), mono(10.0), fill);
        }
    }
}

/// The + beside the pointer's price: a menu of what can be done there.
pub fn plus(ui: &egui::Ui, pal: Palette, at: Pos2, left: bool, id: egui::Id) -> egui::Response {
    let side = if crate::kit::finger() { 32.0 } else { 20.0 };
    let r = Rect::from_center_size(at + vec2(if left { side / 2.0 + 1.0 } else { -side / 2.0 - 1.0 }, 0.0), Vec2::splat(side));
    let res = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let over = crate::motion::hover(&res);
    ui.painter().rect_filled(r, 4.0, pal.ink.lerp_to_gamma(pal.accent, over));
    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::PLUS, ui_font(13.0), pal.panel.lerp_to_gamma(pal.on, over));
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Actions at this price"));
    res
}

/// The price span that keeps one candle's width worth `ratio` of price per pixel, about the middle.
pub fn locked_span((lo, hi): (f64, f64), ratio: f64, height: f32, bar: f32) -> (f64, f64) {
    let (mid, half) = ((lo + hi) / 2.0, ratio * f64::from(height) / f64::from(bar.max(0.01)) / 2.0);
    (mid - half, mid + half)
}

/// Whether the day before has to be loaded for a price on the scale.
pub fn wants_yesterday(set: &ChartSet) -> bool {
    set.scales.previous.any()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_and_clock_follow_the_settings() {
        let mut s = State::default();
        s.utc = true;
        begin(&s);
        let t = chrono::DateTime::parse_from_rfc3339("2026-12-30T15:04:00Z").unwrap().timestamp();
        assert_eq!((label(2000.126), time_label(t, 60, false)), ("2000.13".into(), "30 Dec 15:04".into()));
        assert_eq!(time_label(t, 60, true), "Wed 30 Dec 26  15:04");
        s.utc = false;
        s.chart.symbol.zone = String::from("Jakarta").into();
        s.chart.symbol.precision = Some(1);
        s.chart.scales.half_day = true;
        s.chart.scales.date = 2;
        s.chart.scales.weekday = false;
        begin(&s);
        assert_eq!((label(2000.126), time_label(t, 60, true)), ("2000.1".into(), "2026-12-30  10:04 PM".into()));
        // What the order box reads is never cut.
        assert_eq!(price(2000.126), "2000.13");
        assert_eq!(day_starts(&[t, t + 3600, t + 7200, t + 10_800], 0, 4), [2]);
        begin(&State::default());
    }

    #[test]
    fn a_white_background_brings_dark_words_even_in_the_dark_theme() {
        let mut s = State::default();
        assert!(bright(paint(&s, 0.0).pal.ink) > 0.7);
        chart_set::ready()[0].1.put(&mut s);
        let p = paint(&s, 0.0);
        assert!(bright(p.pal.ink) < 0.3 && p.back == [Color32::WHITE; 2]);
        assert_eq!(p.pal.candle[0][0], hex(0x9575CD));
        // The light theme's own standard is the same picture.
        let q = paint(&State::default(), 1.0);
        assert_eq!((q.pal.candle, q.text, q.back, q.last), (p.pal.candle, p.text, p.back, p.last));
        s.grid = false;
        assert_eq!(paint(&s, 0.0).vertical.stroke.width, 0.0);
    }

    #[test]
    fn a_locked_ratio_ties_the_two_scales() {
        let (lo, hi) = locked_span((90.0, 110.0), 0.5, 400.0, 10.0);
        assert_eq!((lo, hi), (90.0, 110.0));
        // Twice the candle width: half the span, the same middle.
        assert_eq!(locked_span((90.0, 110.0), 0.5, 400.0, 20.0), (95.0, 105.0));
    }

    #[test]
    fn words_wrap_and_none_is_lost() {
        let sizes = [vec2(50.0, 10.0), vec2(60.0, 10.0), vec2(40.0, 10.0)];
        let (at, high) = flow(&sizes, 30.0, 120.0, 10.0, 17.0);
        assert_eq!(at, [vec2(30.0, 0.0), vec2(0.0, 17.0), vec2(70.0, 17.0)]);
        assert_eq!(high, 34.0);
    }
}
