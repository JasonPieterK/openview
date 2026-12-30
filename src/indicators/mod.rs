//! Indicator registry. Formulas follow TradingView / TA-Lib definitions.

pub mod math;
mod extra;
mod library;
pub mod msb;
pub mod smc_rules;
pub mod structure;

use crate::core::Bar;
pub use library::ALL;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Line,
    Histogram,
    /// Small cross markers (SAR, fractals, pivots).
    Marks,
}

#[derive(Debug, Clone)]
pub struct Plot {
    pub name: &'static str,
    pub values: Vec<f64>,
    pub style: Style,
}

pub type Rgba = [u8; 4];

/// Extra things a pasted script draws. Positions are (bar number, price).
#[derive(Debug, Clone)]
pub enum Art {
    /// Per-bar colours of the plot with this number.
    Tint { plot: usize, colors: Vec<Option<Rgba>> },
    Line { a: (f64, f64), b: (f64, f64), color: Rgba, width: f32, left: bool, right: bool },
    /// `halign`: where the text sits across the box, -1 left, 0 centre, 1 right.
    Box { a: (f64, f64), b: (f64, f64), fill: Option<Rgba>, border: Option<Rgba>, text: String, ink: Rgba, halign: i8 },
    /// `side` is -1 below the point, 1 above it, 0 on it.
    Text { at: (f64, f64), text: String, ink: Rgba, back: Option<Rgba>, side: i8 },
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
pub const KEPT: [&str; 17] = ["sma", "ema", "ema9", "ema21", "ema34", "ema90", "rsi", "stoch", "orderblocks", "fvg", "bos", "sr", "autofib", "autofib_ext", "sma_cross", "msb_ob", "smc"];

/// How a kept indicator's plot is drawn when the person has not styled it: colour,
/// width and dash (0 solid, 1 dashed, 2 dotted), as on the TradingView setup it copies.
pub fn look(id: &str, plot: usize) -> Option<([u8; 3], f32, u8)> {
    Some(match (id, plot) {
        // Moving average crossover: red fast line, yellow slow line.
        ("sma_cross" | "ema_cross", 0) => ([232, 50, 60], 2.6, 0),
        ("sma_cross" | "ema_cross", 1) => ([245, 194, 66], 2.6, 0),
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
        "smc" => "SMC",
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

/// Smart Money Concept: structure, order blocks, equal highs and lows, gaps, MSB & OB and
/// support / resistance in one indicator, each part with its switch (see
/// `library::SMC_PARAMS`). `lock`: the candles of the timeframe support / resistance is
/// locked to, when the chart has them.
pub fn smc_output(b: &[Bar], lock: Option<&[Bar]>, params: &[f64]) -> Output {
    if b.is_empty() {
        return Output::default();
    }
    let p: Vec<f64> = library::SMC_PARAMS.iter().enumerate().map(|(i, d)| params.get(i).copied().filter(|v| v.is_finite() && *v > 0.0 && *v <= 5000.0).unwrap_or(d.1)).collect();
    let n = |v: f64| (v.round() as usize).max(1);
    let on = |k: usize| p[k] < 1.5;
    let o = smc_rules::Options { internal_len: n(p[1]), swing_len: n(p[3]), atr_filter: p[8] < 1.5, close_mitigation: p[9] >= 1.5, ..Default::default() };
    let mut out = Output::default();
    if on(0) || on(2) {
        let s = structure::break_of_structure(b, o.internal_len, o.swing_len);
        out.zones.extend(s.zones.into_iter().filter(|z| if z.minor { on(0) } else { on(2) }));
    }
    let blocks = structure::order_blocks_with(b, &o, if on(4) { n(p[5]) } else { 0 }, if on(6) { n(p[7]) } else { 0 });
    out.zones.extend(blocks.zones);
    if on(10) {
        out.zones.extend(structure::equal_highs_lows(b, n(p[11]), p[12]).zones);
    }
    if on(13) {
        out.zones.extend(structure::fair_value_gaps_with(b, 250, n(p[15]), on(14)).zones);
    }
    if on(16) {
        let m = library::msb_part(b, n(p[17]), p[18]);
        out.art.extend(m.art);
    }
    if on(19) {
        let sr = [p[20], 15.0, p[21], 1.0];
        let levels = match lock {
            Some(l) if !l.is_empty() => sr_locked(b, l, &sr),
            _ => by_id("sr").map(|i| i.run(b, &sr)).unwrap_or_default(),
        };
        out.zones.extend(levels.zones);
    }
    out
}

/// The timeframe a study's support / resistance is locked to, if any.
pub fn pivot_lock_of(id: &str, params: &[f64]) -> Option<usize> {
    match id {
        "sr" => structure::pivot_lock(params),
        "smc" if params.get(19).map_or(true, |v| *v < 1.5) => structure::pivot_lock(&[params.get(20).copied().unwrap_or(2.0)]),
        _ => None,
    }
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
                let kind = if !o.zones.is_empty() {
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
