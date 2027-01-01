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
    /// The first-run questions were answered or skipped.
    pub onboarded: bool,
    /// What to call the person.
    pub name: String,
    pub dark: bool,
    /// Which of the four colour themes; see `theme::FAMILIES`.
    pub theme: u8,
    /// Chart times in UTC instead of this computer's zone.
    pub utc: bool,
    pub layout: Layout,
    pub saved: BTreeMap<String, Layout>,
    /// The sizes of the window's cards; None is the usual ones.
    #[serde(deserialize_with = "or_none")]
    pub tiles: Option<crate::tiles::Node>,
    /// The sizes kept with each saved layout.
    pub saved_tiles: BTreeMap<String, crate::tiles::Node>,
    pub watch: Vec<Symbol>,
    /// Symbols kept at the top of the watchlist; None until the person pins or unpins one,
    /// and until then gold, bitcoin and oil stand there.
    pub pins: Option<Vec<Symbol>>,
    pub folders: Vec<crate::watch::Folder>,
    /// Keyed by `drawing_key`.
    pub drawings: BTreeMap<String, Vec<Drawing>>,
    pub alerts: Vec<Alert>,
    /// Saved drawing styles, by name.
    pub templates: Vec<(String, crate::draw::Look)>,
    pub show_watch: bool,
    /// The drawing tools' strip.
    pub show_tools: bool,
    /// The cards folded to a thin strip.
    pub folded: Folded,
    /// Keep the indicator names and the chart's buy and sell buttons out of sight.
    pub hide_tags: bool,
    /// Where the person put the movable parts of the chart.
    pub docks: Docks,
    pub hide_ticket: bool,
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
    /// Also send the account's money and open trades to the phone.
    pub phone_account: bool,
    /// Let the phone ask this PC to change the MetaTrader account.
    pub phone_switch: bool,
    /// Money is also shown in this currency, such as IDR; empty is off.
    pub second_currency: String,
    /// One unit of the account's currency in the second one, typed by the person; 0 takes the day's rate.
    pub second_rate: f64,
    /// The replay video's choices, as its box last had them.
    pub replay: serde_json::Value,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folded {
    pub tools: bool,
    pub watch: bool,
    pub trade: bool,
    pub order: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Docks {
    /// The chart's buy and sell block, as a share of the free room across and down; None
    /// is its usual place.
    pub ticket: Option<[f32; 2]>,
}

/// Something this version cannot read counts as not there, so it never costs the whole file.
fn or_none<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

/// Where a block of `size` goes in `area`, given its saved share of the free room.
pub fn placed(at: [f32; 2], area: [f32; 4], size: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| area[i] + (area[i + 2] - size[i]).max(0.0) * at[i].clamp(0.0, 1.0))
}

/// The reverse.
pub fn share_of(pos: [f32; 2], area: [f32; 4], size: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| {
        let room = (area[i + 2] - size[i]).max(1.0);
        (pos[i] - area[i]).clamp(0.0, room) / room
    })
}

pub fn drawing_key(s: &Symbol) -> String {
    format!("{:?}:{}", s.src, s.name)
}

impl Default for State {
    fn default() -> Self {
        let b = |n: &str| Symbol::new(Source::Binance, n);
        State {
            onboarded: false,
            name: String::new(),
            dark: true,
            theme: 0,
            utc: false,
            layout: Layout { count: 1, panes: vec![Pane::default()] },
            saved: BTreeMap::new(),
            tiles: None,
            saved_tiles: BTreeMap::new(),
            pins: None,
            folders: Vec::new(),
            watch: vec![
                // No MetaTrader names: each broker spells its own, and its Market Watch fills the list.
                b("BTCUSDT"), b("ETHUSDT"), b("SOLUSDT"), b("BNBUSDT"), b("XRPUSDT"), b("PAXGUSDT"),
            ],
            drawings: BTreeMap::new(),
            alerts: Vec::new(),
            templates: Vec::new(),
            show_watch: true,
            show_tools: true,
            folded: Folded::default(),
            hide_tags: false,
            docks: Docks::default(),
            hide_ticket: false,
            smc: Default::default(),
            look: Default::default(),
            looks: BTreeMap::new(),
            custom: Vec::new(),
            agent_control: false,
            phone_relay: false,
            phone_account: false,
            phone_switch: false,
            second_currency: String::new(),
            second_rate: 0.0,
            replay: serde_json::Value::Null,
            size: 0,
            compact: false,
            corners: 0,
            blur: true,
            grid: true,
            past_levels: false,
            long_levels: true,
            opening_tf: None,
            custom_tfs: Vec::new(),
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
        self.archive.get(id).copied().unwrap_or_else(|| self.put_away(id))
    }

    /// Whether it lies in the Archive with no word from the person: not one that is a
    /// favorite or on the chart.
    fn put_away(&self, id: &str) -> bool {
        crate::indicators::archived(id) && !self.favorites.iter().any(|f| f == id) && !self.layout.panes.iter().any(|p| p.studies.iter().any(|s| s.id == id))
    }

    /// Move an indicator into the Archive group or out of it.
    pub fn set_archived(&mut self, id: &str, away: bool) {
        if self.put_away(id) == away {
            self.archive.remove(id);
        } else {
            self.archive.insert(id.to_string(), away);
        }
    }

    pub fn tiles(&mut self) -> &mut crate::tiles::Node {
        self.tiles.get_or_insert_with(crate::tiles::Node::standard)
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
        self.tiles = self.tiles.take().map(crate::tiles::Node::settled);
        self.saved_tiles = std::mem::take(&mut self.saved_tiles).into_iter().map(|(name, t)| (name, t.settled())).collect();
        self.opening_tf = self.opening_tf.filter(|k| crate::core::known(*k));
        self.custom_tfs.retain(|k| *k >= crate::core::TIMEFRAMES.len() && crate::core::known(*k));
        let l = &mut self.layout;
        // One, two or four charts. Drawings are kept by symbol, so none goes with a chart.
        if !matches!(l.count, 1 | 2 | 4) {
            l.count = 1;
        }
        l.panes.truncate(l.count);
        if l.panes.is_empty() {
            l.panes.push(Pane::default());
        }
        let first = l.panes[0].clone();
        l.panes.resize(l.count, first);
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
        s.layout.panes = vec![Pane::default(); 4];
        s.save(&path).unwrap();
        let back = State::load(&path);
        assert!(!back.dark);
        assert_eq!((back.layout.count, back.layout.panes.len()), (4, 4), "several charts stay");
        s.layout.count = 3;
        s.save(&path).unwrap();
        let back = State::load(&path);
        assert_eq!((back.layout.count, back.layout.panes.len()), (1, 1), "a number no tile offers opens as one");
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
        assert!(back.archived("sma") && back.archived("autofib_ext") && !back.archived("autofib"));
        back.favorites.push("sma".into());
        assert!(!back.archived("sma"), "a favorite stays in reach");
        back.set_archived("sma", true);
        assert!(back.archived("sma"));
    }

    #[test]
    fn old_timeframes_open_as_they_were_and_custom_ones_are_kept() {
        let seven = crate::core::read_timeframe("7m").unwrap();
        let text = format!(r#"{{"layout":{{"count":1,"panes":[{{"tf":10}},{{"tf":{seven}}},{{"tf":77}}]}},"opening_tf":12,"custom_tfs":[{seven},5,999999]}}"#);
        let mut s: State = serde_json::from_str(&text).unwrap();
        s.sanitize();
        assert_eq!(s.layout.panes.iter().map(|p| crate::core::label(p.tf)).collect::<Vec<_>>(), ["1D"]);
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
    use super::{placed, share_of, State};

    #[test]
    fn blocks_stay_inside_and_where_they_are_put() {
        let (area, size) = ([10.0, 20.0, 400.0, 300.0], [100.0, 50.0]);
        assert_eq!(share_of([900.0, -5.0], area, size), [1.0, 0.0]);
        assert_eq!(placed([1.0, 0.0], area, size), [310.0, 20.0]);
        let back = placed(share_of([15.0, 140.0], area, size), area, size);
        assert!((back[0] - 15.0).abs() < 0.01 && (back[1] - 140.0).abs() < 0.01);
    }

    #[test]
    fn a_file_with_moved_cards_still_loads() {
        let load = |tiles: &str| {
            let text = format!(r#"{{"dark":false,"tiles":{tiles},"docks":{{"top":"Bottom","tools":"Right","watch":"Left","trade":"Top","ticket":[0.5,0.2],"tags":[0.1,0.1]}}}}"#);
            let mut s: State = serde_json::from_str(&text).unwrap();
            s.sanitize();
            s
        };
        let moved = r#"{"Split":{"down":false,"kids":[{"share":1.0,"node":{"Cards":{"cards":["Watch","News","Indicators"],"on":2}}},{"share":2.0,"node":{"Cards":{"cards":["Trade"],"on":0}}}]}}"#;
        for tiles in [moved, r#"{"Cards":{"cards":["Unknown"],"on":0}}"#, "null"] {
            let mut s = load(tiles);
            assert!(!s.dark && s.show_tools && !s.folded.watch);
            assert_eq!(s.docks.ticket, Some([0.5, 0.2]));
            assert_eq!(*s.tiles(), crate::tiles::Node::standard());
        }
    }
}
