// This source code is subject to the terms of the Mozilla Public License 2.0 at
// https://mozilla.org/MPL/2.0/
// © EmreKb

//! "Market Structure Break & Order Block" ("MSB-OB") by EmreKb on TradingView, in Rust, with
//! the script's settings and defaults. This file stays under the Mozilla Public License 2.0.
//!
//! - A zigzag of `len` bars: the trend turns down when a low is the lowest of the last
//!   `len` lows, and up when a high is the highest of the last `len` highs. Each turn stores
//!   the leg's extreme: the lowest low (or highest high) since the bar after the last such
//!   extreme was touched, at the newest bar that made it.
//! - The market flips bearish when the newest low is below the one before by more than
//!   `fib` of the leg (newest high to the low before), and bullish the other way round. A
//!   flip is not taken again while the newest high and low are still those of the last flip.
//! - Each flip draws an MSB line at the broken level, an order block (the last candle against
//!   the move inside the leg) and a breaker or mitigation block, each reaching 10 bars past
//!   the newest bar. A close through a box of a kind removes the oldest box of that kind.

use super::inputs::{beside, points, rgb, spec, Kind, Reader, Spec, SIZES};
use super::{Art, Output, Rgba, Zone};
use crate::core::Bar;

const GREEN: f64 = rgb(76, 175, 80, 0);
const RED: f64 = rgb(255, 82, 82, 0);
const GREEN_FILL: f64 = rgb(76, 175, 80, 70);
const RED_FILL: f64 = rgb(255, 82, 82, 70);

pub const SETTINGS: &str = "Settings";
pub const BU_OB: &str = "Bu-OB Display Settings";
pub const BE_OB: &str = "Be-OB Display Settings";
pub const BU_BB: &str = "Bu-BB & Bu-MB Display Settings";
pub const BE_BB: &str = "Be-BB & Be-MB Display Settings";

/// The script's settings with its names, order and defaults.
pub const SPECS: [Spec; 17] = [
    spec(SETTINGS, "ZigZag Length", Kind::Whole(1.0, 500.0), 9.0),
    spec(SETTINGS, "Show Zigzag", Kind::Switch, 1.0),
    spec(SETTINGS, "Fib Factor for breakout confirmation", Kind::Number(0.0, 1.0, 0.01), 0.33),
    spec(SETTINGS, "Text Size", Kind::Pick(&SIZES), 0.0),
    spec(SETTINGS, "Delete Old/Broken Boxes", Kind::Switch, 1.0),
    spec(BU_OB, "Color", Kind::Colour, GREEN_FILL),
    beside(BU_OB, "Border Color", Kind::Colour, GREEN),
    beside(BU_OB, "Text Color", Kind::Colour, GREEN),
    spec(BE_OB, "Color", Kind::Colour, RED_FILL),
    beside(BE_OB, "Border Color", Kind::Colour, RED),
    beside(BE_OB, "Text Color", Kind::Colour, RED),
    spec(BU_BB, "Color", Kind::Colour, GREEN_FILL),
    beside(BU_BB, "Border Color", Kind::Colour, GREEN),
    beside(BU_BB, "Text Color", Kind::Colour, GREEN),
    spec(BE_BB, "Color", Kind::Colour, RED_FILL),
    beside(BE_BB, "Border Color", Kind::Colour, RED),
    beside(BE_BB, "Text Color", Kind::Colour, RED),
];

/// What the script draws, within its limits of 500 boxes, 500 lines and 50 labels.
pub fn output(b: &[Bar], values: &[f64]) -> Output {
    let n = b.len();
    if n == 0 {
        return Output::default();
    }
    let mut r = Reader::new(values);
    let (len, zigzag, fib, size, delete) = (r.at(), r.on(), r.num(), points(r.at()), r.on());
    // Fill, border and text of bullish and bearish order blocks, then of breakers.
    let looks: [[Rgba; 3]; 4] = std::array::from_fn(|_| std::array::from_fn(|_| r.colour()));
    let m = run_with(b, len, fib, delete);
    let skip = m.boxes.len().saturating_sub(500);
    let mut out = Output::default();
    for x in &m.boxes[skip..] {
        let [fill, border, ink] = looks[usize::from(!x.bullish) + if x.kind.ends_with("OB") { 0 } else { 2 }];
        out.art.push(Art::Box { a: (x.left as f64, x.top), b: (x.right as f64, x.bottom), fill: Some(fill), border: Some(border).filter(|c| c[3] > 0), text: x.kind.into(), ink, halign: 1, size });
        out.marks.push(Zone { start: x.left, end: x.right.min(n - 1), top: x.top, bottom: x.bottom, bullish: x.bullish, label: x.kind, minor: false, color: None, level: false, fill: false });
    }
    let (up, down, blue) = ([76, 175, 80, 255], [255, 82, 82, 255], [41, 98, 255, 255]);
    // Lines in the order they were drawn: zigzag legs and breaks, newest 500.
    let line = |a: (usize, f64), b: (usize, f64), color: Rgba, width: f32| Art::Line { a: (a.0 as f64, a.1), b: (b.0 as f64, b.1), color, width, left: false, right: false, dash: 0 };
    let mut lines: Vec<(usize, Art)> = m.legs.iter().filter(|_| zigzag).map(|&(a, z)| (a.0.max(z.0), line(a, z, blue, 1.0))).collect();
    lines.extend(m.breaks.iter().map(|x| (x.to, line((x.from, x.level), (x.to, x.level), if x.bullish { up } else { down }, 2.0))));
    lines.sort_by_key(|l| l.0);
    let skip = lines.len().saturating_sub(500);
    out.art.extend(lines.into_iter().skip(skip).map(|l| l.1));
    let skip = m.breaks.len().saturating_sub(50);
    for x in &m.breaks[skip..] {
        let (ink, side) = if x.bullish { (up, 1) } else { (down, -1) };
        out.art.push(Art::Text { at: (x.label_at as f64, x.level), text: "MSB".into(), ink, back: None, side, size: points(1) });
        out.marks.push(Zone { start: x.from.min(x.to), end: x.to.max(x.from), top: x.level, bottom: x.level, bullish: x.bullish, label: "MSB", minor: false, color: None, level: false, fill: false });
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct MsbBox {
    pub kind: &'static str,
    /// The bar it was drawn on.
    pub made: usize,
    pub left: usize,
    pub top: f64,
    pub bottom: f64,
    /// Bar index the right edge reaches (may lie past the newest bar).
    pub right: usize,
    pub bullish: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Break {
    pub bullish: bool,
    pub from: usize,
    pub to: usize,
    pub level: f64,
    /// Where the "MSB" label sits.
    pub label_at: usize,
}

#[derive(Debug, Default, Clone)]
pub struct Msb {
    /// Boxes still drawn, oldest first.
    pub boxes: Vec<MsbBox>,
    pub breaks: Vec<Break>,
    /// Zigzag lines: (bar, price) to (bar, price).
    pub legs: Vec<((usize, f64), (usize, f64))>,
}

const NA: f64 = f64::NAN;

fn lt(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite() && a < b
}
fn gt(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite() && a > b
}

/// The newest bar in `from..=to` (either way round) whose candle is red (`red`) or green.
fn last_candle(b: &[Bar], now: usize, from: Option<isize>, to: Option<isize>, red: bool, keep: usize) -> usize {
    let (Some(from), Some(to)) = (from, to) else { return keep };
    let mut pick = keep;
    let mut visit = |k: isize| {
        // Bars before the first one or after this one are not there to look at.
        let Ok(k) = usize::try_from(k) else { return };
        if k <= now && if red { b[k].o > b[k].c } else { b[k].o < b[k].c } {
            pick = k;
        }
    };
    if from <= to {
        (from..=to).for_each(&mut visit);
    } else {
        (to..=from).rev().for_each(&mut visit);
    }
    pick
}

pub fn run(b: &[Bar], len: usize, fib: f64) -> Msb {
    run_with(b, len, fib, true)
}

/// `delete`: the script's "Delete Old/Broken Boxes"; off keeps a box that price closed through.
pub fn run_with(b: &[Bar], len: usize, fib: f64, delete: bool) -> Msb {
    let n = b.len();
    let len = len.max(1);
    let mut out = Msb::default();
    // Leg extremes: (price, bar), newest last, five empty ones to start.
    let mut highs: Vec<(f64, Option<usize>)> = vec![(NA, None); 5];
    let mut lows: Vec<(f64, Option<usize>)> = vec![(NA, None); 5];
    let (mut trend, mut market) = (1i8, 1i8);
    let (mut up_seen, mut down_seen) = (None::<usize>, None::<usize>);
    let (mut low_hit, mut high_hit) = (None::<usize>, None::<usize>);
    let mut newest_low_bar: Vec<Option<usize>> = Vec::with_capacity(n);
    let mut newest_high_bar: Vec<Option<usize>> = Vec::with_capacity(n);
    // The market as it stood before each bar's update; a change there is seen one bar late.
    let mut before: Vec<i8> = Vec::with_capacity(n);
    let (mut flip_low, mut flip_high) = (NA, NA);
    let (mut bu_ob, mut be_ob, mut bu_bb, mut be_bb) = (0usize, 0usize, 0usize, 0usize);
    // Box lists by kind: bullish block, bearish block, bearish breaker, bullish breaker.
    let mut lists: [Vec<Option<MsbBox>>; 4] = [vec![None; 5], vec![None; 5], vec![None; 5], vec![None; 5]];
    for i in 0..n {
        let x = &b[i];
        let full = i + 1 >= len;
        let to_up = full && b[i + 1 - len..=i].iter().all(|y| y.h <= x.h);
        let to_down = full && b[i + 1 - len..=i].iter().all(|y| y.l >= x.l);
        let was = trend;
        trend = if trend == 1 && to_down { -1 } else if trend == -1 && to_up { 1 } else { trend };

        let lowest = |span: usize| (i + 1 >= span).then(|| b[i + 1 - span..=i].iter().map(|y| y.l).fold(f64::INFINITY, f64::min));
        let highest = |span: usize| (i + 1 >= span).then(|| b[i + 1 - span..=i].iter().map(|y| y.h).fold(f64::NEG_INFINITY, f64::max));
        let since_up = up_seen.map(|k| i - k).filter(|&s| s > 0).unwrap_or(1);
        let low_val = lowest(since_up);
        if low_val == Some(x.l) {
            low_hit = Some(i);
        }
        let since_down = down_seen.map(|k| i - k).filter(|&s| s > 0).unwrap_or(1);
        let high_val = highest(since_down);
        if high_val == Some(x.h) {
            high_hit = Some(i);
        }
        if to_up {
            up_seen = Some(i + 1);
        }
        if to_down {
            down_seen = Some(i + 1);
        }
        let turned = i > 0 && trend != was;
        if turned {
            if trend == 1 {
                lows.push((low_val.unwrap_or(NA), low_hit));
            } else {
                highs.push((high_val.unwrap_or(NA), high_hit));
            }
        }
        let (h0, h0i) = highs[highs.len() - 1];
        let (h1, h1i) = highs[highs.len() - 2];
        let (l0, l0i) = lows[lows.len() - 1];
        let (l1, l1i) = lows[lows.len() - 2];
        newest_low_bar.push(l0i);
        newest_high_bar.push(h0i);
        if turned {
            let (a, z) = if trend == 1 { ((h0i, h0), (l0i, l0)) } else { ((l0i, l0), (h0i, h0)) };
            if let (Some(a0), Some(z0)) = (a.0, z.0) {
                out.legs.push(((a0, a.1), (z0, z.1)));
            }
        }

        let prev = market;
        before.push(prev);
        if i >= 1 && before[i] != before[i - 1] {
            (flip_low, flip_high) = (l0, h0);
        }
        let held = (flip_low.is_finite() && flip_low == l0) || (flip_high.is_finite() && flip_high == h0);
        market = if held {
            prev
        } else if prev == 1 && lt(l0, l1) && h0.is_finite() && lt(l0, l1 - (h0 - l1).abs() * fib) {
            -1
        } else if prev == -1 && gt(h0, h1) && l0.is_finite() && gt(h0, h1 + (h1 - l0).abs() * fib) {
            1
        } else {
            prev
        };

        let back = |v: &Vec<Option<usize>>| if i >= len { v[i - len] } else { None };
        let at = |k: Option<usize>| k.map(|k| k as isize);
        let early = |k: Option<usize>| k.map(|k| k as isize - len as isize);
        bu_ob = last_candle(b, i, at(h1i), at(back(&newest_low_bar)), true, if i == 0 { 0 } else { bu_ob });
        be_ob = last_candle(b, i, at(l1i), at(back(&newest_high_bar)), false, if i == 0 { 0 } else { be_ob });
        be_bb = last_candle(b, i, early(h1i), at(l1i), true, if i == 0 { 0 } else { be_bb });
        bu_bb = last_candle(b, i, early(l1i), at(h1i), false, if i == 0 { 0 } else { bu_bb });

        if i > 0 && market != prev {
            let make = |kind: &'static str, k: usize, bullish: bool| MsbBox { kind, made: i, left: k, top: b[k].h, bottom: b[k].l, right: i + 10, bullish };
            if market == 1 {
                if let (Some(a), Some(z), Some(l)) = (h1i, h0i, l0i) {
                    out.breaks.push(Break { bullish: true, from: a, to: z, level: h1, label_at: (a + l) / 2 });
                }
                lists[0].push(Some(make("Bu-OB", bu_ob, true)));
                lists[3].push(Some(make(if lt(l0, l1) { "Bu-BB" } else { "Bu-MB" }, bu_bb, true)));
            } else {
                if let (Some(a), Some(z), Some(h)) = (l1i, l0i, h0i) {
                    out.breaks.push(Break { bullish: false, from: a, to: z, level: l1, label_at: (a + h) / 2 });
                }
                lists[1].push(Some(make("Be-OB", be_ob, false)));
                lists[2].push(Some(make(if gt(h0, h1) { "Be-BB" } else { "Be-MB" }, be_bb, false)));
            }
        }

        for (k, list) in lists.iter_mut().enumerate() {
            let bullish = k == 0 || k == 3;
            let mut j = 0;
            while j < list.len() {
                let Some(bx) = list[j].clone() else {
                    j += 1;
                    continue;
                };
                // A close through a box removes the oldest box of the same kind.
                let through = if bullish { x.c < bx.bottom } else { x.c > bx.top };
                let removed = through && delete;
                if removed {
                    list.remove(0);
                }
                // The bearish order block keeps reaching out unless price is inside it,
                // checked even after a close through; the others only when not removed.
                let inside = if bullish { x.c < bx.top } else { x.c > bx.bottom };
                // After the oldest went, this box sits one place nearer the front.
                let now_at = if removed { j.checked_sub(1) } else { Some(j) };
                if (k == 1 || !through) && !inside {
                    if let Some(Some(live)) = now_at.and_then(|p| list.get_mut(p)) {
                        live.right = i + 10;
                    }
                }
                j += 1;
            }
        }
    }
    let mut boxes: Vec<MsbBox> = lists.into_iter().flatten().flatten().collect();
    boxes.sort_by_key(|x| x.made);
    out.boxes = boxes;
    out
}
