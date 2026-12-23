//! Settings for the structure and zone drawings. Every item can be switched,
//! recoloured and unlabelled on its own.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub on: bool,
    pub label: bool,
    pub color: [u8; 3],
}

pub const FIB_COLORS: [[u8; 3]; 8] = [[120, 123, 134], [242, 54, 69], [255, 152, 0], [76, 175, 80], [8, 153, 129], [100, 181, 246], [149, 117, 205], [41, 98, 255]];
pub const RETRACEMENT: [f64; 8] = [0.0, 0.236, 0.382, 0.5, 0.618, 0.786, 1.0, 1.618];
pub const EXTENSION: [f64; 8] = [0.0, 0.382, 0.618, 1.0, 1.272, 1.618, 2.0, 2.618];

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
            /// One colour per Fibonacci level, smallest level first.
            pub fib_colors: [[u8; 3]; 8],
        }

        impl Default for Smc {
            fn default() -> Self {
                Smc {
                    $($field: Item { on: false, label: true, color: $color },)*
                    bos_len: 5, ob_len: 5, ob_show: 4, fvg_show: 5, swing_len: 5, range_len: 50, fib_deviation: 3.0, fib_depth: 10, fib_colors: FIB_COLORS,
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
    fib [100, 181, 246], "Auto Fib retracement", "Levels that split the last big price swing. Traders watch them for pullbacks.";
    fib_ext [41, 98, 255], "Auto Fib extension", "Targets measured from the last three swing points: how far the next move may reach.";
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
        for v in [&mut self.bos_len, &mut self.ob_len, &mut self.swing_len, &mut self.range_len, &mut self.fib_depth] {
            *v = (*v).clamp(2, 500);
        }
        self.ob_show = self.ob_show.clamp(1, 50);
        self.fvg_show = self.fvg_show.clamp(1, 50);
        if !(0.1..=50.0).contains(&self.fib_deviation) {
            self.fib_deviation = 3.0;
        }
    }
}
