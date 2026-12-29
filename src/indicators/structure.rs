//! Price-structure studies: order blocks, gaps, swings, pivots.

use super::math::{nans, S};
use super::{smc_rules, Output, Plot, Style, Zone};
use crate::core::Bar;

/// Bars that are the strict extreme of `k` neighbours on each side.
fn pivot_points(b: &[Bar], k: usize) -> (Vec<usize>, Vec<usize>) {
    let (mut hi, mut lo) = (Vec::new(), Vec::new());
    if b.len() < 2 * k + 1 {
        return (hi, lo);
    }
    for i in k..b.len() - k {
        let around = (i - k..=i + k).filter(|&j| j != i);
        if around.clone().all(|j| b[j].h < b[i].h) {
            hi.push(i);
        }
        if around.clone().all(|j| b[j].l > b[i].l) {
            lo.push(i);
        }
    }
    (hi, lo)
}

/// Internal order blocks as LuxAlgo's Smart Money Concepts draws them (see `smc_rules`).
pub fn order_blocks(b: &[Bar], len: usize, show: usize) -> Output {
    let n = b.len();
    let zones = smc_rules::run(b, len, 50)
        .blocks
        .iter()
        .take(show)
        .rev()
        .map(|o| Zone { start: o.bar, end: n - 1, top: o.high.max(o.low), bottom: o.high.min(o.low), bullish: o.bullish, label: "OB", minor: false, color: Some(if o.bullish { [49, 121, 245] } else { [247, 124, 128] }), level: false, fill: false })
        .collect();
    Output { zones, ..Default::default() }
}

/// Fair value gaps as LuxAlgo's Smart Money Concepts draws them: each box runs from the
/// middle candle to one bar after the third, until price fills it.
pub fn fair_value_gaps(b: &[Bar], show: usize) -> Output {
    let n = b.len();
    let zones = smc_rules::run(b, 5, 50)
        .gaps
        .iter()
        .take(show)
        .rev()
        .map(|g| Zone { start: g.bar, end: (g.bar + 2).min(n - 1), top: g.near.max(g.far), bottom: g.near.min(g.far), bullish: g.bullish, label: "FVG", minor: false, color: Some(if g.bullish { [0, 255, 104] } else { [255, 0, 8] }), level: false, fill: false })
        .collect();
    Output { zones, ..Default::default() }
}

/// Breaks of structure and changes of character as LuxAlgo's Smart Money Concepts draws
/// them: internal ones (`minor`) and swing ones.
pub fn break_of_structure(b: &[Bar], internal: usize, swing: usize) -> Output {
    let s = smc_rules::run(b, internal, swing);
    let zone = |x: &smc_rules::Break, minor: bool| Zone {
        start: x.from,
        end: x.to,
        top: x.level,
        bottom: x.level,
        bullish: x.bullish,
        label: if x.choch { "CHoCH" } else { "BOS" },
        minor,
        color: None,
        level: false,
        fill: false,
    };
    let mut zones: Vec<Zone> = s.internal.iter().map(|x| zone(x, true)).chain(s.swing.iter().map(|x| zone(x, false))).collect();
    zones.sort_by_key(|z| (z.end, z.start));
    Output { zones, ..Default::default() }
}

/// TradingView's Pivot Points Standard, Traditional type: levels from the previous period's
/// high, low and close, drawn across each period for the last `back` periods. `every` is
/// 0 for TradingView's Auto (a day up to 15-minute charts, a week below a day, else a month),
/// 1 a day, 2 a week, 3 a month, 4 a year.
/// TradingView draws every pivot line in this orange (#FB8C00).
const PIVOT_ORANGE: [u8; 3] = [251, 140, 0];

pub fn pivots_standard(b: &[Bar], every: usize, back: usize) -> Output {
    let n = b.len();
    if n < 2 {
        return Output::default();
    }
    let step = b.windows(2).map(|w| w[1].t - w[0].t).filter(|d| *d > 0).min().unwrap_or(60);
    let every = match every {
        0 if step <= 900 => 1,
        0 if step < 86_400 => 2,
        // TradingView's Auto: monthly pivots on every chart of a day or more.
        0 => 3,
        k => k.min(4),
    };
    let period = |t: i64| -> i64 {
        match every {
            1 => t.div_euclid(86_400),
            // Weeks start on Monday.
            2 => (t + 3 * 86_400).div_euclid(604_800),
            _ => {
                let d = chrono::DateTime::from_timestamp(t, 0).map(|d| d.date_naive()).unwrap_or_default();
                use chrono::Datelike;
                if every == 3 { i64::from(d.year()) * 12 + i64::from(d.month0()) } else { i64::from(d.year()) }
            }
        }
    };
    // (first bar, last bar, high, low, close) of each period.
    let mut spans: Vec<(usize, usize, f64, f64, f64)> = Vec::new();
    let mut key = None;
    for (i, x) in b.iter().enumerate() {
        let k = period(x.t);
        if key != Some(k) {
            key = Some(k);
            spans.push((i, i, x.h, x.l, x.c));
        } else if let Some(s) = spans.last_mut() {
            (s.1, s.2, s.3, s.4) = (i, s.2.max(x.h), s.3.min(x.l), x.c);
        }
    }
    const NAMES: [&str; 11] = ["P", "R1", "S1", "R2", "S2", "R3", "S3", "R4", "S4", "R5", "S5"];
    let mut zones = Vec::new();
    // The first period may be cut short by the start of the data, so it only feeds the next.
    let first = spans.len().saturating_sub(back.max(1)).max(1);
    for w in first..spans.len() {
        let (h, l, c) = (spans[w - 1].2, spans[w - 1].3, spans[w - 1].4);
        let p = (h + l + c) / 3.0;
        let levels = [
            p,
            p * 2.0 - l,
            p * 2.0 - h,
            p + (h - l),
            p - (h - l),
            p * 2.0 + (h - 2.0 * l),
            p * 2.0 - (2.0 * h - l),
            p * 3.0 + (h - 3.0 * l),
            p * 3.0 - (3.0 * h - l),
            p * 4.0 + (h - 4.0 * l),
            p * 4.0 - (4.0 * h - l),
        ];
        for (k, (&v, &name)) in levels.iter().zip(&NAMES).enumerate() {
            zones.push(Zone { start: spans[w].0, end: spans[w].1, top: v, bottom: v, bullish: k == 0 || name.starts_with('S'), label: name, minor: false, color: Some(PIVOT_ORANGE), level: true, fill: false });
        }
    }
    Output { zones, ..Default::default() }
}

pub fn swings(b: &[Bar], k: usize) -> Output {
    let (hi, lo) = pivot_points(b, k);
    let (mut h, mut l) = (nans(b.len()), nans(b.len()));
    for i in hi {
        h[i] = b[i].h;
    }
    for i in lo {
        l[i] = b[i].l;
    }
    Output {
        plots: vec![
            Plot { name: "High", values: h, style: Style::Marks },
            Plot { name: "Low", values: l, style: Style::Marks },
        ],
        ..Default::default()
    }
}

/// Swing pivots as in `talipp.indicators.ZigZag` (no minimum trend length), joined by lines.
pub fn zigzag(b: &[Bar], dev: f64) -> Output {
    let mut z: S = nans(b.len());
    let k = dev / 100.0;
    // (bar, price, is high)
    let mut pts: Vec<(usize, f64, bool)> = b.first().map(|x| vec![(0, x.l, false)]).unwrap_or_default();
    for (i, x) in b.iter().enumerate().skip(1) {
        let last = *pts.last().expect("seeded with the first bar");
        let (turned, further) = if last.2 {
            (x.l <= last.1 * (1.0 - k), x.h >= last.1)
        } else {
            (x.h >= last.1 * (1.0 + k), x.l <= last.1)
        };
        if turned {
            pts.push((i, if last.2 { x.l } else { x.h }, !last.2));
        } else if further {
            *pts.last_mut().expect("seeded") = (i, if last.2 { x.h } else { x.l }, last.2);
        }
    }
    for w in pts.windows(2) {
        let ((a, pa, _), (c, pc, _)) = (w[0], w[1]);
        for i in a..=c {
            z[i] = if c == a { pc } else { pa + (pc - pa) * (i - a) as f64 / (c - a) as f64 };
        }
    }
    Output { plots: vec![Plot { name: "ZigZag", values: z, style: Style::Line }], ..Default::default() }
}

fn ratio_label(r: f64) -> &'static str {
    const NAMES: [(f64, &str); 12] = [
        (0.0, "0"), (0.236, "0.236"), (0.382, "0.382"), (0.5, "0.5"), (0.618, "0.618"), (0.786, "0.786"),
        (1.0, "1"), (1.272, "1.272"), (1.618, "1.618"), (2.618, "2.618"), (3.618, "3.618"), (4.236, "4.236"),
    ];
    NAMES.iter().find(|x| (x.0 - r).abs() < 1e-9).map_or("", |x| x.1)
}

/// TradingView's Auto Fib Retracement: the levels across the last zigzag leg, 0 at its end.
pub fn auto_fib(b: &[Bar], deviation: f64, depth: usize) -> Output {
    let mut zones = Vec::new();
    if let Some((i, j, from, to)) = crate::overlays::swing_fib(b, deviation, depth) {
        let up = to > from;
        for l in crate::smc::LEVELS.iter().filter(|l| l.on) {
            let y = to + (from - to) * l.ratio;
            let label = ratio_label(l.ratio);
            zones.push(Zone { start: i.min(j), end: b.len() - 1, top: y, bottom: y, bullish: up, label, minor: false, color: Some(l.color), level: true, fill: true });
        }
    }
    Output { zones, ..Default::default() }
}

pub enum Pivot {
    Standard,
    Fibonacci,
    Camarilla,
    Woodie,
    DeMark,
}

/// Levels from the previous day (previous week for daily bars and above).
pub fn pivots(b: &[Bar], kind: Pivot) -> Output {
    let step = if b.len() > 1 { b[1].t - b[0].t } else { 60 };
    let period = if step >= 86400 { 604800 } else { 86400 };
    let names: &[&'static str] = if matches!(kind, Pivot::DeMark) { &["P", "R1", "S1"] } else { &["P", "R1", "S1", "R2", "S2", "R3", "S3"] };
    let mut series: Vec<S> = names.iter().map(|_| nans(b.len())).collect();
    let (mut key, mut prev, mut cur) = (i64::MIN, None::<Bar>, None::<Bar>);
    for (i, x) in b.iter().enumerate() {
        let k = (x.t + if period == 604800 { 3 * 86400 } else { 0 }).div_euclid(period);
        if k != key {
            key = k;
            prev = cur.take();
        }
        match &mut cur {
            None => cur = Some(*x),
            Some(c) => {
                c.h = c.h.max(x.h);
                c.l = c.l.min(x.l);
                c.c = x.c;
            }
        }
        let Some(d) = prev else { continue };
        let (h, l, c, r) = (d.h, d.l, d.c, d.h - d.l);
        let p = (h + l + c) / 3.0;
        let levels: Vec<f64> = match kind {
            Pivot::Standard => vec![p, 2.0 * p - l, 2.0 * p - h, p + r, p - r, h + 2.0 * (p - l), l - 2.0 * (h - p)],
            Pivot::Fibonacci => vec![p, p + 0.382 * r, p - 0.382 * r, p + 0.618 * r, p - 0.618 * r, p + r, p - r],
            Pivot::Camarilla => {
                let k = r * 1.1;
                vec![p, c + k / 12.0, c - k / 12.0, c + k / 6.0, c - k / 6.0, c + k / 4.0, c - k / 4.0]
            }
            Pivot::Woodie => {
                let p = (h + l + 2.0 * x.o) / 4.0;
                vec![p, 2.0 * p - l, 2.0 * p - h, p + r, p - r, h + 2.0 * (p - l), l - 2.0 * (h - p)]
            }
            Pivot::DeMark => {
                let s = if c < d.o { h + 2.0 * l + c } else if c > d.o { 2.0 * h + l + c } else { h + l + 2.0 * c };
                vec![s / 4.0, s / 2.0 - l, s / 2.0 - h]
            }
        };
        for (s, v) in series.iter_mut().zip(levels) {
            s[i] = v;
        }
    }
    Output {
        plots: names.iter().zip(series).map(|(&name, values)| Plot { name, values, style: Style::Marks }).collect(),
        ..Default::default()
    }
}
