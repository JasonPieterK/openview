//! Settings of the chart's watermark and of the Fibonacci drawings, and what older versions
//! saved for structure and zones.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub on: bool,
    pub label: bool,
    pub color: [u8; 3],
    /// 0 keeps the standard line width.
    #[serde(default)]
    pub width: f32,
    /// 0 solid, 1 dashed, 2 dotted.
    #[serde(default)]
    pub dash: u8,
}

impl Default for Item {
    fn default() -> Self {
        Item { on: false, label: true, color: [120, 123, 134], width: 0.0, dash: 0 }
    }
}

/// One Fibonacci level: of the drawing tools.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub ratio: f64,
    pub color: [u8; 3],
    /// Shown on a retracement.
    pub on: bool,
    /// Shown on an extension.
    pub ext: bool,
    #[serde(default)]
    pub width: f32,
    #[serde(default)]
    pub dash: u8,
}

const fn level(ratio: f64, color: [u8; 3], on: bool, ext: bool) -> Level {
    Level { ratio, color, on, ext, width: 0.0, dash: 0 }
}

/// TradingView's levels and colours.
/// The Fibonacci ratios every set offers.
pub type Levels = [Level; 12];

pub const LEVELS: Levels = [
    level(0.0, [120, 123, 134], true, true), level(0.236, [244, 67, 54], true, true), level(0.382, [129, 199, 132], true, true),
    level(0.5, [76, 175, 80], true, true), level(0.618, [0, 150, 136], true, true), level(0.786, [100, 181, 246], true, true),
    level(1.0, [120, 123, 134], true, true), level(1.272, [129, 199, 132], false, false), level(1.618, [41, 98, 255], true, true),
    level(2.618, [244, 67, 54], true, true), level(3.618, [156, 39, 176], true, true), level(4.236, [233, 30, 99], true, true),
];

/// Older settings files hold fewer levels: each saved one keeps its look, and a ratio
/// that is new here comes in with its default.
fn saved_levels<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Levels, D::Error> {
    let saved: Vec<Level> = Vec::deserialize(d)?;
    let mut out = LEVELS;
    for l in &mut out {
        if let Some(s) = saved.iter().find(|s| (s.ratio - l.ratio).abs() < 1e-9) {
            *l = *s;
        }
    }
    Ok(out)
}

/// How drawn Fibonacci levels are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FibStyle {
    /// Labels at the left end; off puts them at the right.
    pub left: bool,
    pub ratio: bool,
    pub value: bool,
    pub fill: bool,
    /// Count 0 from the other end.
    pub reverse: bool,
    pub extend_left: bool,
    pub extend_right: bool,
    /// The dashed line through the swing points.
    pub trend: bool,
    /// Every level in the text colour, as on the person's TradingView chart; off uses each
    /// level's own colour.
    pub plain: bool,
}

impl Default for FibStyle {
    fn default() -> Self {
        FibStyle { left: false, ratio: true, value: true, fill: false, reverse: false, extend_left: false, extend_right: true, trend: true, plain: true }
    }
}

impl FibStyle {
    /// Drawn ones stop at their own points unless extended.
    pub fn drawn() -> Self {
        FibStyle { extend_right: false, fill: true, plain: false, ..Default::default() }
    }

    pub fn label(&self, ratio: f64, price: &str) -> String {
        match (self.ratio, self.value) {
            (true, true) => format!("{ratio}({price})"),
            (true, false) => ratio.to_string(),
            (false, true) => price.to_string(),
            (false, false) => String::new(),
        }
    }
}

/// The levels switched on for one kind, smallest first.
pub fn shown(levels: &Levels, extension: bool) -> Vec<Level> {
    let mut v: Vec<Level> = levels.iter().copied().filter(|l| if extension { l.ext } else { l.on }).collect();
    v.sort_by(|a, b| a.ratio.total_cmp(&b.ratio));
    v
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Smc {
    /// The symbol and timeframe, faded, behind the chart; `label` adds where the prices are from.
    pub watermark: Item,
    #[serde(deserialize_with = "saved_levels")]
    pub fib_levels: Levels,
    pub fib_drawn: FibStyle,
    #[serde(flatten, skip_serializing)]
    pub old: Old,
}

impl Default for Smc {
    fn default() -> Self {
        Smc { watermark: Item::default(), fib_levels: LEVELS, fib_drawn: FibStyle::drawn(), old: Old::default() }
    }
}

/// What older versions kept here for the whole chart. Read once and moved into the
/// indicators' own settings (`upgrade`); never written again.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Old {
    pub bos: Option<Item>,
    pub choch: Option<Item>,
    pub order_blocks: Option<Item>,
    pub fvg: Option<Item>,
    pub swings: Option<Item>,
    pub premium: Option<Item>,
    pub equilibrium: Option<Item>,
    pub discount: Option<Item>,
    pub extremes: Option<Item>,
    pub fib: Option<Item>,
    pub fib_ext: Option<Item>,
    pub resistance: Option<Item>,
    pub pivot: Option<Item>,
    pub support: Option<Item>,
    pub ob_show: Option<usize>,
    pub swing_structure_len: Option<usize>,
    pub fib_deviation: Option<f64>,
    pub fib_depth: Option<usize>,
    pub fib_style: Option<FibStyle>,
    pub fib_ext_style: Option<FibStyle>,
    pub fib_labels_moved: Option<bool>,
}

impl Smc {
    pub fn sanitize(&mut self) {
        if self.fib_levels.iter().any(|l| !l.ratio.is_finite()) {
            self.fib_levels = LEVELS;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_before_the_3618_level_still_load() {
        let mut old = serde_json::to_value(Smc::default()).unwrap();
        // An older file: 11 levels, the 0.5 one recoloured, no 3.618.
        let mut levels: Vec<serde_json::Value> = old["fib_levels"].as_array().unwrap().iter().filter(|l| l["ratio"] != 3.618).cloned().collect();
        levels[3]["color"] = serde_json::json!([1, 2, 3]);
        old["fib_levels"] = serde_json::Value::Array(levels);
        let smc: Smc = serde_json::from_value(old).unwrap();
        assert_eq!(smc.fib_levels[3].color, [1, 2, 3]);
        assert!(smc.fib_levels.iter().any(|l| l.ratio == 3.618 && l.on));
    }
}
