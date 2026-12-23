//! Price-structure studies: order blocks, gaps, swings, pivots.

use super::math::{nans, S};
use super::{Output, Plot, Style, Zone};
use crate::core::Bar;

/// Bars that are the strict extreme of `k` neighbours on each side.
fn pivot_points(b: &[Bar], k: usize) -> (Vec<usize>, Vec<usize>) {
    let (mut hi, mut lo) = (Vec::new(), Vec::new());
    if b.len() < 2 * k + 1 {
        return (hi, lo);
    }
    for i in k..b.len() - k {
        let around = (i - k..=i + k).filter(|&j| j != i);
        if around.clone().all(|j| b[j].h < b[i].h || (j > i && b[j].h == b[i].h)) {
            hi.push(i);
        }
        if around.clone().all(|j| b[j].l > b[i].l || (j > i && b[j].l == b[i].l)) {
            lo.push(i);
        }
    }
    (hi, lo)
}

/// A close beyond the last confirmed swing: (break bar, swing bar, bullish).
fn breaks(b: &[Bar], k: usize) -> Vec<(usize, usize, bool)> {
    let (hi, lo) = pivot_points(b, k);
    let mut out = Vec::new();
    let (mut h, mut l) = (None::<usize>, None::<usize>);
    let (mut hn, mut ln) = (0, 0);
    for i in 0..b.len() {
        // A swing is only known k bars after it happens.
        while hn < hi.len() && hi[hn] + k < i {
            h = Some(hi[hn]);
            hn += 1;
        }
        while ln < lo.len() && lo[ln] + k < i {
            l = Some(lo[ln]);
            ln += 1;
        }
        if let Some(s) = h {
            if b[i].c > b[s].h {
                out.push((i, s, true));
                h = None;
            }
        }
        if let Some(s) = l {
            if b[i].c < b[s].l {
                out.push((i, s, false));
                l = None;
            }
        }
    }
    out
}

/// Keep zones price has not yet closed through, newest `show`.
fn unmitigated(b: &[Bar], zones: Vec<Zone>, show: usize) -> Vec<Zone> {
    let mut live: Vec<Zone> = zones
        .into_iter()
        .filter(|z| {
            b[z.end.min(b.len() - 1)..].iter().skip(1).all(|x| if z.bullish { x.c >= z.bottom } else { x.c <= z.top })
        })
        .collect();
    live.sort_by_key(|z| z.start);
    live.dedup_by_key(|z| z.start);
    let skip = live.len().saturating_sub(show);
    live.drain(..skip);
    for z in &mut live {
        z.end = b.len() - 1;
    }
    live
}

/// Order block: the last opposite candle before a break of structure.
pub fn order_blocks(b: &[Bar], k: usize, show: usize) -> Output {
    let zones = breaks(b, k)
        .into_iter()
        .filter_map(|(at, swing, bull)| {
            let ob = (swing..at).rev().find(|&i| if bull { b[i].c < b[i].o } else { b[i].c > b[i].o })?;
            Some(Zone { start: ob, end: at, top: b[ob].h, bottom: b[ob].l, bullish: bull, label: "OB" })
        })
        .collect::<Vec<_>>();
    Output { zones: unmitigated(b, zones, show), ..Default::default() }
}

/// Three-candle imbalance.
pub fn fair_value_gaps(b: &[Bar], show: usize) -> Output {
    let mut zones = Vec::new();
    for i in 2..b.len() {
        if b[i].l > b[i - 2].h {
            zones.push(Zone { start: i - 1, end: i, top: b[i].l, bottom: b[i - 2].h, bullish: true, label: "FVG" });
        } else if b[i].h < b[i - 2].l {
            zones.push(Zone { start: i - 1, end: i, top: b[i - 2].l, bottom: b[i].h, bullish: false, label: "FVG" });
        }
    }
    Output { zones: unmitigated(b, zones, show), ..Default::default() }
}

pub fn break_of_structure(b: &[Bar], k: usize) -> Output {
    let (mut up, mut dn) = (nans(b.len()), nans(b.len()));
    for (at, swing, bull) in breaks(b, k) {
        let (line, level) = if bull { (&mut up, b[swing].h) } else { (&mut dn, b[swing].l) };
        for v in line.iter_mut().take(at + 1).skip(swing) {
            *v = level;
        }
    }
    Output {
        plots: vec![
            Plot { name: "Bullish break", values: up, style: Style::Line },
            Plot { name: "Bearish break", values: dn, style: Style::Line },
        ],
        ..Default::default()
    }
}

pub fn support_resistance(b: &[Bar], k: usize, show: usize) -> Output {
    let (hi, lo) = pivot_points(b, k);
    let mut all: Vec<(usize, f64, bool)> =
        hi.iter().map(|&i| (i, b[i].h, false)).chain(lo.iter().map(|&i| (i, b[i].l, true))).collect();
    all.sort_by_key(|x| x.0);
    let skip = all.len().saturating_sub(show);
    let zones = all[skip..]
        .iter()
        .map(|&(i, price, support)| Zone {
            start: i,
            end: b.len() - 1,
            top: price,
            bottom: price,
            bullish: support,
            label: if support { "S" } else { "R" },
        })
        .collect();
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

/// Straight segments between reversals of at least `dev` percent.
pub fn zigzag(b: &[Bar], dev: f64) -> Output {
    let mut z: S = nans(b.len());
    if !b.is_empty() {
        let mut points: Vec<(usize, f64)> = Vec::new();
        let (mut hi, mut lo, mut up) = (0usize, 0usize, None::<bool>);
        for i in 1..b.len() {
            if b[i].h > b[hi].h {
                hi = i;
            }
            if b[i].l < b[lo].l {
                lo = i;
            }
            if up != Some(false) && b[i].l <= b[hi].h * (1.0 - dev / 100.0) && hi < i {
                points.push((hi, b[hi].h));
                up = Some(false);
                lo = i;
            } else if up != Some(true) && b[i].h >= b[lo].l * (1.0 + dev / 100.0) && lo < i {
                points.push((lo, b[lo].l));
                up = Some(true);
                hi = i;
            }
        }
        match up {
            Some(true) => points.push((hi, b[hi].h)),
            Some(false) => points.push((lo, b[lo].l)),
            None => {}
        }
        for w in points.windows(2) {
            let ((a, pa), (c, pc)) = (w[0], w[1]);
            for i in a..=c {
                z[i] = if c == a { pc } else { pa + (pc - pa) * (i - a) as f64 / (c - a) as f64 };
            }
        }
    }
    Output { plots: vec![Plot { name: "ZigZag", values: z, style: Style::Line }], ..Default::default() }
}

pub fn auto_fib(b: &[Bar], look: usize) -> Output {
    let mut zones = Vec::new();
    if b.len() > 1 {
        let from = b.len().saturating_sub(look);
        let hi = (from..b.len()).max_by(|&a, &c| b[a].h.total_cmp(&b[c].h)).unwrap_or(from);
        let lo = (from..b.len()).min_by(|&a, &c| b[a].l.total_cmp(&b[c].l)).unwrap_or(from);
        let up = lo < hi;
        let (a, z) = if up { (b[hi].h, b[lo].l) } else { (b[lo].l, b[hi].h) };
        for (ratio, label) in [(0.0, "0"), (0.236, "0.236"), (0.382, "0.382"), (0.5, "0.5"), (0.618, "0.618"), (0.786, "0.786"), (1.0, "1")] {
            let y = a + (z - a) * ratio;
            zones.push(Zone { start: hi.min(lo), end: b.len() - 1, top: y, bottom: y, bullish: up, label });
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
