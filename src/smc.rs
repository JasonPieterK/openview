//! Settings for the structure and zone drawings. Every item can be switched,
//! recoloured and unlabelled on its own.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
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

/// One Fibonacci level: shared by the drawing tools and both automatic sets.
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

/// How Fibonacci levels are laid out: one for the automatic sets, one for drawn ones.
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
    /// TradingView's Auto fib extension: each level in its colour, shaded between levels.
    pub fn extension() -> Self {
        FibStyle { fill: true, plain: false, ..Default::default() }
    }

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

macro_rules! items {
    ($($field:ident $color:expr, $name:literal, $help:literal;)*) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct Smc {
            $(pub $field: Item,)*
            pub bos_len: usize,
            pub ob_len: usize,
            pub ob_show: usize,
            pub fvg_show: usize,
            pub swing_len: usize,
            pub range_len: usize,
            pub fib_deviation: f64,
            pub fib_depth: usize,
            #[serde(deserialize_with = "saved_levels")]
            pub fib_levels: Levels,
            /// Bars each side for swing structure (LuxAlgo's 50); `bos_len` is the internal one.
            pub swing_structure_len: usize,
            pub fib_style: FibStyle,
            /// Auto Fib Extension's own look: level colours with a fill, as on TradingView.
            #[serde(default = "FibStyle::extension")]
            pub fib_ext_style: FibStyle,
            /// Settings saved before labels defaulted to the right are moved there once.
            #[serde(default)]
            pub fib_labels_moved: bool,
            pub fib_drawn: FibStyle,
        }

        impl Default for Smc {
            fn default() -> Self {
                Smc {
                    $($field: Item { on: false, label: true, color: $color, width: 0.0, dash: 0 },)*
                    bos_len: 5, swing_structure_len: 50, ob_len: 5, ob_show: 5, fvg_show: 250, swing_len: 5, range_len: 50, fib_deviation: 3.0, fib_depth: 10, fib_levels: LEVELS, fib_style: FibStyle::default(), fib_ext_style: FibStyle::extension(), fib_labels_moved: true, fib_drawn: FibStyle::drawn(),
                }
            }
        }

        impl Smc {
            /// Name, plain explanation and the item itself, in the order shown.
            pub fn items(&mut self) -> Vec<(&'static str, &'static str, &mut Item)> {
                vec![$(($name, $help, &mut self.$field),)*]
            }
        }
    };
}

items! {
    bos [8, 153, 129], "BOS (break of structure)", "Price closed past the last swing point in the same direction as before: the trend carries on.";
    choch [242, 54, 69], "CHoCH (change of character)", "Price closed past a swing point against the trend: the first sign that it may turn.";
    order_blocks [41, 98, 255], "Order blocks", "The last candle before a strong move. Price often reacts when it comes back to this box.";
    fvg [255, 152, 0], "FVG (fair value gap)", "A gap left by a fast three-candle move. Price often returns to fill it.";
    swings [120, 123, 134], "HH, HL, LH, LL", "Each swing point compared with the one before: higher high, higher low, lower high, lower low.";
    premium [236, 64, 160], "Premium zone", "The top of the current range: price is expensive here.";
    equilibrium [134, 137, 147], "Equilibrium", "The middle of the current range.";
    discount [38, 198, 218], "Discount zone", "The bottom of the current range: price is cheap here.";
    extremes [149, 117, 205], "Strong and weak high/low", "A weak high or low is likely to be broken. A strong one is likely to hold.";
    fib [100, 181, 246], "Auto Fibonacci Retracement", "Levels that split the last big price swing. Traders watch them for pullbacks.";
    fib_ext [41, 98, 255], "Auto Fibonacci Extension", "Targets measured from the last three swing points: how far the next move may reach.";
    resistance [178, 40, 60], "Resistance", "Prices above, where rising price often stops.";
    pivot [240, 150, 20], "Pivot point", "The average of yesterday's high, low and close. Above it leans up, below it leans down.";
    support [20, 130, 170], "Support", "Prices below, where falling price often stops.";
    watermark [120, 123, 134], "Symbol watermark", "The symbol and timeframe, faded, behind the chart.";
}

impl Smc {
    /// Everything on, in the default colours: part of "My setup".
    pub fn switch_all_on(&mut self) {
        for (_, _, item) in self.items() {
            item.on = true;
        }
        self.swings.on = false;
        self.fvg.on = false;
        // Two sets of Fibonacci lines at once are hard to read.
        self.fib_ext.on = false;
    }
    pub fn sanitize(&mut self) {
        for v in [&mut self.bos_len, &mut self.swing_structure_len, &mut self.ob_len, &mut self.swing_len, &mut self.range_len, &mut self.fib_depth] {
            *v = (*v).clamp(2, 500);
        }
        self.ob_show = self.ob_show.clamp(1, 50);
        self.fvg_show = self.fvg_show.clamp(1, 250);
        if self.fib_levels.iter().any(|l| !l.ratio.is_finite()) {
            self.fib_levels = LEVELS;
        }
        if !(0.1..=50.0).contains(&self.fib_deviation) {
            self.fib_deviation = 3.0;
        }
        // The owner wants Fibonacci labels on the right unless set otherwise from now on.
        if !self.fib_labels_moved {
            self.fib_style.left = false;
            self.fib_ext_style.left = false;
            self.fib_labels_moved = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_before_the_3618_level_still_load() {
        let mut old = serde_json::to_value(Smc::default()).unwrap();
        // An older file: 11 levels, the 0.5 one recoloured, no 3.618, no swing length.
        let mut levels: Vec<serde_json::Value> = old["fib_levels"].as_array().unwrap().iter().filter(|l| l["ratio"] != 3.618).cloned().collect();
        levels[3]["color"] = serde_json::json!([1, 2, 3]);
        old["fib_levels"] = serde_json::Value::Array(levels);
        old.as_object_mut().unwrap().remove("swing_structure_len");
        let smc: Smc = serde_json::from_value(old).unwrap();
        assert_eq!(smc.fib_levels[3].color, [1, 2, 3]);
        assert!(smc.fib_levels.iter().any(|l| l.ratio == 3.618 && l.on));
        assert_eq!(smc.swing_structure_len, 50);
    }
}
