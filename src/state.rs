//! Everything that is saved between sessions.

use crate::core::{Source, Symbol};
use crate::draw::Drawing;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ChartType {
    #[default]
    Candles,
    Hollow,
    HeikinAshi,
    Bars,
    Line,
    StepLine,
    Area,
    Baseline,
}

impl ChartType {
    pub const ALL: [ChartType; 8] = [
        ChartType::Candles, ChartType::Hollow, ChartType::HeikinAshi, ChartType::Bars,
        ChartType::Line, ChartType::StepLine, ChartType::Area, ChartType::Baseline,
    ];
    pub fn name(self) -> &'static str {
        match self {
            ChartType::Candles => "Candles",
            ChartType::Hollow => "Hollow candles",
            ChartType::HeikinAshi => "Heikin Ashi",
            ChartType::Bars => "Bars",
            ChartType::Line => "Line",
            ChartType::StepLine => "Step line",
            ChartType::Area => "Area",
            ChartType::Baseline => "Baseline",
        }
    }
}

/// How one line of a study is drawn; None keeps the standard look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlotStyle {
    pub color: Option<[u8; 3]>,
    pub width: Option<f32>,
    pub hidden: bool,
    /// 0 solid, 1 dashed, 2 dotted.
    pub dash: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Study {
    pub id: String,
    pub params: Vec<f64>,
    /// Index into `study::SOURCES`.
    pub source: u8,
    /// Bars the lines are moved right (negative: left).
    pub offset: i32,
    pub styles: Vec<PlotStyle>,
    /// Guide levels typed by the person.
    pub levels: Option<Vec<f64>>,
    /// How each guide level is drawn, in the same order.
    pub level_styles: Vec<PlotStyle>,
    /// One bit per timeframe it is not shown on.
    pub hidden_tfs: u32,
    /// Switched off with the eye: kept, but not drawn.
    pub off: bool,
    /// The height of its own pane as a share of the chart's, once the person dragged it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
}

impl Study {
    pub fn new(id: &str, params: Vec<f64>) -> Study {
        Study { id: id.into(), params, ..Study::default() }
    }
    /// As the list adds it: its defaults.
    pub fn standard(id: &str) -> Study {
        Study::new(id, crate::indicators::whole(id, &[]))
    }
    pub fn hidden_on(&self, tf: usize) -> bool {
        self.off || self.hidden_tfs & 1u32.checked_shl(tf as u32).unwrap_or(0) != 0
    }
    /// The plot's style; what the person left unset takes the indicator's own look.
    pub fn style(&self, plot: usize) -> PlotStyle {
        let mut s = self.styles.get(plot).copied().unwrap_or_default();
        if let Some((color, width, dash)) = crate::indicators::look(&self.id, plot) {
            if s.color.is_none() && s.width.is_none() && s.dash == 0 {
                s.dash = dash;
            }
            s.color = s.color.or(Some(color));
            s.width = s.width.or(Some(width));
        }
        s
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Pane {
    pub symbol: Symbol,
    /// Index into `core::TIMEFRAMES`, or a custom one (see `core::timeframe`).
    pub tf: usize,
    pub kind: ChartType,
    pub studies: Vec<Study>,
    pub compare: Option<Symbol>,
    pub log: bool,
    pub percent: bool,
    /// Price per pixel up for one candle per pixel across, once locked; None leaves the two
    /// scales free.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
}

impl Default for Pane {
    fn default() -> Self {
        Pane {
            symbol: Symbol::new(Source::Binance, "BTCUSDT"),
            tf: 3,
            kind: ChartType::Candles,
            studies: vec![
                Study::standard("sma_cross"),
                Study::standard("rsi"),
            ],
            compare: None,
            log: false,
            percent: false,
            ratio: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Alert {
    pub symbol: Symbol,
    pub price: f64,
    /// Fire when the price rises to the level (true) or falls to it.
    pub above: bool,
    pub fired: bool,
}

impl Alert {
    pub fn new(symbol: Symbol, price: f64, last: f64) -> Self {
        Alert { symbol, price, above: price > last, fired: false }
    }
    /// True exactly once, when `last` reaches the level.
    pub fn check(&mut self, last: f64) -> bool {
        let reached = if self.above { last >= self.price } else { last <= self.price };
        let fire = reached && !self.fired;
        self.fired |= reached;
        fire
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Layout {
    pub count: usize,
    pub panes: Vec<Pane>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub dark: bool,
    /// Which of the four colour themes; see `theme::FAMILIES`.
    pub theme: u8,
    /// Chart times in UTC instead of this computer's zone.
    pub utc: bool,
    pub layout: Layout,
    pub saved: BTreeMap<String, Layout>,
    /// Where the cards sit in the window; None until `sanitize` builds it from `docks`.
    pub tiles: Option<crate::tiles::Node>,
    /// The arrangement kept with each saved layout.
    pub saved_tiles: BTreeMap<String, crate::tiles::Node>,
    pub watch: Vec<Symbol>,
    /// Keyed by `drawing_key`.
    pub drawings: BTreeMap<String, Vec<Drawing>>,
    pub alerts: Vec<Alert>,
    /// Saved drawing styles, by name.
    pub templates: Vec<(String, crate::draw::Look)>,
    pub show_watch: bool,
    /// Keep the indicator names and the chart's buy and sell buttons out of sight.
    pub hide_tags: bool,
    /// Where each movable part of the window sits.
    pub docks: Docks,
    pub hide_ticket: bool,
    /// Ease panels, prices and transitions.
    pub motion: bool,
    pub smc: crate::smc::Smc,
    /// Colours that differ from the theme, and the looks saved by name.
    pub look: crate::look::Look,
    pub looks: BTreeMap<String, crate::look::Look>,
    /// Indicators made from formulas.
    pub custom: Vec<crate::custom::Custom>,
    /// Whether a local agent may read and change the app. Off until switched on.
    pub agent_control: bool,
    /// Send gold and forex to the phone signed in to the same account.
    pub phone_relay: bool,
    /// App size: 0 medium, 1 small, 2 large.
    pub size: u8,
    pub compact: bool,
    /// 0 round, 1 soft, 2 square.
    pub corners: u8,
    pub blur: bool,
    pub grid: bool,
    /// Support, resistance and pivot lines of finished periods.
    pub past_levels: bool,
    /// The running period's lines cross the whole chart; off, they start with their period.
    pub long_levels: bool,
    /// Timeframe the charts open on; `None` keeps the last one.
    pub opening_tf: Option<usize>,
    /// Timeframes the person made, in the picker's order.
    pub custom_tfs: Vec<usize>,
    pub start_home: bool,
    /// The day's move under each price in the watchlist.
    pub watch_change: bool,
    pub check_updates: bool,
    /// Hours ahead of UTC at which crypto's day is counted for pivots. MetaTrader brokers use 2 or 3.
    pub pivot_day: u8,
    /// Yesterday's prices and the pivot levels in a small table on the chart.
    pub pivot_table: bool,
    /// Hand-set key levels by `drawing_key`; 0 keeps the automatic one.
    pub levels: BTreeMap<String, [f64; 6]>,
    /// Starred indicator ids.
    pub favorites: Vec<String>,
    /// Indicators the person moved: into the Archive (true) or out of it (false).
    pub archive: BTreeMap<String, bool>,
    pub sound: bool,
    /// The phone only.
    pub vibrate: bool,
    /// The Settings window's chart tabs, and the templates saved from them.
    pub chart: crate::chart_set::ChartSet,
    pub chart_templates: BTreeMap<String, crate::chart_set::Template>,
    /// Which version last wrote `chart`; a file from before it has none.
    #[serde(default = "no_chart_yet")]
    pub chart_rev: u8,
}

fn no_chart_yet() -> u8 {
    0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Docks {
    pub top: Side,
    pub tools: Side,
    pub watch: Side,
    pub trade: Side,
    /// The chart's buy and sell block and its indicator names, as a share of the free
    /// room across and down; None is their usual place.
    pub ticket: Option<[f32; 2]>,
    pub tags: Option<[f32; 2]>,
}

impl Default for Docks {
    fn default() -> Self {
        Docks { top: Side::Top, tools: Side::Left, watch: Side::Right, trade: Side::Bottom, ticket: None, tags: None }
    }
}

/// Where a block of `size` goes in `area`, given its saved share of the free room.
pub fn placed(at: [f32; 2], area: [f32; 4], size: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| area[i] + (area[i + 2] - size[i]).max(0.0) * at[i].clamp(0.0, 1.0))
}

/// The reverse, pulled like a magnet to an edge or the middle when within `near`.
pub fn snapped(pos: [f32; 2], area: [f32; 4], size: [f32; 2], near: f32) -> [f32; 2] {
    std::array::from_fn(|i| {
        let room = (area[i + 2] - size[i]).max(1.0);
        let from = (pos[i] - area[i]).clamp(0.0, room);
        for stop in [0.0, 0.5, 1.0] {
            if (from - room * stop).abs() <= near {
                return stop;
            }
        }
        from / room
    })
}

pub fn drawing_key(s: &Symbol) -> String {
    format!("{:?}:{}", s.src, s.name)
}

impl Default for State {
    fn default() -> Self {
        let b = |n: &str| Symbol::new(Source::Binance, n);
        let m = |n: &str| Symbol::new(Source::Mt5, n);
        State {
            dark: true,
            theme: 0,
            utc: false,
            layout: Layout { count: 1, panes: vec![Pane::default()] },
            saved: BTreeMap::new(),
            tiles: None,
            saved_tiles: BTreeMap::new(),
            watch: vec![
                b("BTCUSDT"), b("ETHUSDT"), b("SOLUSDT"), b("BNBUSDT"), b("XRPUSDT"), b("PAXGUSDT"),
                m("XAUUSD"), m("XAGUSD"), m("EURUSD"), m("GBPUSD"), m("USDJPY"),
            ],
            drawings: BTreeMap::new(),
            alerts: Vec::new(),
            templates: Vec::new(),
            show_watch: true,
            hide_tags: false,
            docks: Docks::default(),
            hide_ticket: false,
            motion: true,
            smc: Default::default(),
            look: Default::default(),
            looks: BTreeMap::new(),
            custom: Vec::new(),
            agent_control: false,
            phone_relay: false,
            size: 0,
            compact: false,
            corners: 0,
            blur: true,
            grid: true,
            past_levels: false,
            long_levels: true,
            opening_tf: None,
            custom_tfs: Vec::new(),
            start_home: false,
            watch_change: true,
            check_updates: true,
            pivot_day: 2,
            pivot_table: false,
            levels: BTreeMap::new(),
            favorites: Vec::new(),
            archive: BTreeMap::new(),
            sound: true,
            vibrate: true,
            chart: Default::default(),
            chart_templates: BTreeMap::new(),
            chart_rev: 1,
        }
    }
}

impl State {
    /// One tap: moving average cross, RSI, Smart Money Concepts, Fibonacci and pivot levels, in
    /// the look of the person's TradingView chart.
    pub fn apply_setup(&mut self, pane: usize) {
        if let Some(p) = self.layout.panes.get_mut(pane) {
            p.studies = crate::upgrade::daily_setup();
        }
        self.smc.watermark.on = true;
    }

    /// Whether an indicator sits in the Archive group: where it starts, unless it was moved.
    pub fn archived(&self, id: &str) -> bool {
        self.archive.get(id).copied().unwrap_or_else(|| crate::indicators::archived(id))
    }

    /// Move an indicator into the Archive group or out of it.
    pub fn set_archived(&mut self, id: &str, away: bool) {
        if crate::indicators::archived(id) == away {
            self.archive.remove(id);
        } else {
            self.archive.insert(id.to_string(), away);
        }
    }

    /// The card arrangement, built from the old side settings the first time.
    pub fn tiles(&mut self) -> &mut crate::tiles::Node {
        let d = self.docks;
        self.tiles.get_or_insert_with(|| crate::tiles::Node::standard(d.tools, d.watch, d.trade))
    }

    /// Open a saved layout: its charts, and its arrangement if it kept one.
    pub fn open_layout(&mut self, name: &str) -> bool {
        let Some(layout) = self.saved.get(name) else { return false };
        self.layout = layout.clone();
        if let Some(tiles) = self.saved_tiles.get(name) {
            self.tiles = Some(tiles.clone());
        }
        self.sanitize();
        true
    }

    /// Clamp anything a hand-edited or old file could get wrong.
    pub fn sanitize(&mut self) {
        self.smc.sanitize();
        crate::upgrade::state(self);
        crate::chart_set::upgrade(self);
        self.chart.sanitize();
        self.tiles = self.tiles.take().filter(|t| t.valid());
        self.saved_tiles.retain(|_, t| t.valid());
        self.opening_tf = self.opening_tf.filter(|k| crate::core::known(*k));
        self.custom_tfs.retain(|k| *k >= crate::core::TIMEFRAMES.len() && crate::core::known(*k));
        let l = &mut self.layout;
        if ![1, 2, 4].contains(&l.count) {
            l.count = 1;
        }
        while l.panes.len() < l.count {
            let p = l.panes.last().cloned().unwrap_or_default();
            l.panes.push(p);
        }
        for p in &mut l.panes {
            // Written by a newer version, or by hand.
            if !crate::core::known(p.tf) {
                p.tf = Pane::default().tf;
            }
            p.ratio = p.ratio.filter(|r| r.is_finite() && *r > 0.0);
            for s in &mut p.studies {
                s.height = s.height.filter(|h| h.is_finite() && *h > 0.0 && *h < 1.0);
            }
        }
    }

    /// Missing file: defaults. Unreadable file: keep a `.bad` copy, then defaults.
    pub fn load(path: &Path) -> State {
        let mut s = match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                let _ = std::fs::rename(path, path.with_extension("bad"));
                State::default()
            }),
            Err(_) => State::default(),
        };
        s.sanitize();
        s
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)
    }

    pub fn path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_default();
        base.join("OpenView").join("state.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_loads_and_survives_a_broken_file() {
        let dir = std::env::temp_dir().join(format!("openview-test-{}", std::process::id()));
        let path = dir.join("state.json");
        let mut s = State { dark: false, ..State::default() };
        s.layout.count = 4;
        s.save(&path).unwrap();
        let back = State::load(&path);
        assert!(!back.dark);
        assert_eq!(back.layout.panes.len(), 4);
        std::fs::write(&path, "{nonsense").unwrap();
        assert!(State::load(&path).dark);
        assert!(path.with_extension("bad").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn indicators_move_in_and_out_of_the_archive() {
        let mut s = State::default();
        assert!(s.archived("volume") && s.archived("macd") && !s.archived("ema34"));
        s.set_archived("volume", false);
        s.set_archived("rsi", true);
        let mut back: State = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(!back.archived("volume") && back.archived("rsi"));
        back.set_archived("rsi", false);
        assert_eq!(back.archive.len(), 1, "back at its start needs no note");
    }

    #[test]
    fn old_timeframes_open_as_they_were_and_custom_ones_are_kept() {
        let seven = crate::core::read_timeframe("7m").unwrap();
        let text = format!(r#"{{"layout":{{"count":1,"panes":[{{"tf":10}},{{"tf":{seven}}},{{"tf":77}}]}},"opening_tf":12,"custom_tfs":[{seven},5,999999]}}"#);
        let mut s: State = serde_json::from_str(&text).unwrap();
        s.sanitize();
        assert_eq!(s.layout.panes.iter().map(|p| crate::core::label(p.tf)).collect::<Vec<_>>(), ["1D", "7m", "15m"]);
        assert_eq!((s.opening_tf, s.custom_tfs), (Some(12), vec![seven]));
    }

    #[test]
    fn alert_fires_once() {
        let mut a = Alert::new(Symbol::new(Source::Binance, "BTCUSDT"), 110.0, 100.0);
        assert!(!a.check(109.0));
        assert!(a.check(110.5));
        assert!(!a.check(111.0));
    }
}

#[cfg(test)]
mod dock_tests {
    use super::{placed, snapped};

    #[test]
    fn blocks_snap_and_stay_inside() {
        let (area, size) = ([10.0, 20.0, 400.0, 300.0], [100.0, 50.0]);
        assert_eq!(snapped([15.0, 140.0], area, size, 18.0), [0.0, 0.5]);
        assert_eq!(snapped([900.0, -5.0], area, size, 18.0), [1.0, 0.0]);
        assert_eq!(placed([1.0, 0.0], area, size), [310.0, 20.0]);
    }
}
