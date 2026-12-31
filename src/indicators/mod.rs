//! Indicator registry. Formulas follow TradingView / TA-Lib definitions.

pub mod math;
pub mod auto_fib;
mod extra;
pub mod higher;
pub mod inputs;
mod library;
pub mod luxalgo_smc;
pub mod msb;
pub mod structure;

use crate::core::Bar;
pub use library::ALL;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Line,
    Histogram,
    /// Small cross markers (SAR, fractals, pivots).
    Marks,
    /// A plus sign on each value (Pine's `plot.style_cross`).
    Crosses,
}

#[derive(Debug, Clone)]
pub struct Plot {
    pub name: &'static str,
    pub values: Vec<f64>,
    pub style: Style,
}

pub type Rgba = [u8; 4];

/// Stands for the chart's own text colour, light on dark themes and dark on light ones.
pub const INK: Rgba = [1, 2, 3, 0];

/// Extra things a pasted script draws. Positions are (bar number, price).
#[derive(Debug, Clone)]
pub enum Art {
    /// Per-bar colours of the plot with this number.
    Tint { plot: usize, colors: Vec<Option<Rgba>> },
    Line { a: (f64, f64), b: (f64, f64), color: Rgba, width: f32, left: bool, right: bool, dash: u8 },
    /// `dash` of a line: 0 solid, 1 dashed, 2 dotted. `halign`: where the text sits across the box, -1 left, 0 centre, 1 right.
    Box { a: (f64, f64), b: (f64, f64), fill: Option<Rgba>, border: Option<Rgba>, text: String, ink: Rgba, halign: i8, size: f32 },
    /// `side` is -1 below the point, 1 above it, 0 on it, 2 right of it and -2 left of it;
    /// 3 and -3 are right and left of it too, but standing on its height.
    Text { at: (f64, f64), text: String, ink: Rgba, back: Option<Rgba>, side: i8, size: f32 },
    /// Space between two series, coloured per bar.
    Fill { a: Vec<f64>, b: Vec<f64>, colors: Vec<Option<Rgba>> },
    Back(Vec<Option<Rgba>>),
    Candles(Vec<Option<Rgba>>),
    /// A line of text about the whole run, such as a backtest result.
    Note(String),
}

/// A price box from bar `start` to bar `end` (order blocks, fair value gaps).
#[derive(Debug, Clone)]
pub struct Zone {
    pub start: usize,
    pub end: usize,
    pub top: f64,
    pub bottom: f64,
    pub bullish: bool,
    pub label: &'static str,
    /// Internal structure, drawn thinner and dashed (LuxAlgo's internal breaks).
    pub minor: bool,
    /// Its own colour; without one it takes the up or down colour.
    pub color: Option<[u8; 3]>,
    /// A price level: a line with its label and price at its left end.
    pub level: bool,
    /// For a level: shade the band between it and the level before it.
    pub fill: bool,
}

#[derive(Debug, Default, Clone)]
pub struct Output {
    pub plots: Vec<Plot>,
    pub zones: Vec<Zone>,
    /// Horizontal guide levels for oscillator panes.
    pub levels: Vec<f64>,
    pub art: Vec<Art>,
    /// What `art` shows, for those who read the chart instead of looking at it. Not drawn.
    pub marks: Vec<Zone>,
}

pub struct Indicator {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    /// Drawn on the price chart (true) or in its own pane.
    pub overlay: bool,
    pub params: &'static [(&'static str, f64)],
    pub calc: fn(&[Bar], &[f64]) -> Output,
}

impl Indicator {
    pub fn defaults(&self) -> Vec<f64> {
        self.params.iter().map(|p| p.1).collect()
    }
    /// Compute with user parameters; missing or invalid ones fall back to defaults.
    pub fn run(&self, bars: &[Bar], params: &[f64]) -> Output {
        if let Some(specs) = specs(self.id) {
            return (self.calc)(bars, &inputs::clean(specs, params));
        }
        let p: Vec<f64> = self
            .params
            .iter()
            .enumerate()
            .map(|(i, d)| match params.get(i) {
                Some(&v) if v.is_finite() && v > 0.0 && v <= 5000.0 => v,
                _ => d.1,
            })
            .collect();
        (self.calc)(bars, &p)
    }
}

/// The ones the list shows first: each gives TradingView's output (tests/tradingview.rs).
/// Every other indicator starts in the Archive group, still found by id and by search; the
/// person moves indicators in and out of it (`State::archived`).
pub const KEPT: [&str; 14] = ["sma", "ema", "ema9", "ema21", "ema34", "ema90", "rsi", "stoch", "sr", "autofib", "autofib_ext", "sma_cross", "msb_ob", "smc"];

/// How a kept indicator's plot is drawn when the person has not styled it: colour,
/// width and dash (0 solid, 1 dashed, 2 dotted), as on the TradingView setup it copies.
pub fn look(id: &str, plot: usize) -> Option<([u8; 3], f32, u8)> {
    Some(match (id, plot) {
        // Moving average crossover, in the script's colours.
        ("sma_cross", 0) => ([255, 109, 0], 1.4, 0),
        ("sma_cross", 1) => ([67, 160, 71], 1.4, 0),
        ("sma_cross", 2) => ([41, 98, 255], 4.0, 0),
        ("ema_cross", 0) => ([232, 50, 60], 2.6, 0),
        ("ema_cross", 1) => ([245, 194, 66], 2.6, 0),
        ("sma", 0) => ([255, 152, 0], 2.0, 0),
        ("ema" | "ema9", 0) => ([176, 97, 224], 2.0, 0),
        ("ema21", 0) => ([41, 98, 255], 2.0, 0),
        ("ema34", 0) => ([0, 188, 212], 2.0, 0),
        ("ema90", 0) => ([239, 83, 80], 2.0, 0),
        // RSI 14: purple line, dotted pink average.
        ("rsi", 0) => ([126, 87, 194], 1.8, 0),
        ("rsi", 1) => ([233, 30, 99], 1.6, 2),
        ("stoch", 0) => ([41, 98, 255], 1.5, 0),
        ("stoch", 1) => ([255, 109, 0], 1.5, 0),
        ("volume", 1) => ([255, 179, 0], 1.5, 0),
        _ => return None,
    })
}

/// The short title TradingView shows in the chart legend, where it has one.
pub fn short_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "rsi" => "RSI",
        "sma_cross" => "Moving average crossover",
        "msb_ob" => "MSB-OB",
        "smc" => "LuxAlgo - Smart Money Concepts",
        "stoch" => "Stoch",
        "volume" => "Vol",
        "sma" => "MA",
        "ema" | "ema9" | "ema21" | "ema34" | "ema90" => "EMA",
        _ => return None,
    })
}

/// In the Archive group unless the person moved it.
pub fn archived(id: &str) -> bool {
    !KEPT.contains(&id)
}

/// Where a group stands in the chart's legend, so that rows of one colour stay together:
/// yellow and orange first, then green and teal, then the rest.
pub fn legend_rank(group: Option<&str>) -> u8 {
    match group {
        Some("Moving averages") => 0,
        Some("Volatility") => 1,
        Some("Structure") => 2,
        Some("Trend") => 3,
        Some("Momentum") => 4,
        Some("Volume") => 5,
        Some("Statistics") => 6,
        _ => 7,
    }
}

/// Support / Resistance from the candles of the timeframe it is locked to (`lock`), drawn
/// on the chart's candles; the settings as the person set them in `params`.
pub fn sr_locked(chart: &[Bar], lock: &[Bar], params: &[f64]) -> Output {
    let Some(ind) = by_id("sr") else { return Output::default() };
    let p: Vec<f64> = ind.params.iter().enumerate().map(|(i, d)| params.get(i).copied().filter(|v| v.is_finite() && *v > 0.0 && *v <= 5000.0).unwrap_or(d.1)).collect();
    let n = |v: f64| (v.round() as usize).max(1);
    structure::pivots_locked(chart, lock, n(p[1]), n(p[2]), p[3] < 1.5)
}

/// The typed settings of an indicator that has them.
pub fn specs(id: &str) -> Option<&'static [inputs::Spec]> {
    Some(match id {
        "smc" => &luxalgo_smc::SPECS,
        "msb_ob" => &msb::SPECS,
        "autofib" | "autofib_ext" => &auto_fib::SPECS,
        "sma_cross" => &library::CROSS_SPECS,
        _ => return None,
    })
}

/// Settings as saved or given, made whole: what is missing takes its default.
pub fn whole(id: &str, params: &[f64]) -> Vec<f64> {
    match (specs(id), by_id(id)) {
        (Some(specs), _) => inputs::clean(specs, params),
        (None, Some(ind)) => ind.params.iter().enumerate().map(|(i, d)| params.get(i).copied().filter(|v| v.is_finite()).unwrap_or(d.1)).collect(),
        _ => params.to_vec(),
    }
}

/// The settings of a kept indicator in words, as the legend shows them after its name.
pub fn legend_inputs(id: &str, params: &[f64]) -> Vec<String> {
    let first = |n: usize| params.iter().take(n).map(f64::to_string).collect();
    match id {
        // These keep switches and colours as numbers, which say nothing in a legend.
        "smc" | "msb_ob" => Vec::new(),
        "rsi" => first(1),
        "sma_cross" => first(2),
        "autofib" | "autofib_ext" => {
            let mut out: Vec<String> = first(2);
            out.push(auto_fib::EXTEND[params.get(3).map_or(2, |v| *v as usize).min(3)].into());
            out
        }
        // Support / Resistance names its timeframe and leaves out the numbers behind the menus.
        "sr" => {
            let code = params.first().map_or(2.0, |v| v.round());
            vec![structure::PIVOT_LOCKS.iter().find(|l| f64::from(l.0) == code).map_or("Daily", |l| l.1).into()]
        }
        _ => first(params.len()),
    }
}

/// The other timeframes (by `core::TIMEFRAMES` index) whose own candles a study uses.
pub fn needs(id: &str, params: &[f64]) -> Vec<usize> {
    let at = |secs: i64| crate::core::TIMEFRAMES.iter().position(|t| t.1 == secs && secs > 0);
    match id {
        "sr" => structure::pivot_lock(params).into_iter().collect(),
        "smc" => luxalgo_smc::Settings::read(&whole(id, params)).needs().into_iter().filter_map(at).collect(),
        "sma_cross" => params.get(2).filter(|v| **v > 0.0).and_then(|v| at(*v as i64)).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Run a study that uses other timeframes' own candles; None for every other one.
pub fn run_with(id: &str, bars: &[Bar], params: &[f64], own: higher::Own) -> Option<Output> {
    Some(match id {
        "sr" => {
            let secs = structure::pivot_lock(params).map(|k| crate::core::secs(k))?;
            let lock = own.iter().find(|o| o.0 == secs && !o.1.is_empty())?.1;
            sr_locked(bars, lock, params)
        }
        "smc" => luxalgo_smc::output(bars, &whole(id, params), own),
        "sma_cross" => library::crossover(bars, &whole(id, params), own),
        _ => return None,
    })
}

pub fn by_id(id: &str) -> Option<&'static Indicator> {
    ALL.iter().find(|i| i.id == id)
}

/// What an indicator mostly draws, for its icon in the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Line,
    Bands,
    Histogram,
    Dots,
    Boxes,
}

/// Found once by running every indicator on a small made-up chart.
pub fn kind(id: &str) -> Kind {
    static KINDS: std::sync::OnceLock<std::collections::HashMap<&'static str, Kind>> = std::sync::OnceLock::new();
    let kinds = KINDS.get_or_init(|| {
        let bars: Vec<Bar> = (0..200)
            .map(|i| {
                let x = i as f64;
                let c = 100.0 + (x / 7.0).sin() * 8.0 + (x / 3.0).cos() * 2.0;
                Bar { t: i * 3600, o: c - (x / 2.0).sin(), h: c + 2.0, l: c - 2.0, c, v: 100.0 + (x / 5.0).sin() * 40.0 }
            })
            .collect();
        ALL.iter()
            .map(|ind| {
                let o = ind.run(&bars, &ind.defaults());
                let named = |n: &str| o.plots.iter().any(|p| p.name.contains(n));
                let kind = if !o.zones.is_empty() || o.art.iter().any(|a| matches!(a, Art::Box { .. })) {
                    Kind::Boxes
                } else if o.plots.first().is_some_and(|p| p.style == Style::Histogram) {
                    Kind::Histogram
                } else if o.plots.first().is_some_and(|p| p.style == Style::Marks) {
                    Kind::Dots
                } else if ind.overlay && named("Upper") && named("Lower") {
                    Kind::Bands
                } else {
                    Kind::Line
                };
                (ind.id, kind)
            })
            .collect()
    });
    kinds.get(id).copied().unwrap_or(Kind::Line)
}
