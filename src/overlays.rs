//! Chart extras that are not indicator series: swing zones, swing Fibonacci,
//! key levels, RSI divergence and crossover marks. Written from the textbook concepts.

use crate::core::Bar;
use crate::indicators::math::rma;

/// Bars that are the extreme of `k` neighbours on each side: (index, is high).
fn pivots(v_hi: &[f64], v_lo: &[f64], k: usize) -> Vec<(usize, bool)> {
    let mut out = Vec::new();
    for i in k..v_hi.len().saturating_sub(k) {
        let w = i - k..=i + k;
        if w.clone().all(|j| j == i || v_hi[j] < v_hi[i]) {
            out.push((i, true));
        }
        if w.clone().all(|j| j == i || v_lo[j] > v_lo[i]) {
            out.push((i, false));
        }
    }
    out
}

fn split(b: &[Bar]) -> (Vec<f64>, Vec<f64>) {
    (b.iter().map(|x| x.h).collect(), b.iter().map(|x| x.l).collect())
}

/// Bars where `a` crosses `b`: (index, crossed upwards).
pub fn crosses(a: &[f64], b: &[f64]) -> Vec<(usize, bool)> {
    (1..a.len().min(b.len()))
        .filter_map(|i| {
            let (p, c) = (a[i - 1] - b[i - 1], a[i] - b[i]);
            if p <= 0.0 && c > 0.0 {
                Some((i, true))
            } else if p >= 0.0 && c < 0.0 {
                Some((i, false))
            } else {
                None
            }
        })
        .collect()
}

/// Regular divergence between price and an oscillator: (first pivot, second pivot, bullish).
/// Pivots need 5 bars each side and lie 5 to 60 bars apart.
pub fn divergences(b: &[Bar], osc: &[f64]) -> Vec<(usize, usize, bool)> {
    let found = pivots(osc, osc, 5);
    let mut out = Vec::new();
    for high in [false, true] {
        let at: Vec<usize> = found.iter().filter(|p| p.1 == high).map(|p| p.0).collect();
        for w in at.windows(2) {
            let (a, z) = (w[0], w[1]);
            if !(5..=60).contains(&(z - a)) || z >= b.len() {
                continue;
            }
            let hit = if high { b[z].h > b[a].h && osc[z] < osc[a] } else { b[z].l < b[a].l && osc[z] > osc[a] };
            if hit {
                out.push((a, z, !high));
            }
        }
    }
    out
}

/// Every swing point named against the one before: HH, LH, HL or LL.
pub fn swing_labels(b: &[Bar], k: usize) -> Vec<(usize, f64, bool, &'static str)> {
    let (h, l) = split(b);
    let (mut last_h, mut last_l) = (None::<f64>, None::<f64>);
    pivots(&h, &l, k)
        .into_iter()
        .filter_map(|(i, high)| {
            let price = if high { h[i] } else { l[i] };
            let before = if high { last_h.replace(price) } else { last_l.replace(price) }?;
            let name = match (high, price > before) {
                (true, true) => "HH",
                (true, false) => "LH",
                (false, true) => "HL",
                (false, false) => "LL",
            };
            Some((i, price, high, name))
        })
        .collect()
}

/// The current dealing range, for premium, equilibrium and discount zones.
#[derive(Debug, Clone, Copy)]
pub struct Range {
    pub start: usize,
    pub top: f64,
    pub bottom: f64,
    /// The low was made after the high.
    pub bearish: bool,
}

/// From the last swing high and low (`len` bars each side), stretched by newer extremes.
pub fn swing_range(b: &[Bar], len: usize) -> Option<Range> {
    let (h, l) = split(b);
    let len = len.min(b.len().saturating_sub(1) / 4).max(2);
    let found = pivots(&h, &l, len);
    let hi = found.iter().rev().find(|p| p.1)?.0;
    let lo = found.iter().rev().find(|p| !p.1)?.0;
    let top = (hi..b.len()).max_by(|&a, &c| h[a].total_cmp(&h[c]))?;
    let bottom = (lo..b.len()).min_by(|&a, &c| l[a].total_cmp(&l[c]))?;
    Some(Range { start: hi.min(lo), top: h[top], bottom: l[bottom], bearish: bottom > top })
}

/// Swing points of TradingView's ZigZag library (v7), as its Auto Fib Retracement uses it:
/// (bar, price, is high).
///
/// A pivot needs `depth / 2` bars (at least 2) on each side: the older ones strictly
/// beyond it, the newer ones beyond or level. It is judged on the bar that confirms it,
/// `depth / 2` bars later. A pivot the other way counts when it lies at least
/// ATR(10) / close × `deviation` percent from the last point, both read on that bar; a
/// pivot the same way that goes further moves the last point. Pivot highs are checked
/// before pivot lows on the same bar.
fn zigzag(b: &[Bar], deviation: f64, depth: usize) -> Vec<(usize, f64, bool)> {
    let k = (depth / 2).max(2);
    let n = b.len();
    if n < 2 * k + 1 {
        return Vec::new();
    }
    // TradingView's ATR: Wilder's average of the true range, the first bar's being high - low.
    let tr: Vec<f64> = (0..n)
        .map(|i| if i == 0 { b[0].h - b[0].l } else { (b[i].h - b[i].l).max((b[i].h - b[i - 1].c).abs()).max((b[i].l - b[i - 1].c).abs()) })
        .collect();
    let atr = rma(&tr, 10);
    let (h, l) = split(b);
    let mut points: Vec<(usize, f64, bool)> = Vec::new();
    for at in 2 * k..n {
        let p = at - k;
        let threshold = atr[at] / b[at].c * 100.0 * deviation;
        for high in [true, false] {
            let v = if high { &h } else { &l };
            let price = v[p];
            let beyond = |x: f64, level: bool| if high { if level { x >= price } else { x > price } } else if level { x <= price } else { x < price };
            // Newer bars may be level with the pivot; older bars may not.
            if (p + 1..=at).any(|j| beyond(v[j], false)) || (p - k..p).any(|j| beyond(v[j], true)) {
                continue;
            }
            match points.last().copied() {
                Some((_, last, was)) if was == high => {
                    if (high && price > last) || (!high && price < last) {
                        *points.last_mut().expect("checked") = (p, price, high);
                    }
                }
                Some((_, last, _)) => {
                    let moved = 100.0 * (price - last) / last.abs();
                    if threshold.is_finite() && ((high && moved >= threshold) || (!high && moved <= -threshold)) {
                        points.push((p, price, high));
                    }
                }
                None => points.push((p, price, high)),
            }
        }
    }
    points
}

/// The last swing leg: (start bar, start price, end price).
pub fn swing_fib(b: &[Bar], deviation: f64, depth: usize) -> Option<(usize, usize, f64, f64)> {
    let legs = zigzag(b, deviation, depth);
    let n = legs.len();
    (n >= 2).then(|| (legs[n - 2].0, legs[n - 1].0, legs[n - 2].1, legs[n - 1].1))
}

/// The last three swing points for an extension: their bars, then A, B, C.
pub fn swing_ext(b: &[Bar], deviation: f64, depth: usize) -> Option<([usize; 3], f64, f64, f64)> {
    let legs = zigzag(b, deviation, depth);
    let n = legs.len();
    (n >= 3).then(|| ([legs[n - 3].0, legs[n - 2].0, legs[n - 1].0], legs[n - 3].1, legs[n - 2].1, legs[n - 1].1))
}

pub const LEVEL_NAMES: [&str; 7] = ["Resistance #3", "Resistance #2", "Resistance #1", "Pivot point", "Support #1", "Support #2", "Support #3"];

/// The finished day before the newest bar's day (the week, for daily bars and above).
/// `ahead` is how many seconds the day's clock runs ahead of the bars' times.
pub fn yesterday(b: &[Bar], ahead: i64) -> Option<Bar> {
    let weekly = b.len() > 1 && b[b.len() - 1].t - b[b.len() - 2].t >= 86400;
    // 3 days shifts the week to start on Monday.
    let key = |t: i64| if weekly { (t + 3 * 86400).div_euclid(604800) } else { (t + ahead).div_euclid(86400) };
    let now = key(b.last()?.t);
    let end = b.iter().rposition(|x| key(x.t) != now)?;
    let day = key(b[end].t);
    let start = b[..=end].iter().rposition(|x| key(x.t) != day).map(|i| i + 1);
    // Without an older bar the day may be cut short.
    let part = &b[start?..=end];
    let mut d = part[0];
    for x in &part[1..] {
        (d.h, d.l, d.c) = (d.h.max(x.h), d.l.min(x.l), x.c);
    }
    Some(d)
}

/// Floor pivots in `LEVEL_NAMES` order, rounded the way a hand-kept sheet does it:
/// the pivot to 2 decimals first, then every level from that.
pub fn floor_levels(d: Bar) -> [f64; 7] {
    let round = |v: f64| if d.c.abs() >= 100.0 { (v * 100.0).round() / 100.0 } else { v };
    let (h, l, p) = (d.h, d.l, round((d.h + d.l + d.c) / 3.0));
    [h + 2.0 * (p - l), p + (h - l), 2.0 * p - l, p, 2.0 * p - h, p - (h - l), l - 2.0 * (h - p)].map(round)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(prices: &[f64]) -> Vec<Bar> {
        prices.iter().enumerate().map(|(i, &c)| Bar { t: i as i64 * 3600, o: c, h: c + 0.5, l: c - 0.5, c, v: 1.0 }).collect()
    }
    /// Straight legs between turning points, `step` bars each.
    fn legs(turns: &[f64], step: usize) -> Vec<f64> {
        let mut v = vec![turns[0]];
        for w in turns.windows(2) {
            v.extend((1..=step).map(|k| w[0] + (w[1] - w[0]) * k as f64 / step as f64));
        }
        v
    }

    #[test]
    fn crossing_and_divergence() {
        assert_eq!(crosses(&[1.0, 3.0, 1.0], &[2.0, 2.0, 2.0]), [(1, true), (2, false)]);
        // Price makes a lower low while the oscillator makes a higher one.
        let price = path(&legs(&[100.0, 90.0, 96.0, 85.0, 95.0], 10));
        let osc = legs(&[50.0, 20.0, 60.0, 35.0, 55.0], 10);
        assert_eq!(divergences(&price, &osc), [(10, 30, true)]);
    }

    #[test]
    fn swing_leg_and_range() {
        let b = path(&legs(&[100.0, 130.0, 80.0, 120.0, 95.0, 110.0], 20));
        let (_, _, from, to) = swing_fib(&b, 3.0, 10).unwrap();
        assert_eq!((from, to), (120.5, 94.5));
        let r = swing_range(&b, 10).unwrap();
        assert!((r.top, r.bottom, r.bearish) == (120.5, 94.5, true));
        assert!(swing_range(&b[..3], 10).is_none());
    }

    #[test]
    fn swings_are_named_against_the_previous_one() {
        let b = path(&legs(&[100.0, 120.0, 90.0, 130.0, 80.0, 110.0, 95.0], 10));
        let names: Vec<&str> = swing_labels(&b, 5).into_iter().map(|s| s.3).collect();
        assert_eq!(names, ["HH", "LL", "LH"]);
    }

    #[test]
    fn yesterday_and_its_levels() {
        // Hourly bars over three days; the day is counted 2 hours ahead of the bars.
        let b: Vec<Bar> = (0..72).map(|i| { let c = 100.0 + i as f64; Bar { t: i * 3600, o: c, h: c + 1.0, l: c - 1.0, c, v: 1.0 } }).collect();
        // Newest bar 71h is day 3 (73h); yesterday runs from hour 46 to hour 69.
        let d = yesterday(&b, 7200).unwrap();
        assert_eq!((d.o, d.h, d.l, d.c), (146.0, 170.0, 145.0, 169.0));
        // A day with nothing older in hand may be cut short, so it is not used.
        assert_eq!(yesterday(&b[50..], 7200), None);
        let made_up = Bar { t: 0, o: 0.0, h: 2100.0, l: 2000.0, c: 2050.55, v: 0.0 };
        assert_eq!(floor_levels(made_up), [2200.36, 2150.18, 2100.36, 2050.18, 2000.36, 1950.18, 1900.36]);
    }
}
