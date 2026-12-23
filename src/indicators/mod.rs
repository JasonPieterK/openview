//! Indicator registry. Formulas follow TradingView / TA-Lib definitions.

pub mod math;
mod library;
mod structure;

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

/// A price box from bar `start` to bar `end` (order blocks, fair value gaps).
#[derive(Debug, Clone)]
pub struct Zone {
    pub start: usize,
    pub end: usize,
    pub top: f64,
    pub bottom: f64,
    pub bullish: bool,
    pub label: &'static str,
}

#[derive(Debug, Default, Clone)]
pub struct Output {
    pub plots: Vec<Plot>,
    pub zones: Vec<Zone>,
    /// Horizontal guide levels for oscillator panes.
    pub levels: Vec<f64>,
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

pub fn by_id(id: &str) -> Option<&'static Indicator> {
    ALL.iter().find(|i| i.id == id)
}
