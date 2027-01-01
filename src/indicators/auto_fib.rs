//! TradingView's "Auto fib retracement" and "Auto fib extension": the levels over the newest
//! zigzag swings (`overlays::swing_fib`), with those scripts' settings and defaults.

use super::inputs::{beside, points, rgb, spec, Kind, Reader, Spec};
use super::{Art, Output, Zone, INK};
use crate::core::Bar;
use crate::overlays;

pub const SETTINGS: &str = "Settings";
pub const LEVELS: &str = "Levels";
pub const MORE: &str = "OpenView";

const RATIOS: usize = 22;
/// Settings before the levels.
const HEAD: usize = 13;

const GRAY: f64 = rgb(120, 123, 134, 0);
const RED: f64 = rgb(244, 67, 54, 0);
const LIGHT: f64 = rgb(129, 199, 132, 0);
const GREEN: f64 = rgb(76, 175, 80, 0);
const TEAL: f64 = rgb(0, 150, 136, 0);
const SKY: f64 = rgb(100, 181, 246, 0);
const BLUE: f64 = rgb(41, 98, 255, 0);
const PURPLE: f64 = rgb(156, 39, 176, 0);
const PINK: f64 = rgb(233, 30, 99, 0);

/// On at first, ratio, colour, and the ratio in words for readers.
const TABLE: [(f64, f64, f64, &str); RATIOS] = [
    (1.0, 0.0, GRAY, "0"),
    (1.0, 0.236, RED, "0.236"),
    (1.0, 0.382, LIGHT, "0.382"),
    (1.0, 0.5, GREEN, "0.5"),
    (1.0, 0.618, TEAL, "0.618"),
    (0.0, 0.65, TEAL, "0.65"),
    (1.0, 0.786, SKY, "0.786"),
    (1.0, 1.0, GRAY, "1"),
    (0.0, 1.272, LIGHT, "1.272"),
    (0.0, 1.414, RED, "1.414"),
    (1.0, 1.618, BLUE, "1.618"),
    (0.0, 1.65, BLUE, "1.65"),
    (1.0, 2.618, RED, "2.618"),
    (0.0, 2.65, RED, "2.65"),
    (1.0, 3.618, PURPLE, "3.618"),
    (0.0, 3.65, PURPLE, "3.65"),
    (1.0, 4.236, PINK, "4.236"),
    (0.0, 4.618, LIGHT, "4.618"),
    (0.0, -0.236, RED, "-0.236"),
    (0.0, -0.382, LIGHT, "-0.382"),
    (0.0, -0.618, TEAL, "-0.618"),
    (0.0, -0.65, TEAL, "-0.65"),
];

pub const SPECS: [Spec; HEAD + 3 * RATIOS] = specs();

const fn specs() -> [Spec; HEAD + 3 * RATIOS] {
    let mut out = [spec(LEVELS, "Level", Kind::Switch, 0.0); HEAD + 3 * RATIOS];
    out[0] = spec(SETTINGS, "Deviation", Kind::Number(0.1, 50.0, 0.1), 3.0);
    out[1] = spec(SETTINGS, "Depth", Kind::Whole(2.0, 500.0), 10.0);
    out[2] = spec(SETTINGS, "Reverse", Kind::Switch, 0.0);
    out[3] = spec(SETTINGS, "Extend", Kind::Pick(&EXTEND), 2.0);
    out[4] = spec(SETTINGS, "Show Prices", Kind::Switch, 1.0);
    out[5] = spec(SETTINGS, "Show Levels", Kind::Switch, 1.0);
    out[6] = beside(SETTINGS, "Format", Kind::Pick(&["Values", "Percent"]), 0.0);
    out[7] = spec(SETTINGS, "Labels Position", Kind::Pick(&["Left", "Right"]), 0.0);
    out[8] = spec(SETTINGS, "Background Transparency", Kind::Whole(0.0, 100.0), 85.0);
    // Beside the script's own: what the chart's Lines button and the old settings did.
    out[9] = spec(MORE, "Fill between the lines", Kind::Switch, 1.0);
    out[10] = spec(MORE, "One line colour", Kind::Switch, 0.0);
    out[11] = spec(MORE, "Swing line", Kind::Switch, 1.0);
    out[12] = spec(MORE, "Text size", Kind::Pick(&super::inputs::SIZES), 1.0);
    let mut i = 0;
    while i < RATIOS {
        out[HEAD + 3 * i] = spec(LEVELS, "Level", Kind::Switch, TABLE[i].0);
        out[HEAD + 3 * i + 1] = beside(LEVELS, "Value", Kind::Number(-20.0, 20.0, 0.001), TABLE[i].1);
        out[HEAD + 3 * i + 2] = beside(LEVELS, "Colour", Kind::Colour, TABLE[i].2);
        i += 1;
    }
    out
}

pub const EXTEND: [&str; 4] = ["None", "Left", "Right", "Both"];

/// Set the level that starts at `ratio`: whether it shows, and its colour.
pub fn set_level(values: &mut [f64], ratio: f64, on: bool, colour: [u8; 3]) {
    if let Some(i) = TABLE.iter().position(|t| (t.1 - ratio).abs() < 1e-9) {
        values[HEAD + 3 * i] = f64::from(u8::from(on));
        values[HEAD + 3 * i + 2] = rgb(colour[0], colour[1], colour[2], 0);
    }
}

pub fn output(b: &[Bar], values: &[f64], extension: bool) -> Output {
    let mut out = Output::default();
    let Some(last) = b.len().checked_sub(1) else { return out };
    let mut r = Reader::new(values);
    let (deviation, depth, reverse, extend) = (r.num(), r.at(), r.on(), r.at());
    let (prices, names, percent, left, clear) = (r.on(), r.on(), r.at() == 1, r.at() == 0, r.num());
    let (fill, plain, swing_line, size) = (r.on(), r.on(), r.on(), points(r.at()));
    // The swing points, the bars the lines run between, and the prices of levels 0 and 1.
    let (points, from, to, zero, one) = if extension {
        let Some((at, a, z, c)) = overlays::swing_ext(b, deviation, depth) else { return out };
        let leg = if reverse { a - z } else { z - a };
        (vec![(at[0], a), (at[1], z), (at[2], c)], at[2], at[2] + (at[1] - at[0]), c, c + leg)
    } else {
        let Some((i, j, a, z)) = overlays::swing_fib(b, deviation, depth) else { return out };
        let (zero, one) = if reverse { (a, z) } else { (z, a) };
        (vec![(i, a), (j, z)], i, j, zero, one)
    };
    let (go_left, go_right) = (extend == 1 || extend == 3, extend >= 2);
    let mut levels: Vec<(f64, [u8; 4])> = Vec::new();
    for _ in 0..RATIOS {
        let (on, ratio, colour) = (r.on(), r.num(), r.colour());
        if on {
            levels.push((ratio, colour));
        }
    }
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let digits = decimals(b[last].c);
    let (mut lines, mut labels, mut before) = (Vec::new(), Vec::new(), None);
    for (ratio, colour) in levels {
        let price = zero + (one - zero) * ratio;
        let ink = if plain { INK } else { colour };
        if let Some(other) = before.filter(|_| fill && clear < 100.0) {
            let alpha = (f64::from(colour[3]) * (1.0 - clear / 100.0)).round() as u8;
            let far = 5000.0;
            let a = if go_left { -far } else { from as f64 };
            let z = if go_right { last as f64 + far } else { to as f64 };
            out.art.push(Art::Box { a: (a, other), b: (z, price), fill: Some([colour[0], colour[1], colour[2], alpha]), border: None, text: String::new(), ink, halign: 0, size });
        }
        lines.push(Art::Line { a: (from as f64, price), b: (to as f64, price), color: ink, width: 1.0, left: go_left, right: go_right, dash: 0 });
        let mut text = match (names, percent) {
            (false, _) => String::new(),
            (true, false) => format!("{}", (ratio * 1000.0).round() / 1000.0),
            (true, true) => format!("{}%", (ratio * 100_000.0).round() / 1000.0),
        };
        if prices {
            text += &format!("({price:.digits$})");
        }
        if !text.is_empty() {
            // Left of the swing's start, or right of its end: of the newest candle when the
            // lines run on, with the room TradingView leaves there.
            let (at, side) = if left { (from as f64, -3) } else if go_right { (last as f64 + 13.0, 3) } else { (to as f64, 3) };
            labels.push(Art::Text { at: (at, price), text, ink, back: None, side, size });
        }
        let label = TABLE.iter().find(|t| (t.1 - ratio).abs() < 1e-9).map_or("Fib", |t| t.3);
        out.marks.push(Zone { start: from.min(last), end: last, top: price, bottom: price, bullish: one < zero, label, minor: false, color: Some([colour[0], colour[1], colour[2]]), level: true, fill: false });
        before = Some(price);
    }
    out.art.extend(lines);
    if swing_line {
        out.art.extend(points.windows(2).map(|w| Art::Line { a: (w[0].0 as f64, w[0].1), b: (w[1].0 as f64, w[1].1), color: [120, 123, 134, 255], width: 1.0, left: false, right: false, dash: 1 }));
    }
    out.art.extend(labels);
    out
}

/// The decimals a price of this size is written with, as on the chart's axis.
fn decimals(p: f64) -> usize {
    match p.abs() {
        a if a >= 1000.0 => 2,
        a if a >= 10.0 => 3,
        a if a >= 0.1 => 5,
        _ => 8,
    }
}
