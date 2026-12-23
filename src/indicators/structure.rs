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
        if around.clone().all(|j| b[j].h < b[i].h) {
            hi.push(i);
        }
        if around.clone().all(|j| b[j].l > b[i].l) {
            lo.push(i);
        }
    }
    (hi, lo)
}

/// Swing points as in `smartmoneyconcepts.swing_highs_lows`: 1 high, -1 low, 0 none.
/// A window of `len - 1` bars before and `len` after, then alternating highs and lows.
fn smc_swings(b: &[Bar], len: usize) -> Vec<i8> {
    let n = b.len();
    let mut hl = vec![0i8; n];
    let len = len.max(1);
    for i in len - 1..n.saturating_sub(len) {
        let w = &b[i + 1 - len..=i + len];
        if w.iter().all(|x| x.h <= b[i].h) {
            hl[i] = 1;
        } else if w.iter().all(|x| x.l >= b[i].l) {
            hl[i] = -1;
        }
    }
    loop {
        let pos: Vec<usize> = (0..n).filter(|&i| hl[i] != 0).collect();
        let mut drop = vec![false; pos.len()];
        for k in 0..pos.len().saturating_sub(1) {
            let (a, z) = (pos[k], pos[k + 1]);
            if hl[a] == 1 && hl[z] == 1 {
                if b[a].h < b[z].h {
                    drop[k] = true;
                } else {
                    drop[k + 1] = true;
                }
            }
            if hl[a] == -1 && hl[z] == -1 {
                if b[a].l > b[z].l {
                    drop[k] = true;
                } else {
                    drop[k + 1] = true;
                }
            }
        }
        if !drop.contains(&true) {
            break;
        }
        for (k, d) in drop.iter().enumerate() {
            if *d {
                hl[pos[k]] = 0;
            }
        }
    }
    let pos: Vec<usize> = (0..n).filter(|&i| hl[i] != 0).collect();
    if let (Some(&first), Some(&last)) = (pos.first(), pos.last()) {
        hl[0] = -hl[first];
        hl[n - 1] = -hl[last];
    }
    hl
}

/// Order blocks as in `smartmoneyconcepts.ob`; only the ones price has not mitigated are shown.
pub fn order_blocks(b: &[Bar], len: usize, show: usize) -> Output {
    let n = b.len();
    let hl = smc_swings(b, len);
    // Per bar: (direction, top, bottom, mitigated, formed at).
    let mut ob: Vec<Option<(i8, f64, f64, usize, usize)>> = vec![None; n];
    for dir in [1i8, -1] {
        let mut active: Vec<usize> = Vec::new();
        let mut broken = vec![false; n];
        let mut crossed = vec![false; n];
        let mut last_swing: Option<usize> = None;
        for i in 0..n {
            let x = &b[i];
            active.retain(|&k| {
                let Some((_, top, bottom, ..)) = ob[k] else { return true };
                if broken[k] {
                    let gone = if dir == 1 { x.h > top } else { x.l < bottom };
                    if gone {
                        ob[k] = None;
                    }
                    !gone
                } else {
                    if (dir == 1 && x.l < bottom) || (dir == -1 && x.h > top) {
                        broken[k] = true;
                        if let Some(o) = &mut ob[k] {
                            o.3 = if dir == 1 { i - 1 } else { i };
                        }
                    }
                    true
                }
            });
            if i > 0 && hl[i - 1] == dir {
                last_swing = Some(i - 1);
            }
            let Some(s) = last_swing else { continue };
            let crosses = if dir == 1 { x.c > b[s].h } else { x.c < b[s].l };
            if !crosses || crossed[s] {
                continue;
            }
            crossed[s] = true;
            // Default: the previous candle (the library swaps its high and low for bullish blocks).
            let mut at = i - 1;
            let (mut top, mut bottom) = if dir == 1 { (b[at].l, b[at].h) } else { (b[at].h, b[at].l) };
            if i - s > 1 {
                let mut best = s + 1;
                for k in s + 1..i {
                    if (dir == 1 && b[k].l <= b[best].l) || (dir == -1 && b[k].h >= b[best].h) {
                        best = k;
                    }
                }
                at = best;
                (top, bottom) = (b[at].h, b[at].l);
            }
            ob[at] = Some((dir, top, bottom, 0, i));
            active.push(at);
        }
    }
    let mut zones: Vec<Zone> = ob
        .iter()
        .enumerate()
        .filter_map(|(k, o)| {
            let (dir, top, bottom, mitigated, _) = (*o)?;
            (mitigated == 0).then(|| Zone {
                start: k,
                end: n - 1,
                top: top.max(bottom),
                bottom: top.min(bottom),
                bullish: dir == 1,
                label: "OB",
            })
        })
        .collect();
    let skip = zones.len().saturating_sub(show);
    zones.drain(..skip);
    Output { zones, ..Default::default() }
}

/// Fair value gaps as in `smartmoneyconcepts.fvg`: a three-candle gap whose middle candle
/// points the same way. Shown until price trades back into the gap.
pub fn fair_value_gaps(b: &[Bar], show: usize) -> Output {
    let mut zones = Vec::new();
    for i in 1..b.len().saturating_sub(1) {
        let (a, m, z) = (&b[i - 1], &b[i], &b[i + 1]);
        let (top, bottom, bull) = if a.h < z.l && m.c > m.o {
            (z.l, a.h, true)
        } else if a.l > z.h && m.c < m.o {
            (a.l, z.h, false)
        } else {
            continue;
        };
        let filled = b[i + 2..].iter().any(|x| if bull { x.l <= top } else { x.h >= bottom });
        if !filled {
            zones.push(Zone { start: i, end: b.len() - 1, top, bottom, bullish: bull, label: "FVG" });
        }
    }
    let skip = zones.len().saturating_sub(show);
    zones.drain(..skip);
    Output { zones, ..Default::default() }
}

/// Break of structure and change of character as in `smartmoneyconcepts.bos_choch`
/// (close must break the level).
pub fn break_of_structure(b: &[Bar], len: usize) -> Output {
    let n = b.len();
    let hl = smc_swings(b, len);
    let mut pos: Vec<usize> = Vec::new();
    let mut levels: Vec<f64> = Vec::new();
    // Per bar: (direction, is change of character, level).
    let mut mark: Vec<Option<(i8, bool, f64)>> = vec![None; n];
    for i in 0..n {
        if hl[i] == 0 {
            continue;
        }
        levels.push(if hl[i] == 1 { b[i].h } else { b[i].l });
        if levels.len() >= 4 {
            let at = pos[pos.len() - 2];
            let v = &levels[levels.len() - 4..];
            let kinds: Vec<i8> = pos[pos.len() - 3..].iter().map(|&k| hl[k]).chain([hl[i]]).collect();
            let rising = kinds == [-1, 1, -1, 1];
            let falling = kinds == [1, -1, 1, -1];
            let level = v[1];
            if rising && v[0] < v[2] && v[2] < v[1] && v[1] < v[3] {
                mark[at] = Some((1, false, level));
            } else if falling && v[0] > v[2] && v[2] > v[1] && v[1] > v[3] {
                mark[at] = Some((-1, false, level));
            } else if rising && v[3] > v[1] && v[1] > v[0] && v[0] > v[2] {
                mark[at] = Some((1, true, level));
            } else if falling && v[3] < v[1] && v[1] < v[0] && v[0] < v[2] {
                mark[at] = Some((-1, true, level));
            } else {
                mark[at] = None;
            }
        }
        pos.push(i);
    }
    let mut broke = vec![0usize; n];
    let marked: Vec<usize> = (0..n).filter(|&i| mark[i].is_some()).collect();
    for &i in &marked {
        let Some((dir, _, level)) = mark[i] else { continue };
        let hit = (i + 2..n).find(|&j| if dir == 1 { b[j].c > level } else { b[j].c < level });
        if let Some(j) = hit {
            broke[i] = j;
            // A later break that happens first cancels earlier, still open ones.
            for &k in &marked {
                if k < i && broke[k] >= j {
                    mark[k] = None;
                }
            }
        }
    }
    let zones = marked
        .iter()
        .filter_map(|&i| {
            let (dir, choch, level) = mark[i]?;
            (broke[i] != 0).then(|| Zone {
                start: i,
                end: broke[i],
                top: level,
                bottom: level,
                bullish: dir == 1,
                label: if choch { "CHoCH" } else { "BOS" },
            })
        })
        .collect();
    Output { zones, ..Default::default() }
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
