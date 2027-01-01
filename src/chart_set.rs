//! The chart's own settings, by the tabs of the Settings window: what each one is, how it
//! starts, templates, and going back to how things were when the window opened.
//!
//! A colour left at `None` follows the theme. The standard colours are those of the person's
//! TradingView; `canvas` turns all of this into what is painted.

use crate::state::State;
use serde::{Deserialize, Serialize};

pub type Rgba = [u8; 4];

/// A line's look. Without a colour it takes the standard one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub color: Option<Rgba>,
    pub width: f32,
    /// 0 solid, 1 dashed, 2 dotted.
    pub dash: u8,
}

impl Default for Line {
    fn default() -> Self {
        line(0)
    }
}

const fn line(dash: u8) -> Line {
    Line { color: None, width: 1.0, dash }
}

/// When a group of buttons or labels is on the chart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Show {
    #[default]
    Always,
    Hover,
    Hidden,
}

impl Show {
    pub const ALL: [(Show, &'static str); 3] = [(Show::Always, "Always visible"), (Show::Hover, "Visible on mouse over"), (Show::Hidden, "Hidden")];
    /// `over`: the pointer is where it brings them out. A finger never is, so there they stay.
    pub fn now(self, over: bool, finger: bool) -> bool {
        match self {
            Show::Always => true,
            Show::Hover => over || finger,
            Show::Hidden => false,
        }
    }
}

/// What marks one price on the scale: its name, its value, a line across the chart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Label {
    pub name: bool,
    pub value: bool,
    pub line: bool,
    pub style: Line,
}

impl Label {
    const fn new(name: bool, value: bool, line_on: bool) -> Label {
        Label { name, value, line: line_on, style: line(0) }
    }
    pub fn any(&self) -> bool {
        self.name || self.value || self.line
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SymbolSet {
    /// Up and down count from the close before instead of the candle's own open.
    pub by_previous: bool,
    pub body: bool,
    pub border: bool,
    pub wick: bool,
    /// Rising, falling.
    pub body_color: [Option<Rgba>; 2],
    pub border_color: [Option<Rgba>; 2],
    pub wick_color: [Option<Rgba>; 2],
    /// The line, step line and area charts.
    pub line: Line,
    /// Decimals of the prices on the chart; None fits them to the price.
    pub precision: Option<u8>,
    /// A name from `ZONES`; empty is this device's own zone.
    pub zone: Zone,
}

/// A place in `ZONES`, saved by its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Zone(pub usize);

impl From<String> for Zone {
    fn from(s: String) -> Self {
        Zone(ZONES.iter().position(|z| z.0 == s).unwrap_or(0))
    }
}
impl From<Zone> for String {
    fn from(z: Zone) -> Self {
        ZONES.get(z.0).map_or("", |z| z.0).to_string()
    }
}

impl Default for SymbolSet {
    fn default() -> Self {
        SymbolSet {
            by_previous: false,
            body: true,
            border: true,
            wick: true,
            body_color: [None; 2],
            border_color: [None; 2],
            wick_color: [None; 2],
            line: Line { width: 1.8, ..line(0) },
            precision: None,
            zone: Zone(0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusSet {
    pub logo: bool,
    pub title: bool,
    /// 0 symbol and name, 1 symbol, 2 name.
    pub title_as: u8,
    pub market: bool,
    /// Open, high, low and close.
    pub values: bool,
    pub change: bool,
    pub volume: bool,
    pub day_change: bool,
    pub inputs: bool,
    pub study_values: bool,
    pub back: bool,
    /// Strength of that background, in percent.
    pub back_alpha: u8,
}

impl Default for StatusSet {
    fn default() -> Self {
        StatusSet { logo: true, title: true, title_as: 0, market: true, values: true, change: true, volume: true, day_change: true, inputs: true, study_values: true, back: true, back_alpha: 80 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScaleSet {
    pub units: Show,
    pub modes: Show,
    /// 0 automatic (right), 1 left, 2 right.
    pub side: u8,
    /// Indicators do not widen the price scale.
    pub price_only: bool,
    pub apart: bool,
    pub plus: bool,
    pub countdown: bool,
    pub last: Label,
    /// The last price's colour follows its candle.
    pub last_follows: bool,
    /// 0 price and percent, 1 price, 2 percent.
    pub last_as: u8,
    pub previous: Label,
    pub studies: Label,
    pub high_low: Label,
    pub bid_ask: Label,
    pub bid: Line,
    pub ask: Line,
    pub weekday: bool,
    /// Index into `DATES`.
    pub date: u8,
    pub half_day: bool,
}

impl Default for ScaleSet {
    fn default() -> Self {
        ScaleSet {
            units: Show::Always,
            modes: Show::Always,
            side: 0,
            price_only: false,
            apart: true,
            plus: false,
            countdown: true,
            last: Label::new(false, true, true),
            last_follows: false,
            last_as: 0,
            previous: Label::new(false, false, false),
            studies: Label::new(false, false, false),
            high_low: Label::new(false, false, false),
            bid_ask: Label::new(true, true, false),
            bid: line(0),
            ask: line(0),
            weekday: true,
            date: 0,
            half_day: false,
        }
    }
}

/// Date formats: as shown in the list, and on the axis.
pub const DATES: [(&str, &str, &str); 5] = [
    ("30 Dec 26", "%d %b", "%d %b %y"),
    ("Dec 30, 2026", "%b %d", "%b %d, %Y"),
    ("2026-12-30", "%m-%d", "%Y-%m-%d"),
    ("30/12/2026", "%d/%m", "%d/%m/%Y"),
    ("12/30/2026", "%m/%d", "%m/%d/%Y"),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CanvasSet {
    pub gradient: bool,
    /// The background, or the two ends of the gradient, top first.
    pub back: [Option<Rgba>; 2],
    pub vertical: bool,
    pub horizontal: bool,
    pub vertical_line: Line,
    pub horizontal_line: Line,
    pub separators: Option<Rgba>,
    pub cursor: Line,
    /// Words of the watermark: ticker, interval, description. Whether there is one, its
    /// colour and its source are in `smc::Smc::watermark`.
    pub mark: [bool; 3],
    /// Its strength in percent.
    pub mark_alpha: u8,
    pub text: Option<Rgba>,
    pub text_size: f32,
    pub lines: Option<Rgba>,
    pub navigation: Show,
    pub pane: Show,
    /// Free room above and under the candles, in percent of the height.
    pub margin_top: f32,
    pub margin_bottom: f32,
    /// Free candles at the right.
    pub margin_right: f32,
}

impl Default for CanvasSet {
    fn default() -> Self {
        CanvasSet {
            gradient: false,
            back: [None; 2],
            vertical: true,
            horizontal: true,
            vertical_line: line(0),
            horizontal_line: line(0),
            separators: None,
            cursor: line(2),
            mark: [true; 3],
            mark_alpha: 16,
            text: None,
            text_size: 12.0,
            lines: None,
            navigation: Show::Always,
            pane: Show::Always,
            margin_top: 10.0,
            margin_bottom: 8.0,
            margin_right: 46.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TradingSet {
    /// A waiting order dragged across the price turns from limit to stop and back.
    pub flip: bool,
    pub sound: bool,
    pub volume: f32,
    /// Index into `TONES`.
    pub tone: u8,
    pub only_rejections: bool,
    /// Positions and waiting orders on the chart.
    pub positions: bool,
    pub reverse: bool,
    pub controls: Show,
    /// 0 money, 1 percent, 2 both.
    pub result: u8,
    /// Their lines cross the whole chart.
    pub full: bool,
    /// Every open trade has its own line; off, several are drawn as their average.
    pub all_lines: bool,
    /// Arrows where trades were done.
    pub marks: bool,
    pub mark_text: bool,
    /// Buy and sell, wherever an order or a position is drawn. None is blue and red.
    pub buy: Option<Rgba>,
    pub sell: Option<Rgba>,
}

impl Default for TradingSet {
    fn default() -> Self {
        TradingSet { flip: false, sound: true, volume: 1.0, tone: 1, only_rejections: false, positions: true, reverse: true, controls: Show::Always, result: 0, full: true, all_lines: false, marks: false, mark_text: true, buy: None, sell: None }
    }
}

pub const TONES: [&str; 6] = ["OpenView", "Alarm Clock", "Bell", "Chime", "Ding", "Blip"];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertSet {
    pub lines: bool,
    /// An alert waiting above the price, and one below it.
    pub colors: [Option<Rgba>; 2],
    pub only_active: bool,
    pub sound: bool,
    pub volume: f32,
    pub tone: u8,
    pub hide: bool,
}

impl Default for AlertSet {
    fn default() -> Self {
        AlertSet { lines: true, colors: [None; 2], only_active: true, sound: true, volume: 0.5, tone: 0, hide: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventSet {
    pub breaks: bool,
    pub break_line: Line,
    pub economic: bool,
    pub only_future: bool,
    pub event_breaks: bool,
    pub event_line: Line,
    pub latest: bool,
    /// A message before a big release. Named afresh, so that a file from when this was off
    /// by default gets it on.
    #[serde(rename = "warn")]
    pub notify: bool,
}

impl Default for EventSet {
    fn default() -> Self {
        EventSet { breaks: false, break_line: line(1), economic: true, only_future: true, event_breaks: false, event_line: line(1), latest: true, notify: true }
    }
}

impl EventSet {
    /// Whether the calendar has to be fetched.
    pub fn wants_news(&self) -> bool {
        self.economic || self.latest || self.notify
    }
}

/// Everything in the Settings window that belongs to the chart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartSet {
    pub symbol: SymbolSet,
    pub status: StatusSet,
    pub scales: ScaleSet,
    pub canvas: CanvasSet,
    pub trading: TradingSet,
    pub alerts: AlertSet,
    pub events: EventSet,
}

const CANDLE_SLOTS: [(&str, usize); 6] = [("up_body", 0), ("down_body", 1), ("up_border", 0), ("down_border", 1), ("up_wick", 0), ("down_wick", 1)];

impl ChartSet {
    fn candle(&mut self, slot: &str) -> Option<&mut Option<Rgba>> {
        let k = CANDLE_SLOTS.iter().find(|s| s.0 == slot)?.1;
        let s = &mut self.symbol;
        Some(match slot.split_once('_')?.1 {
            "body" => &mut s.body_color[k],
            "border" => &mut s.border_color[k],
            _ => &mut s.wick_color[k],
        })
    }

    /// A colour of the look (`look::SLOTS`) was chosen: what is set here no longer covers it.
    pub fn forget(&mut self, slot: &str) {
        if let Some(c) = self.candle(slot) {
            *c = None;
            // Borders and wicks without a colour of their own take the body's.
            if let Some(side) = slot.strip_suffix("_body") {
                for part in ["border", "wick"] {
                    if let Some(c) = self.candle(&format!("{side}_{part}")) {
                        *c = None;
                    }
                }
            }
        }
        match slot {
            "background" => self.canvas.back = [None; 2],
            "grid" => (self.canvas.vertical_line.color, self.canvas.horizontal_line.color) = (None, None),
            "text" => self.canvas.text = None,
            _ => {}
        }
    }

    pub fn forget_all(&mut self) {
        for (slot, _) in crate::look::SLOTS {
            self.forget(slot);
        }
    }

    pub fn sanitize(&mut self) {
        let fix = |v: &mut f32, lo: f32, hi: f32, or: f32| *v = if v.is_finite() { v.clamp(lo, hi) } else { or };
        let c = &mut self.canvas;
        fix(&mut c.margin_top, 0.0, 40.0, 10.0);
        fix(&mut c.margin_bottom, 0.0, 40.0, 8.0);
        fix(&mut c.margin_right, 0.0, 200.0, 46.0);
        fix(&mut c.text_size, 8.0, 24.0, 12.0);
        for l in [&mut c.vertical_line, &mut c.horizontal_line, &mut c.cursor, &mut self.symbol.line, &mut self.scales.last.style, &mut self.scales.previous.style, &mut self.scales.high_low.style, &mut self.scales.bid, &mut self.scales.ask, &mut self.events.break_line, &mut self.events.event_line] {
            fix(&mut l.width, 0.5, 6.0, 1.0);
        }
        fix(&mut self.trading.volume, 0.0, 1.0, 1.0);
        fix(&mut self.alerts.volume, 0.0, 1.0, 0.5);
        self.symbol.precision = self.symbol.precision.filter(|p| *p <= 8);
    }
}

/// How a chart looks, kept by name. The time zone, the decimals, trading and alerts are not
/// part of a look, so using a template leaves them alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub set: ChartSet,
    pub mark: crate::smc::Item,
}

impl Template {
    pub fn of(s: &State) -> Template {
        Template { set: s.chart, mark: s.smc.watermark }
    }

    pub fn put(&self, s: &mut State) {
        let was = s.chart;
        s.chart = ChartSet { trading: was.trading, alerts: was.alerts, ..self.set };
        s.chart.symbol.zone = was.symbol.zone;
        s.chart.symbol.precision = was.symbol.precision;
        s.smc.watermark = self.mark;
        s.grid = true;
        s.chart.sanitize();
    }
}

const fn solid(v: u32) -> Option<Rgba> {
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8, 255])
}

/// The colours of the person's own TradingView settings.
pub const TV_BODY: [u32; 2] = [0x9575CD, 0xF7525F];
pub const TV_EDGE: [u32; 2] = [0x311B92, 0x801922];

/// Ready-made templates. The first is the person's TradingView, white in every theme.
pub fn ready() -> [(&'static str, Template); 2] {
    let mut own = ChartSet::default();
    let both = |c: [u32; 2]| c.map(solid);
    own.symbol.body_color = both(TV_BODY);
    own.symbol.border_color = both(TV_EDGE);
    own.symbol.wick_color = both(TV_EDGE);
    own.canvas.back = [solid(0xFFFFFF); 2];
    own.canvas.vertical_line.color = Some([46, 46, 46, 15]);
    own.canvas.horizontal_line.color = Some([46, 46, 46, 15]);
    own.canvas.separators = solid(0xEBEBEB);
    own.canvas.cursor.color = solid(0x4A4A4A);
    own.canvas.text = solid(0x0F0F0F);
    own.canvas.lines = solid(0x000000);
    own.scales.last.style.color = solid(0x006064);
    let mut dark = ChartSet::default();
    dark.symbol.body_color = both([0x089981, 0xF23645]);
    dark.symbol.border_color = dark.symbol.body_color;
    dark.symbol.wick_color = dark.symbol.body_color;
    dark.scales.last_follows = true;
    dark.canvas.back = [solid(0x0F0F0F); 2];
    dark.canvas.vertical_line.color = Some([242, 242, 242, 15]);
    dark.canvas.horizontal_line.color = Some([242, 242, 242, 15]);
    dark.canvas.separators = solid(0x2E2E2E);
    dark.canvas.cursor.color = solid(0x9C9C9C);
    dark.canvas.text = solid(0xDBDBDB);
    dark.canvas.lines = solid(0x4A4A4A);
    [("TradingView, white", Template { set: own, ..Default::default() }), ("TradingView, dark", Template { set: dark, ..Default::default() })]
}

/// Everything back to how it starts, in the theme in use.
pub fn standard(s: &mut State) {
    Template::default().put(s);
    for slot in ["up_body", "up_wick", "up_border", "down_body", "down_wick", "down_border", "background", "grid", "text"] {
        s.look.remove(slot);
    }
}

/// Settings saved before this module existed: whoever had colours of their own or switched
/// something off keeps that; what was never touched takes the new standard.
pub fn upgrade(s: &mut State) {
    if s.chart_rev >= 1 {
        return;
    }
    s.chart_rev = 1;
    // The old watermark was the symbol and the timeframe.
    s.chart.canvas.mark = [true, true, false];
    if s.look.is_empty() {
        return;
    }
    // Colours of their own over the first theme: its candles were blue and red.
    if s.theme % 4 == 0 {
        let old = if s.dark { [0x5B8DEF, 0xD8655C] } else { [0x2457C5, 0xC0362C] };
        for (slot, k) in CANDLE_SLOTS {
            let body = if k == 0 { "up_body" } else { "down_body" };
            if !s.look.contains_key(slot) && !s.look.contains_key(body) {
                if let Some(c) = s.chart.candle(slot) {
                    *c = solid(old[k]);
                }
            }
        }
    }
    s.chart.scales.last_follows = true;
}

macro_rules! kept {
    ($($field:ident: $kind:ty),* $(,)?) => {
        /// What the Settings window can change, as it was when the window opened.
        #[derive(Clone)]
        pub struct Before {
            $($field: $kind,)*
            scales: Vec<(bool, bool, Option<f64>)>,
        }
        impl Before {
            pub fn of(s: &State) -> Before {
                Before { $($field: s.$field.clone(),)* scales: s.layout.panes.iter().map(|p| (p.log, p.percent, p.ratio)).collect() }
            }
            /// Cancel. Drawings, alerts, charts and saved templates made since then stay.
            pub fn restore(self, s: &mut State) {
                $(s.$field = self.$field;)*
                for (p, (log, percent, ratio)) in s.layout.panes.iter_mut().zip(self.scales) {
                    (p.log, p.percent, p.ratio) = (log, percent, ratio);
                }
            }
        }
    };
}

kept! {
    chart: ChartSet,
    smc: crate::smc::Smc,
    look: crate::look::Look,
    dark: bool,
    theme: u8,
    utc: bool,
    grid: bool,
    sound: bool,
    vibrate: bool,
    blur: bool,
    size: u8,
    compact: bool,
    corners: u8,
    hide_tags: bool,
    hide_ticket: bool,
    past_levels: bool,
    long_levels: bool,
    opening_tf: Option<usize>,
    show_watch: bool,
    watch_change: bool,
    check_updates: bool,
    agent_control: bool,
    docks: crate::state::Docks,
    tiles: Option<crate::tiles::Node>,
}

/// Which part of the year a zone's clocks go forward an hour.
#[derive(Clone, Copy, PartialEq)]
enum Summer {
    No,
    /// Second Sunday of March to the first of November, at 2:00 there.
    America,
    /// Last Sunday of March to the last of October, at 1:00 UTC.
    Europe,
    /// First Sunday of October to the first of April, at 2:00 standard time there.
    Australia,
    /// Last Sunday of September to the first of April, at 2:00 standard time there.
    NewZealand,
}

/// Name and minutes ahead of UTC in winter. The first is this device's own zone.
const ZONES: [(&str, i32, Summer); 39] = [
    ("", 0, Summer::No),
    ("UTC", 0, Summer::No),
    ("Honolulu", -600, Summer::No),
    ("Anchorage", -540, Summer::America),
    ("Los Angeles", -480, Summer::America),
    ("Vancouver", -480, Summer::America),
    ("Phoenix", -420, Summer::No),
    ("Denver", -420, Summer::America),
    ("Chicago", -360, Summer::America),
    ("Mexico City", -360, Summer::No),
    ("New York", -300, Summer::America),
    ("Toronto", -300, Summer::America),
    ("Bogota", -300, Summer::No),
    ("Buenos Aires", -180, Summer::No),
    ("Sao Paulo", -180, Summer::No),
    ("London", 0, Summer::Europe),
    ("Lagos", 60, Summer::No),
    ("Berlin", 60, Summer::Europe),
    ("Paris", 60, Summer::Europe),
    ("Zurich", 60, Summer::Europe),
    ("Athens", 120, Summer::Europe),
    ("Johannesburg", 120, Summer::No),
    ("Istanbul", 180, Summer::No),
    ("Moscow", 180, Summer::No),
    ("Riyadh", 180, Summer::No),
    ("Dubai", 240, Summer::No),
    ("Karachi", 300, Summer::No),
    ("Kolkata", 330, Summer::No),
    ("Dhaka", 360, Summer::No),
    ("Bangkok", 420, Summer::No),
    ("Jakarta", 420, Summer::No),
    ("Hong Kong", 480, Summer::No),
    ("Shanghai", 480, Summer::No),
    ("Singapore", 480, Summer::No),
    ("Perth", 480, Summer::No),
    ("Tokyo", 540, Summer::No),
    ("Seoul", 540, Summer::No),
    ("Sydney", 600, Summer::Australia),
    ("Auckland", 720, Summer::NewZealand),
];

pub const UTC: Zone = Zone(1);

pub fn zones() -> impl Iterator<Item = Zone> {
    (0..ZONES.len()).map(Zone)
}

/// Unix day of the `nth` Sunday of a month; 0 is the last one.
fn sunday(year: i32, month: u32, nth: u32) -> i64 {
    use chrono::{Datelike, NaiveDate};
    let first = |y, m| NaiveDate::from_ymd_opt(y, m, 1).unwrap_or_default();
    let day = |d: NaiveDate| d.signed_duration_since(NaiveDate::default()).num_days();
    if nth == 0 {
        let last = first(if month == 12 { year + 1 } else { year }, month % 12 + 1).pred_opt().unwrap_or_default();
        return day(last) - i64::from(last.weekday().num_days_from_sunday());
    }
    let f = first(year, month);
    day(f) + i64::from((7 - f.weekday().num_days_from_sunday()) % 7) + i64::from(nth - 1) * 7
}

/// Seconds this zone's clocks are ahead of UTC at `t`.
pub fn ahead(zone: Zone, t: i64) -> i32 {
    use chrono::{Datelike, TimeZone};
    let Some(&(_, minutes, summer)) = ZONES.get(zone.0).filter(|z| !z.0.is_empty()) else {
        return chrono::Local.timestamp_opt(t, 0).single().map_or(0, |d| d.offset().local_minus_utc());
    };
    let base = minutes * 60;
    let Some(there) = chrono::DateTime::from_timestamp(t + i64::from(base), 0) else { return base };
    let y = there.year();
    // Seconds since 1970 on the zone's standard clock.
    let local = t + i64::from(base);
    let at = |day: i64, hour: i64| day * 86_400 + hour * 3600;
    let on = match summer {
        Summer::No => false,
        // It ends at 2:00 summer time, which is 1:00 standard time.
        Summer::America => local >= at(sunday(y, 3, 2), 2) && local < at(sunday(y, 11, 1), 1),
        Summer::Europe => t >= at(sunday(y, 3, 0), 1) && t < at(sunday(y, 10, 0), 1),
        Summer::Australia => local >= at(sunday(y, 10, 1), 2) || local < at(sunday(y, 4, 1), 2),
        Summer::NewZealand => local >= at(sunday(y, 9, 0), 2) || local < at(sunday(y, 4, 1), 2),
    };
    base + if on { 3600 } else { 0 }
}

/// "(UTC+7) Jakarta", as the list shows it at `now`.
pub fn zone_name(zone: Zone, now: i64) -> String {
    let name = ZONES.get(zone.0).map_or("", |z| z.0);
    if name == "UTC" {
        return name.into();
    }
    let s = ahead(zone, now) / 60;
    let half = if s % 60 != 0 { format!(":{:02}", s.abs() % 60) } else { String::new() };
    format!("(UTC{}{}{half}) {}", if s < 0 { '-' } else { '+' }, s.abs() / 60, if name.is_empty() { "This device" } else { name })
}

/// The money a symbol is priced in, and what one unit of it is.
pub fn unit(symbol: &str) -> (Option<&'static str>, Option<&'static str>) {
    let n = symbol.to_uppercase();
    let has = |words: &[&str]| words.iter().any(|w| n.starts_with(w));
    let per = if has(&["XAU", "XAG", "GOLD", "SILVER", "PAXG"]) {
        Some("oz")
    } else if has(&["USOIL", "UKOIL", "XTI", "XBR", "WTI", "BRENT", "USCRUDE"]) {
        Some("bbl")
    } else {
        None
    };
    const MONEY: [&str; 16] = ["USDT", "USDC", "FDUSD", "USD", "EUR", "GBP", "JPY", "CHF", "AUD", "NZD", "CAD", "CNH", "SGD", "ZAR", "TRY", "IDR"];
    // The quote is the last money named, wherever the broker's own suffix starts.
    let quote = MONEY.iter().filter_map(|m| n.rfind(m).filter(|i| *i > 0).map(|i| (i, *m))).max_by_key(|x| (x.0, x.1.len())).map(|x| x.1);
    (quote.or(per.map(|_| "USD")), per)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(text: &str) -> State {
        let mut s: State = serde_json::from_str(text).unwrap();
        s.sanitize();
        s
    }

    #[test]
    fn an_old_file_loads_and_untouched_colours_take_the_new_standard() {
        let mut old = serde_json::to_value(State::default()).unwrap();
        let o = old.as_object_mut().unwrap();
        o.remove("chart");
        o.remove("chart_rev");
        o.remove("chart_templates");
        let s = load(&old.to_string());
        assert_eq!(s.chart_rev, 1);
        assert_eq!(s.chart.symbol, SymbolSet::default());
        assert_eq!(s.chart.canvas.mark, [true, true, false], "the watermark says what it said");
        // Saved and loaded again, nothing more changes.
        let again = load(&serde_json::to_string(&s).unwrap());
        assert_eq!(again.chart, s.chart);
    }

    #[test]
    fn whoever_chose_colours_keeps_the_look() {
        let old = r#"{"dark": true, "utc": true, "grid": false, "look": {"background": [1, 2, 3], "down_body": [9, 9, 9]}}"#;
        let s = load(old);
        assert_eq!(s.look["background"], [1, 2, 3]);
        assert!(s.utc && !s.grid && s.chart.scales.last_follows);
        // The candles they did not change were the old blue; the ones they did are theirs.
        assert_eq!(s.chart.symbol.body_color, [solid(0x5B8DEF), None]);
        assert_eq!(s.chart.symbol.wick_color, [solid(0x5B8DEF), None]);
        // Another theme has candles of its own.
        let s = load(r#"{"theme": 2, "look": {"text": [1, 1, 1]}}"#);
        assert_eq!(s.chart.symbol, SymbolSet::default());
    }

    #[test]
    fn cancel_puts_every_setting_back_and_keeps_the_work() {
        let mut s = State::default();
        let start = serde_json::to_value(&s).unwrap();
        let before = Before::of(&s);
        s.chart.symbol.body_color[0] = Some([1, 2, 3, 4]);
        s.chart.canvas.gradient = true;
        s.smc.watermark.on = true;
        s.look.insert("grid".into(), [1, 1, 1]);
        (s.dark, s.utc, s.grid, s.sound, s.hide_tags, s.hide_ticket) = (false, true, false, false, true, true);
        (s.size, s.corners, s.theme, s.agent_control) = (2, 2, 3, true);
        (s.layout.panes[0].log, s.layout.panes[0].ratio) = (true, Some(2.0));
        let alert = crate::state::Alert::new(s.watch[0].clone(), 2.0, 1.0);
        s.alerts.push(alert);
        s.chart_templates.insert("mine".into(), Template::of(&s));
        before.restore(&mut s);
        assert_eq!((s.alerts.len(), s.chart_templates.len()), (1, 1));
        s.alerts.clear();
        s.chart_templates.clear();
        assert_eq!(serde_json::to_value(&s).unwrap(), start);
    }

    #[test]
    fn a_template_brings_the_look_and_leaves_the_rest() {
        let mut s = State::default();
        s.chart.symbol.zone = String::from("Tokyo").into();
        s.chart.trading.volume = 0.3;
        s.chart.alerts.sound = false;
        ready()[0].1.put(&mut s);
        assert_eq!(s.chart.canvas.back[0], solid(0xFFFFFF));
        assert_eq!(s.chart.symbol.body_color[0], Some([149, 117, 205, 255]));
        assert_eq!((String::from(s.chart.symbol.zone).as_str(), s.chart.trading.volume, s.chart.alerts.sound), ("Tokyo", 0.3, false));
        s.look.insert("up_body".into(), [1, 1, 1]);
        s.look.insert("accent".into(), [2, 2, 2]);
        standard(&mut s);
        assert_eq!(s.chart.symbol.body_color, [None; 2]);
        assert_eq!(s.look.keys().collect::<Vec<_>>(), ["accent"]);
    }

    #[test]
    fn a_colour_of_the_look_wins_when_it_is_chosen_last() {
        let mut c = ready()[0].1.set;
        c.forget("up_body");
        assert_eq!((c.symbol.body_color[0], c.symbol.wick_color[0]), (None, None));
        assert!(c.symbol.body_color[1].is_some());
        c.forget_all();
        assert_eq!((c.symbol.body_color[1], c.canvas.back[0], c.canvas.text), (None, None, None));
    }

    #[test]
    fn zones_know_summer_time() {
        let t = |text: &str| chrono::DateTime::parse_from_rfc3339(text).unwrap().timestamp();
        let hours = |zone: &str, at: &str| f64::from(ahead(String::from(zone).into(), t(at))) / 3600.0;
        assert_eq!(hours("Jakarta", "2026-07-01T00:00:00Z"), 7.0);
        assert_eq!(hours("Kolkata", "2026-07-01T00:00:00Z"), 5.5);
        // New York 2026: 8 March 07:00 UTC to 1 November 06:00 UTC.
        assert_eq!(hours("New York", "2026-03-08T06:59:59Z"), -5.0);
        assert_eq!(hours("New York", "2026-03-08T07:00:00Z"), -4.0);
        assert_eq!(hours("New York", "2026-11-01T05:59:59Z"), -4.0);
        assert_eq!(hours("New York", "2026-11-01T06:00:00Z"), -5.0);
        // London 2026: 29 March 01:00 UTC to 25 October 01:00 UTC.
        assert_eq!(hours("London", "2026-03-29T00:59:59Z"), 0.0);
        assert_eq!(hours("London", "2026-03-29T01:00:00Z"), 1.0);
        assert_eq!(hours("London", "2026-10-25T01:00:00Z"), 0.0);
        // Sydney 2026: 4 April 16:00 UTC to 3 October 16:00 UTC.
        assert_eq!(hours("Sydney", "2026-04-04T15:59:59Z"), 11.0);
        assert_eq!(hours("Sydney", "2026-04-04T16:00:00Z"), 10.0);
        assert_eq!(hours("Sydney", "2026-10-03T16:00:00Z"), 11.0);
        assert_eq!(hours("Auckland", "2026-01-01T00:00:00Z"), 13.0);
        assert_eq!(zone_name(String::from("Jakarta").into(), 0), "(UTC+7) Jakarta");
        assert_eq!(zone_name(String::from("Kolkata").into(), 0), "(UTC+5:30) Kolkata");
        assert_eq!(String::from(Zone::from("Nowhere".to_string())), "");
    }

    #[test]
    fn symbols_name_their_money_and_unit() {
        assert_eq!(unit("XAUUSD.sc"), (Some("USD"), Some("oz")));
        assert_eq!(unit("GOLD.i#"), (Some("USD"), Some("oz")));
        assert_eq!(unit("USDJPYm"), (Some("JPY"), None));
        assert_eq!(unit("BTCUSDT"), (Some("USDT"), None));
        assert_eq!(unit("USOIL"), (Some("USD"), Some("bbl")));
        assert_eq!(unit("US500"), (None, None));
    }
}
