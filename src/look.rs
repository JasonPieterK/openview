//! Personal colours. A look only holds what differs from the theme.

use std::collections::BTreeMap;

/// Slot id and its name in the app.
pub const SLOTS: [(&str, &str); 18] = [
    ("up_body", "Rising candle body"),
    ("up_wick", "Rising candle wick"),
    ("up_border", "Rising candle border"),
    ("down_body", "Falling candle body"),
    ("down_wick", "Falling candle wick"),
    ("down_border", "Falling candle border"),
    ("background", "Chart background"),
    ("grid", "Grid lines"),
    ("text", "Text"),
    ("accent", "Buttons and highlights"),
    ("ma_fast", "Fast moving average"),
    ("ma_slow", "Slow moving average"),
    ("line1", "Indicator line 1"),
    ("line2", "Indicator line 2"),
    ("line3", "Indicator line 3"),
    ("line4", "Indicator line 4"),
    ("line5", "Indicator line 5"),
    ("line6", "Indicator line 6"),
];

pub type Look = BTreeMap<String, [u8; 3]>;

/// Ready-made looks.
pub fn builtin() -> Vec<(&'static str, Look)> {
    let look = |pairs: &[(&str, [u8; 3])]| pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect::<Look>();
    let candles = |up: [u8; 3], down: [u8; 3]| {
        look(&[("up_body", up), ("up_wick", up), ("up_border", up), ("down_body", down), ("down_wick", down), ("down_border", down)])
    };
    vec![
        ("Default", Look::new()),
        ("TradingView", candles([8, 153, 129], [242, 54, 69])),
        ("Blue and red", candles([41, 98, 255], [229, 57, 53])),
        ("Black and white", {
            let mut l = candles([20, 20, 20], [20, 20, 20]);
            l.insert("up_body".into(), [255, 255, 255]);
            l.insert("background".into(), [255, 255, 255]);
            l
        }),
    ]
}
