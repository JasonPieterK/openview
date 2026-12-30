use super::math::*;
use super::{extra, structure};
use super::{Indicator, Output, Plot, Style};
use crate::core::Bar;

struct Px {
    o: S,
    h: S,
    l: S,
    c: S,
    v: S,
}
fn px(b: &[Bar]) -> Px {
    Px {
        o: b.iter().map(|x| x.o).collect(),
        h: b.iter().map(|x| x.h).collect(),
        l: b.iter().map(|x| x.l).collect(),
        c: b.iter().map(|x| x.c).collect(),
        v: b.iter().map(|x| x.v).collect(),
    }
}
fn n(v: f64) -> usize {
    (v.round() as usize).max(1)
}
fn line(name: &'static str, values: S) -> Plot {
    Plot { name, values, style: Style::Line }
}
fn hist(name: &'static str, values: S) -> Plot {
    Plot { name, values, style: Style::Histogram }
}
fn marks(name: &'static str, values: S) -> Plot {
    Plot { name, values, style: Style::Marks }
}
fn out(plots: Vec<Plot>) -> Output {
    Output { plots, ..Default::default() }
}
fn one(name: &'static str, values: S) -> Output {
    out(vec![line(name, values)])
}
fn lv(plots: Vec<Plot>, levels: &[f64]) -> Output {
    Output { plots, levels: levels.to_vec(), ..Default::default() }
}

fn hl2(p: &Px) -> S {
    zip(&p.h, &p.l, |h, l| (h + l) / 2.0)
}
fn hlc3(p: &Px) -> S {
    (0..p.c.len()).map(|i| (p.h[i] + p.l[i] + p.c[i]) / 3.0).collect()
}
/// True range; the first bar is high - low (TradingView `ta.tr(true)`).
pub(super) fn tr_of(h: &[f64], l: &[f64], c: &[f64]) -> S {
    (0..c.len())
        .map(|i| {
            if i == 0 {
                h[0] - l[0]
            } else {
                (h[i] - l[i]).max((h[i] - c[i - 1]).abs()).max((l[i] - c[i - 1]).abs())
            }
        })
        .collect()
}
fn atr_of(p: &Px, len: usize) -> S {
    rma(&tr_of(&p.h, &p.l, &p.c), len)
}
fn pct(a: &[f64], b: &[f64]) -> S {
    zip(a, b, |x, y| if y == 0.0 { 0.0 } else { 100.0 * (x - y) / y })
}
fn roc_of(x: &[f64], len: usize) -> S {
    pct(x, &shift(x, len))
}
fn dema_of(x: &[f64], len: usize) -> S {
    let e = ema(x, len);
    zip(&e, &ema(&e, len), |a, b| 2.0 * a - b)
}
fn tema_of(x: &[f64], len: usize) -> S {
    let e1 = ema(x, len);
    let e2 = ema(&e1, len);
    let e3 = ema(&e2, len);
    (0..x.len()).map(|i| 3.0 * e1[i] - 3.0 * e2[i] + e3[i]).collect()
}
fn hma_of(x: &[f64], len: usize) -> S {
    let d = zip(&wma(x, (len / 2).max(1)), &wma(x, len), |a, b| 2.0 * a - b);
    wma(&d, (len as f64).sqrt().floor() as usize)
}
fn vwma_of(x: &[f64], v: &[f64], len: usize) -> S {
    let xv = zip(x, v, |a, b| a * b);
    zip(&sma(&xv, len), &sma(v, len), |a, b| if b == 0.0 { NAN } else { a / b })
}
/// Exponential average with a per-bar smoothing factor.
fn adaptive(x: &[f64], start: usize, alpha: impl Fn(usize) -> f64) -> S {
    let mut o = nans(x.len());
    if start >= x.len() {
        return o;
    }
    let mut prev = x[start];
    for i in start..x.len() {
        let a = alpha(i);
        if a.is_finite() {
            prev += a * (x[i] - prev);
        }
        o[i] = prev;
    }
    o
}
fn efficiency(x: &[f64], len: usize) -> S {
    let step = map(&change(x, 1), f64::abs);
    let path = sum(&step, len);
    let dist = map(&change(x, len), f64::abs);
    div(&dist, &path)
}
fn cmo_sum(x: &[f64], len: usize) -> S {
    let d = change(x, 1);
    let up = sum(&map(&d, |v| if v.is_nan() { NAN } else { v.max(0.0) }), len);
    let dn = sum(&map(&d, |v| if v.is_nan() { NAN } else { (-v).max(0.0) }), len);
    zip(&up, &dn, |u, d| if u + d == 0.0 { 0.0 } else { 100.0 * (u - d) / (u + d) })
}
/// Returns (+DI, -DI, DX, smoothed +DM, smoothed -DM).
fn dmi(p: &Px, len: usize) -> (S, S, S, S, S) {
    let c = p.c.len();
    let (mut plus, mut minus, mut tr) = (nans(c), nans(c), nans(c));
    for i in 1..c {
        let up = p.h[i] - p.h[i - 1];
        let dn = p.l[i - 1] - p.l[i];
        plus[i] = if up > dn && up > 0.0 { up } else { 0.0 };
        minus[i] = if dn > up && dn > 0.0 { dn } else { 0.0 };
        tr[i] = (p.h[i] - p.l[i]).max((p.h[i] - p.c[i - 1]).abs()).max((p.l[i] - p.c[i - 1]).abs());
    }
    let (sp, sm, st) = (rma(&plus, len), rma(&minus, len), rma(&tr, len));
    let pdi = zip(&sp, &st, |a, b| if b == 0.0 { 0.0 } else { 100.0 * a / b });
    let mdi = zip(&sm, &st, |a, b| if b == 0.0 { 0.0 } else { 100.0 * a / b });
    let dx = zip(&pdi, &mdi, |a, b| if a + b == 0.0 { 0.0 } else { 100.0 * (a - b).abs() / (a + b) });
    let n_len = len as f64;
    (pdi, mdi, dx, map(&sp, |v| v * n_len), map(&sm, |v| v * n_len))
}
/// Close location value times volume (accumulation/distribution step).
fn mfv(p: &Px) -> S {
    (0..p.c.len())
        .map(|i| {
            let r = p.h[i] - p.l[i];
            if r == 0.0 {
                0.0
            } else {
                ((p.c[i] - p.l[i]) - (p.h[i] - p.c[i])) / r * p.v[i]
            }
        })
        .collect()
}
fn signed_volume(p: &Px) -> S {
    let d = change(&p.c, 1);
    zip(&d, &p.v, |d, v| if d > 0.0 { v } else if d < 0.0 { -v } else { 0.0 })
}
fn sar_of(p: &Px, step: f64, max: f64) -> S {
    let c = p.c.len();
    let mut o = nans(c);
    if c < 2 {
        return o;
    }
    let mut long = !((p.l[0] - p.l[1]) > (p.h[1] - p.h[0]).max(0.0));
    let (mut sar, mut ep) = if long { (p.l[0], p.h[1]) } else { (p.h[0], p.l[1]) };
    let mut af = step;
    let (mut ph, mut pl) = (p.h[1], p.l[1]);
    for i in 1..c {
        let (h, l) = (p.h[i], p.l[i]);
        if long {
            if l <= sar {
                long = false;
                sar = ep.max(ph).max(h);
                o[i] = sar;
                af = step;
                ep = l;
                sar = (sar + af * (ep - sar)).max(ph).max(h);
            } else {
                o[i] = sar;
                if h > ep {
                    ep = h;
                    af = (af + step).min(max);
                }
                sar = (sar + af * (ep - sar)).min(pl).min(l);
            }
        } else if h >= sar {
            long = true;
            sar = ep.min(pl).min(l);
            o[i] = sar;
            af = step;
            ep = h;
            sar = (sar + af * (ep - sar)).min(pl).min(l);
        } else {
            o[i] = sar;
            if l < ep {
                ep = l;
                af = (af + step).min(max);
            }
            sar = (sar + af * (ep - sar)).max(ph).max(h);
        }
        ph = h;
        pl = l;
    }
    o
}
/// Supertrend: (up-trend line, down-trend line).
fn supertrend_of(p: &Px, len: usize, mult: f64) -> (S, S) {
    let atr = atr_of(p, len);
    let mid = hl2(p);
    let c = p.c.len();
    let (mut up, mut dn) = (nans(c), nans(c));
    let (mut ub, mut lb, mut long) = (f64::MAX, f64::MIN, true);
    for i in 0..c {
        if !atr[i].is_finite() {
            continue;
        }
        let nu = mid[i] + mult * atr[i];
        let nl = mid[i] - mult * atr[i];
        let prev_close = if i > 0 { p.c[i - 1] } else { p.c[i] };
        ub = if nu < ub || prev_close > ub { nu } else { ub };
        lb = if nl > lb || prev_close < lb { nl } else { lb };
        if long && p.c[i] < lb {
            long = false;
        } else if !long && p.c[i] > ub {
            long = true;
        }
        if long {
            up[i] = lb;
        } else {
            dn[i] = ub;
        }
    }
    (up, dn)
}
/// Volume weighted average price that restarts each `period` seconds, with variance.
fn vwap_of(b: &[Bar], period: i64) -> (S, S) {
    let (mut pv, mut vv, mut pv2, mut key) = (0.0, 0.0, 0.0, i64::MIN);
    let (mut m, mut sd) = (nans(b.len()), nans(b.len()));
    for (i, x) in b.iter().enumerate() {
        // Unix day 0 was a Thursday; shift so weekly buckets start on Monday.
        let k = if period == 604800 { (x.t + 3 * 86400).div_euclid(period) } else { x.t.div_euclid(period) };
        if k != key {
            key = k;
            pv = 0.0;
            vv = 0.0;
            pv2 = 0.0;
        }
        let tp = (x.h + x.l + x.c) / 3.0;
        pv += tp * x.v;
        pv2 += tp * tp * x.v;
        vv += x.v;
        if vv > 0.0 {
            m[i] = pv / vv;
            sd[i] = (pv2 / vv - m[i] * m[i]).max(0.0).sqrt();
        }
    }
    (m, sd)
}
fn bands(mid: S, dev: S, k: f64) -> Output {
    let up = zip(&mid, &dev, |m, d| m + k * d);
    let lo = zip(&mid, &dev, |m, d| m - k * d);
    out(vec![line("Upper", up), line("Basis", mid), line("Lower", lo)])
}
/// Moving average by type: 1 SMA, 2 EMA, 3 SMMA (RMA), 4 WMA. Leading gaps stay gaps.
fn ma(x: &[f64], len: usize, kind: usize) -> S {
    let first = x.iter().position(|v| v.is_finite()).unwrap_or(x.len());
    let rest = &x[first..];
    let mut o = nans(first);
    o.extend(match kind {
        2 => ema(rest, len),
        3 => rma(rest, len),
        4 => wma(rest, len),
        _ => sma(rest, len),
    });
    o
}
fn tsi_of(x: &[f64], long: usize, short: usize) -> S {
    let d = change(x, 1);
    let a = ema(&ema(&d, long), short);
    let b = ema(&ema(&map(&d, f64::abs), long), short);
    zip(&a, &b, |a, b| if b == 0.0 { 0.0 } else { 100.0 * a / b })
}
fn fisher_of(p: &Px, len: usize) -> (S, S) {
    let m = hl2(p);
    let (hh, ll) = (highest(&m, len), lowest(&m, len));
    let mut f = nans(m.len());
    let (mut v, mut fi) = (0.0, 0.0);
    for i in 0..m.len() {
        if !hh[i].is_finite() {
            continue;
        }
        let r = hh[i] - ll[i];
        // TradingView floors the range so flat windows do not blow up.
        let raw = (m[i] - ll[i]) / r.max(0.001) - 0.5;
        // TradingView snaps anything beyond ±0.99 to ±0.999.
        v = 0.66 * raw + 0.67 * v;
        if v.abs() > 0.99 {
            v = 0.999f64.copysign(v);
        }
        fi = 0.5 * ((1.0 + v) / (1.0 - v)).ln() + 0.5 * fi;
        f[i] = fi;
    }
    let t = shift(&f, 1);
    (f, t)
}
fn schaff(x: &[f64], len: usize, fast: usize, slow: usize) -> S {
    let smooth = |s: S| adaptive(&s, s.iter().position(|v| v.is_finite()).unwrap_or(s.len()), |_| 0.5);
    let m = sub(&ema(x, fast), &ema(x, slow));
    let k = smooth(stoch(&m, &m, &m, len));
    smooth(stoch(&k, &k, &k, len))
}
/// MSB-OB as TradingView draws it: boxes, MSB lines with their labels and the zigzag,
/// within TradingView's limits of 500 boxes, 500 lines and 50 labels.
fn msb_output(b: &[Bar], len: usize, fib: f64) -> Output {
    msb_output_with(b, len, fib, true, true)
}

/// `zigzag`: draw the zigzag; `delete`: remove boxes price closed through.
fn msb_output_with(b: &[Bar], len: usize, fib: f64, zigzag: bool, delete: bool) -> Output {
    use super::{msb, Art};
    let n = b.len();
    if n == 0 {
        return Output::default();
    }
    let m = msb::run_with(b, len, fib.clamp(0.0, 1.0), delete);
    // Colours of the person's TradingView setup: magenta and pink for bearish order and
    // breaker / mitigation blocks, dark and light green for bullish ones; the name in white
    // at the box's right end, ten bars past the newest bar as the script draws it.
    let fill = |kind: &str| -> [u8; 4] {
        match kind {
            "Be-OB" => [174, 61, 127, 200],
            "Bu-OB" => [62, 141, 96, 200],
            k if k.starts_with("Be") => [246, 153, 208, 200],
            _ => [153, 218, 184, 200],
        }
    };
    let skip = m.boxes.len().saturating_sub(500);
    let mut art: Vec<Art> = m.boxes[skip..]
        .iter()
        .map(|x| Art::Box { a: (x.left as f64 - 0.5, x.top), b: (x.right as f64, x.bottom), fill: Some(fill(x.kind)), border: None, text: x.kind.into(), ink: if x.kind.ends_with("OB") { [255, 255, 255, 255] } else { [0, 0, 0, 255] }, halign: 1 })
        .collect();
    let (up, down, leg) = ([76, 175, 80, 255], [244, 67, 54, 255], [61, 99, 221, 255]);
    // Lines in the order they were drawn: zigzag legs and breaks, newest 500.
    let mut lines: Vec<(usize, Art)> = m.legs.iter().filter(|_| zigzag).map(|&(a, z)| (a.0.max(z.0), Art::Line { a: (a.0 as f64, a.1), b: (z.0 as f64, z.1), color: leg, width: 1.0, left: false, right: false })).collect();
    lines.extend(m.breaks.iter().map(|x| (x.to, Art::Line { a: (x.from as f64, x.level), b: (x.to as f64, x.level), color: if x.bullish { up } else { down }, width: 2.0, left: false, right: false })));
    lines.sort_by_key(|l| l.0);
    let skip = lines.len().saturating_sub(500);
    art.extend(lines.into_iter().skip(skip).map(|l| l.1));
    let skip = m.breaks.len().saturating_sub(50);
    art.extend(m.breaks[skip..].iter().map(|x| Art::Text { at: (x.label_at as f64, x.level), text: "MSB".into(), ink: if x.bullish { up } else { down }, back: None, side: if x.bullish { 1 } else { -1 } }));
    Output { art, ..Default::default() }
}

/// Smart Money Concept's settings, in order: on/off switches are 1 on, 2 off.
pub const SMC_PARAMS: [(&str, f64); 22] = [
    ("Show internal structure", 1.0),
    ("Internal length", 5.0),
    ("Show swing structure", 1.0),
    ("Swing length", 50.0),
    ("Show internal order blocks", 1.0),
    ("Internal order blocks", 5.0),
    ("Show swing order blocks", 1.0),
    ("Swing order blocks", 5.0),
    ("Order block filter", 1.0),
    ("Order block mitigation", 1.0),
    ("Show equal highs / lows", 1.0),
    ("Bars confirmation", 3.0),
    ("Threshold", 0.1),
    ("Show fair value gaps", 1.0),
    ("Auto threshold", 1.0),
    ("Extend FVG", 5000.0),
    ("Show MSB & OB", 1.0),
    ("ZigZag length", 9.0),
    ("Fib factor", 0.33),
    ("Show support / resistance", 1.0),
    ("Timeframe", 2.0),
    ("Levels", 3.0),
];

pub(super) fn msb_part(b: &[Bar], len: usize, fib: f64) -> Output {
    msb_output(b, len, fib)
}

macro_rules! ind {
    ($id:expr, $name:expr, $cat:expr, $ov:expr, [$($p:expr),*], $f:expr) => {
        Indicator { id: $id, name: $name, category: $cat, overlay: $ov, params: &[$($p),*], calc: $f }
    };
}
const MA: &str = "Moving averages";
const TR: &str = "Trend";
const MO: &str = "Momentum";
const VT: &str = "Volatility";
const VO: &str = "Volume";
const ST: &str = "Structure";
const SS: &str = "Statistics";

pub static ALL: &[Indicator] = &[
    // ---- moving averages ----
    ind!("sma", "Simple Moving Average", MA, true, [("Length", 9.0)], |b, p| one("SMA", sma(&px(b).c, n(p[0])))),
    ind!("ema", "Exponential Moving Average", MA, true, [("Length", 9.0)], |b, p| one("EMA", ema(&px(b).c, n(p[0])))),
    // The person's four averages, each its own indicator in the list.
    ind!("ema9", "EMA 9", MA, true, [("Length", 9.0)], |b, p| one("EMA", ema(&px(b).c, n(p[0])))),
    ind!("ema21", "EMA 21", MA, true, [("Length", 21.0)], |b, p| one("EMA", ema(&px(b).c, n(p[0])))),
    ind!("ema34", "EMA 34", MA, true, [("Length", 34.0)], |b, p| one("EMA", ema(&px(b).c, n(p[0])))),
    ind!("ema90", "EMA 90", MA, true, [("Length", 90.0)], |b, p| one("EMA", ema(&px(b).c, n(p[0])))),
    ind!("wma", "Weighted Moving Average", MA, true, [("Length", 20.0)], |b, p| one("WMA", wma(&px(b).c, n(p[0])))),
    ind!("rma", "Smoothed Moving Average (RMA)", MA, true, [("Length", 14.0)], |b, p| one("RMA", rma(&px(b).c, n(p[0])))),
    ind!("dema", "Double EMA", MA, true, [("Length", 20.0)], |b, p| one("DEMA", dema_of(&px(b).c, n(p[0])))),
    ind!("tema", "Triple EMA", MA, true, [("Length", 20.0)], |b, p| one("TEMA", tema_of(&px(b).c, n(p[0])))),
    ind!("trima", "Triangular Moving Average", MA, true, [("Length", 20.0)], |b, p| {
        let l = n(p[0]);
        let (a, z) = if l % 2 == 1 { ((l + 1) / 2, (l + 1) / 2) } else { (l / 2, l / 2 + 1) };
        one("TRIMA", sma(&sma(&px(b).c, a), z))
    }),
    ind!("hma", "Hull Moving Average", MA, true, [("Length", 20.0)], |b, p| one("HMA", hma_of(&px(b).c, n(p[0])))),
    ind!("vwma", "Volume Weighted Moving Average", MA, true, [("Length", 20.0)], |b, p| {
        let x = px(b);
        one("VWMA", vwma_of(&x.c, &x.v, n(p[0])))
    }),
    ind!("alma", "Arnaud Legoux Moving Average", MA, true, [("Length", 21.0), ("Offset", 0.85), ("Sigma", 6.0)], |b, p| {
        let l = n(p[0]);
        let m = p[1] * (l as f64 - 1.0);
        let s = l as f64 / p[2];
        one("ALMA", roll(&px(b).c, l, |w| {
            let (mut a, mut d) = (0.0, 0.0);
            for (i, v) in w.iter().enumerate() {
                let k = (-((i as f64 - m).powi(2)) / (2.0 * s * s)).exp();
                a += v * k;
                d += k;
            }
            a / d
        }))
    }),
    ind!("lsma", "Least Squares Moving Average", MA, true, [("Length", 25.0)], |b, p| one("LSMA", linreg(&px(b).c, n(p[0]), 0.0))),
    ind!("zlema", "Zero Lag EMA", MA, true, [("Length", 20.0)], |b, p| {
        let c = px(b).c;
        let l = n(p[0]);
        let lag = (l - 1) / 2;
        let d = zip(&c, &shift(&c, lag), |a, z| 2.0 * a - z);
        one("ZLEMA", ema(&d, l))
    }),
    ind!("kama", "Kaufman Adaptive Moving Average", MA, true, [("Length", 10.0)], |b, p| {
        let c = px(b).c;
        let l = n(p[0]);
        let er = efficiency(&c, l);
        let mut o = nans(c.len());
        if c.len() > l {
            let mut prev = c[l - 1];
            for i in l..c.len() {
                let sc = (er[i] * (2.0 / 3.0 - 2.0 / 31.0) + 2.0 / 31.0).powi(2);
                prev += sc * (c[i] - prev);
                o[i] = prev;
            }
        }
        one("KAMA", o)
    }),
    ind!("t3", "Tillson T3", MA, true, [("Length", 5.0), ("Factor", 0.7)], |b, p| {
        let l = n(p[0]);
        let v = p[1];
        let gd = |x: &[f64]| {
            let e = ema(x, l);
            zip(&e, &ema(&e, l), |a, z| a * (1.0 + v) - z * v)
        };
        one("T3", gd(&gd(&gd(&px(b).c))))
    }),
    ind!("mcginley", "McGinley Dynamic", MA, true, [("Length", 14.0)], |b, p| {
        let c = px(b).c;
        let l = p[0];
        let mut o = nans(c.len());
        if let Some(&f) = c.first() {
            let mut m = f;
            for i in 0..c.len() {
                m += (c[i] - m) / (l * (c[i] / m).powi(4));
                o[i] = m;
            }
        }
        one("McGinley", o)
    }),
    ind!("vidya", "Variable Index Dynamic Average", MA, true, [("Length", 14.0)], |b, p| {
        let c = px(b).c;
        let l = n(p[0]);
        let cmo = cmo_sum(&c, l);
        let k = 2.0 / (l as f64 + 1.0);
        one("VIDYA", adaptive(&c, l.min(c.len()), |i| k * cmo[i].abs() / 100.0))
    }),
    ind!("frama", "Fractal Adaptive Moving Average", MA, true, [("Length", 16.0)], |b, p| {
        // John Ehlers, "Fractal Adaptive Moving Average": median price, two half windows.
        let x = px(b);
        let price = hl2(&x);
        let l = (n(p[0]) / 2 * 2).max(2);
        let half = l / 2;
        let (h1, l1) = (highest(&x.h, half), lowest(&x.l, half));
        let (h3, l3) = (highest(&x.h, l), lowest(&x.l, l));
        let mut o = nans(price.len());
        let (mut filt, mut alpha) = (NAN, 1.0);
        for i in 0..price.len() {
            if i < l {
                filt = price[i];
                continue;
            }
            let n1 = (h1[i] - l1[i]) / half as f64;
            let n2 = (h1[i - half] - l1[i - half]) / half as f64;
            let n3 = (h3[i] - l3[i]) / l as f64;
            if n1 > 0.0 && n2 > 0.0 && n3 > 0.0 {
                let d = ((n1 + n2).ln() - n3.ln()) / 2f64.ln();
                alpha = (-4.6 * (d - 1.0)).exp().clamp(0.01, 1.0);
            }
            filt += alpha * (price[i] - filt);
            o[i] = filt;
        }
        one("FRAMA", o)
    }),
    ind!("ma_ribbon", "Moving Average Ribbon", MA, true, [("Start", 20.0), ("Step", 20.0)], |b, p| {
        let c = px(b).c;
        let (s, d) = (n(p[0]), n(p[1]));
        out(["MA 1", "MA 2", "MA 3", "MA 4", "MA 5", "MA 6"].iter().enumerate().map(|(i, name)| line(name, ema(&c, s + i * d))).collect())
    }),
    ind!("ema_cross", "EMA Cross", MA, true, [("Fast", 9.0), ("Slow", 21.0)], |b, p| {
        let c = px(b).c;
        out(vec![line("Fast", ema(&c, n(p[0]))), line("Slow", ema(&c, n(p[1])))])
    }),
    ind!("sma_cross", "Moving Average Crossover", MA, true, [("Fast", 9.0), ("Slow", 21.0)], |b, p| {
        let c = px(b).c;
        out(vec![line("Fast", sma(&c, n(p[0]))), line("Slow", sma(&c, n(p[1])))])
    }),
    ind!("gmma", "Guppy Multiple Moving Average", MA, true, [], |b, _| {
        let c = px(b).c;
        let names = ["S3", "S5", "S8", "S10", "S12", "S15", "L30", "L35", "L40", "L45", "L50", "L60"];
        let lens = [3, 5, 8, 10, 12, 15, 30, 35, 40, 45, 50, 60];
        out(names.iter().zip(lens).map(|(nm, l)| line(nm, ema(&c, l))).collect())
    }),
    ind!("alligator", "Williams Alligator", MA, true, [("Jaw", 13.0), ("Teeth", 8.0), ("Lips", 5.0)], |b, p| {
        let m = hl2(&px(b));
        out(vec![
            line("Jaw", shift(&rma(&m, n(p[0])), 8)),
            line("Teeth", shift(&rma(&m, n(p[1])), 5)),
            line("Lips", shift(&rma(&m, n(p[2])), 3)),
        ])
    }),
    ind!("midpoint", "Midpoint", MA, true, [("Length", 14.0)], |b, p| {
        let c = px(b).c;
        one("Mid", zip(&highest(&c, n(p[0])), &lowest(&c, n(p[0])), |a, z| (a + z) / 2.0))
    }),
    ind!("midprice", "Midprice", MA, true, [("Length", 14.0)], |b, p| {
        let x = px(b);
        one("Mid", zip(&highest(&x.h, n(p[0])), &lowest(&x.l, n(p[0])), |a, z| (a + z) / 2.0))
    }),
    ind!("median", "Median Price (HL2)", MA, true, [], |b, _| one("HL2", hl2(&px(b)))),
    ind!("typical", "Typical Price (HLC3)", MA, true, [], |b, _| one("HLC3", hlc3(&px(b)))),
    ind!("avgprice", "Average Price (OHLC4)", MA, true, [], |b, _| {
        one("OHLC4", b.iter().map(|x| (x.o + x.h + x.l + x.c) / 4.0).collect())
    }),
    ind!("wclose", "Weighted Close", MA, true, [], |b, _| one("WCLOSE", b.iter().map(|x| (x.h + x.l + 2.0 * x.c) / 4.0).collect())),
    // ---- trend ----
    ind!("vwap", "VWAP (session)", TR, true, [], |b, _| one("VWAP", vwap_of(b, 86400).0)),
    ind!("vwap_week", "VWAP (weekly)", TR, true, [], |b, _| one("VWAP W", vwap_of(b, 604800).0)),
    ind!("vwap_bands", "VWAP Bands", TR, true, [("Multiplier", 2.0)], |b, p| {
        let (m, sd) = vwap_of(b, 86400);
        bands(m, sd, p[0])
    }),
    ind!("supertrend", "Supertrend", TR, true, [("ATR length", 10.0), ("Factor", 3.0)], |b, p| {
        let (u, d) = supertrend_of(&px(b), n(p[0]), p[1]);
        out(vec![line("Up", u), line("Down", d)])
    }),
    ind!("sar", "Parabolic SAR", TR, true, [("Step", 0.02), ("Max", 0.2)], |b, p| out(vec![marks("SAR", sar_of(&px(b), p[0], p[1]))])),
    ind!("ichimoku", "Ichimoku Cloud", TR, true, [("Conversion", 9.0), ("Base", 26.0), ("Span B", 52.0)], |b, p| {
        let x = px(b);
        let mid = |l: usize| zip(&highest(&x.h, l), &lowest(&x.l, l), |a, z| (a + z) / 2.0);
        let (t, k) = (mid(n(p[0])), mid(n(p[1])));
        let d = n(p[1]) - 1;
        let a = shift(&zip(&t, &k, |a, z| (a + z) / 2.0), d);
        let bb = shift(&mid(n(p[2])), d);
        let lag = (0..x.c.len()).map(|i| x.c.get(i + d).copied().unwrap_or(NAN)).collect();
        out(vec![line("Tenkan", t), line("Kijun", k), line("Span A", a), line("Span B", bb), line("Chikou", lag)])
    }),
    ind!("adx", "ADX / Directional Movement", TR, false, [("Length", 14.0)], |b, p| {
        let l = n(p[0]);
        let (pdi, mdi, dx, _, _) = dmi(&px(b), l);
        lv(vec![line("ADX", rma(&dx, l)), line("+DI", pdi), line("-DI", mdi)], &[25.0])
    }),
    ind!("adxr", "ADX Rating", TR, false, [("Length", 14.0)], |b, p| {
        let l = n(p[0]);
        let a = rma(&dmi(&px(b), l).2, l);
        one("ADXR", zip(&a, &shift(&a, l - 1), |x, y| (x + y) / 2.0))
    }),
    ind!("dx", "Directional Index", TR, false, [("Length", 14.0)], |b, p| one("DX", dmi(&px(b), n(p[0])).2)),
    ind!("aroon", "Aroon", TR, false, [("Length", 14.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]);
        let ago = |w: &[f64], best: fn(f64, f64) -> bool| {
            let mut at = 0;
            for i in 1..w.len() {
                if best(w[i], w[at]) {
                    at = i;
                }
            }
            100.0 * at as f64 / (w.len() - 1) as f64
        };
        let up = roll(&x.h, l + 1, |w| ago(w, |a, z| a >= z));
        let dn = roll(&x.l, l + 1, |w| ago(w, |a, z| a <= z));
        lv(vec![line("Up", up), line("Down", dn)], &[30.0, 70.0])
    }),
    ind!("aroonosc", "Aroon Oscillator", TR, false, [("Length", 14.0)], |b, p| {
        let a = (super::by_id("aroon").map(|i| i.run(b, p))).unwrap_or_default();
        lv(vec![hist("Osc", sub(&a.plots[0].values, &a.plots[1].values))], &[0.0])
    }),
    ind!("vortex", "Vortex Indicator", TR, false, [("Length", 14.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]);
        let c = x.c.len();
        let (mut vp, mut vm, mut tr) = (nans(c), nans(c), nans(c));
        for i in 1..c {
            vp[i] = (x.h[i] - x.l[i - 1]).abs();
            vm[i] = (x.l[i] - x.h[i - 1]).abs();
            tr[i] = (x.h[i] - x.l[i]).max((x.h[i] - x.c[i - 1]).abs()).max((x.l[i] - x.c[i - 1]).abs());
        }
        let st = sum(&tr, l);
        lv(vec![line("VI+", div(&sum(&vp, l), &st)), line("VI-", div(&sum(&vm, l), &st))], &[1.0])
    }),
    ind!("chop", "Choppiness Index", TR, false, [("Length", 14.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]).max(2);
        let s = sum(&tr_of(&x.h, &x.l, &x.c), l);
        let r = sub(&highest(&x.h, l), &lowest(&x.l, l));
        lv(vec![line("CHOP", zip(&s, &r, |s, r| if r == 0.0 { 0.0 } else { 100.0 * (s / r).log10() / (l as f64).log10() }))], &[38.2, 61.8])
    }),
    ind!("chandelier", "Chandelier Exit", TR, true, [("Length", 22.0), ("Multiplier", 3.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]);
        let a = atr_of(&x, l);
        out(vec![
            line("Long stop", zip(&highest(&x.h, l), &a, |h, a| h - p[1] * a)),
            line("Short stop", zip(&lowest(&x.l, l), &a, |lo, a| lo + p[1] * a)),
        ])
    }),
    ind!("kroll", "Chande Kroll Stop", TR, true, [("ATR length", 10.0), ("Multiplier", 1.0), ("Stop length", 9.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]);
        let a = atr_of(&x, l);
        let first_high = zip(&highest(&x.h, l), &a, |h, a| h - p[1] * a);
        let first_low = zip(&lowest(&x.l, l), &a, |lo, a| lo + p[1] * a);
        out(vec![line("Short", highest(&first_high, n(p[2]))), line("Long", lowest(&first_low, n(p[2])))])
    }),
    ind!("atr_trail", "ATR Trailing Stop", TR, true, [("Length", 14.0), ("Multiplier", 3.0)], |b, p| {
        let x = px(b);
        let a = atr_of(&x, n(p[0]));
        let mut o = nans(x.c.len());
        let mut stop = 0.0;
        for i in 1..x.c.len() {
            if !a[i].is_finite() {
                continue;
            }
            let k = p[1] * a[i];
            let (c, pc) = (x.c[i], x.c[i - 1]);
            stop = if c > stop && pc > stop {
                (c - k).max(stop)
            } else if c < stop && pc < stop {
                (c + k).min(stop)
            } else if c > stop {
                c - k
            } else {
                c + k
            };
            o[i] = stop;
        }
        one("Stop", o)
    }),
    ind!("linreg_slope", "Linear Regression Slope", TR, false, [("Length", 14.0)], |b, p| {
        lv(vec![line("Slope", roll(&px(b).c, n(p[0]), |w| linfit(w).0))], &[0.0])
    }),
    ind!("linreg_angle", "Linear Regression Angle", TR, false, [("Length", 14.0)], |b, p| {
        lv(vec![line("Angle", roll(&px(b).c, n(p[0]), |w| linfit(w).0.atan().to_degrees()))], &[0.0])
    }),
    ind!("linreg_intercept", "Linear Regression Intercept", TR, true, [("Length", 14.0)], |b, p| {
        one("Intercept", roll(&px(b).c, n(p[0]), |w| linfit(w).1))
    }),
    ind!("tsf", "Time Series Forecast", TR, true, [("Length", 14.0)], |b, p| one("TSF", linreg(&px(b).c, n(p[0]), -1.0))),
    ind!("trix", "TRIX", TR, false, [("Length", 18.0)], |b, p| {
        let l = n(p[0]);
        let e = ema(&ema(&ema(&px(b).c, l), l), l);
        lv(vec![line("TRIX", roc_of(&e, 1))], &[0.0])
    }),
    ind!("mass", "Mass Index", TR, false, [("Length", 25.0)], |b, p| {
        let x = px(b);
        let r = sub(&x.h, &x.l);
        let e = ema(&r, 9);
        lv(vec![line("Mass", sum(&div(&e, &ema(&e, 9)), n(p[0])))], &[26.5, 27.0])
    }),
    ind!("vhf", "Vertical Horizontal Filter", TR, false, [("Length", 28.0)], |b, p| {
        let c = px(b).c;
        let l = n(p[0]);
        let r = sub(&highest(&c, l), &lowest(&c, l));
        one("VHF", div(&r, &sum(&map(&change(&c, 1), f64::abs), l)))
    }),
    // ---- momentum ----
    ind!("rsi", "Relative Strength Index", MO, false, [("Length", 14.0), ("MA length", 14.0), ("MA type", 1.0)], |b, p| {
        let r = rsi(&px(b).c, n(p[0]));
        let m = ma(&r, n(p[1]), n(p[2]));
        lv(vec![line("RSI", r), line("RSI-based MA", m)], &[70.0, 50.0, 30.0])
    }),
    // The owner's default is 5, 3, 3 (TradingView's own is 14, 1, 3).
    ind!("stoch", "Stochastic", MO, false, [("%K length", 5.0), ("%K smoothing", 3.0), ("%D smoothing", 3.0)], |b, p| {
        let x = px(b);
        let k = sma(&stoch(&x.c, &x.h, &x.l, n(p[0])), n(p[1]));
        let d = sma(&k, n(p[2]));
        lv(vec![line("%K", k), line("%D", d)], &[20.0, 50.0, 80.0])
    }),
    ind!("stochf", "Stochastic Fast", MO, false, [("%K", 14.0), ("%D", 3.0)], |b, p| {
        let x = px(b);
        let k = stoch(&x.c, &x.h, &x.l, n(p[0]));
        let d = sma(&k, n(p[1]));
        lv(vec![line("%K", k), line("%D", d)], &[20.0, 80.0])
    }),
    ind!("stochrsi", "Stochastic RSI", MO, false, [("RSI length", 14.0), ("Stoch length", 14.0), ("K", 3.0), ("D", 3.0)], |b, p| {
        let r = rsi(&px(b).c, n(p[0]));
        let k = sma(&stoch(&r, &r, &r, n(p[1])), n(p[2]));
        let d = sma(&k, n(p[3]));
        lv(vec![line("K", k), line("D", d)], &[20.0, 80.0])
    }),
    ind!("macd", "MACD", MO, false, [("Fast", 12.0), ("Slow", 26.0), ("Signal", 9.0), ("Oscillator MA type", 2.0), ("Signal MA type", 2.0)], |b, p| {
        let c = px(b).c;
        let m = sub(&ma(&c, n(p[0]), n(p[3])), &ma(&c, n(p[1]), n(p[3])));
        let sg = ma(&m, n(p[2]), n(p[4]));
        out(vec![hist("Histogram", sub(&m, &sg)), line("MACD", m), line("Signal", sg)])
    }),
    ind!("apo", "Absolute Price Oscillator", MO, false, [("Fast", 12.0), ("Slow", 26.0)], |b, p| {
        let c = px(b).c;
        lv(vec![line("APO", sub(&ema(&c, n(p[0])), &ema(&c, n(p[1]))))], &[0.0])
    }),
    ind!("ppo", "Percentage Price Oscillator", MO, false, [("Fast", 12.0), ("Slow", 26.0)], |b, p| {
        let c = px(b).c;
        lv(vec![line("PPO", pct(&ema(&c, n(p[0])), &ema(&c, n(p[1]))))], &[0.0])
    }),
    ind!("cci", "Commodity Channel Index", MO, false, [("Length", 20.0)], |b, p| {
        let t = hlc3(&px(b));
        let l = n(p[0]);
        let m = sma(&t, l);
        let d = meandev(&t, l);
        let v = (0..t.len()).map(|i| if d[i] == 0.0 { 0.0 } else { (t[i] - m[i]) / (0.015 * d[i]) }).collect();
        lv(vec![line("CCI", v)], &[-100.0, 100.0])
    }),
    ind!("woodies", "Woodies CCI", MO, false, [("CCI", 14.0), ("Turbo", 6.0)], |b, p| {
        let base = super::by_id("cci").unwrap();
        let a = base.run(b, &[p[0]]).plots.remove(0).values;
        let t = base.run(b, &[p[1]]).plots.remove(0).values;
        lv(vec![hist("CCI", a), line("Turbo", t)], &[-100.0, 0.0, 100.0])
    }),
    ind!("willr", "Williams %R", MO, false, [("Length", 14.0)], |b, p| {
        let x = px(b);
        lv(vec![line("%R", map(&stoch(&x.c, &x.h, &x.l, n(p[0])), |v| v - 100.0))], &[-80.0, -20.0])
    }),
    ind!("mom", "Momentum", MO, false, [("Length", 10.0)], |b, p| lv(vec![line("MOM", change(&px(b).c, n(p[0])))], &[0.0])),
    ind!("roc", "Rate of Change", MO, false, [("Length", 9.0)], |b, p| lv(vec![line("ROC", roc_of(&px(b).c, n(p[0])))], &[0.0])),
    ind!("cmo", "Chande Momentum Oscillator", MO, false, [("Length", 9.0)], |b, p| lv(vec![line("CMO", cmo_sum(&px(b).c, n(p[0])))], &[-50.0, 0.0, 50.0])),
    ind!("tsi", "True Strength Index", MO, false, [("Long", 25.0), ("Short", 13.0), ("Signal", 13.0)], |b, p| {
        let t = tsi_of(&px(b).c, n(p[0]), n(p[1]));
        let s = ema(&t, n(p[2]));
        lv(vec![line("TSI", t), line("Signal", s)], &[0.0])
    }),
    ind!("smi", "SMI Ergodic Oscillator", MO, false, [("Long", 20.0), ("Short", 5.0), ("Signal", 5.0)], |b, p| {
        let t = tsi_of(&px(b).c, n(p[0]), n(p[1]));
        lv(vec![hist("SMIO", sub(&t, &ema(&t, n(p[2]))))], &[0.0])
    }),
    ind!("uo", "Ultimate Oscillator", MO, false, [("Fast", 7.0), ("Middle", 14.0), ("Slow", 28.0)], |b, p| {
        let x = px(b);
        let c = x.c.len();
        let (mut bp, mut tr) = (nans(c), nans(c));
        for i in 1..c {
            let lo = x.l[i].min(x.c[i - 1]);
            bp[i] = x.c[i] - lo;
            tr[i] = x.h[i].max(x.c[i - 1]) - lo;
        }
        let avg = |l: usize| div(&sum(&bp, l), &sum(&tr, l));
        let (a, m, s) = (avg(n(p[0])), avg(n(p[1])), avg(n(p[2])));
        lv(vec![line("UO", (0..c).map(|i| 100.0 * (4.0 * a[i] + 2.0 * m[i] + s[i]) / 7.0).collect())], &[30.0, 70.0])
    }),
    ind!("ao", "Awesome Oscillator", MO, false, [("Fast", 5.0), ("Slow", 34.0)], |b, p| {
        let m = hl2(&px(b));
        lv(vec![hist("AO", sub(&sma(&m, n(p[0])), &sma(&m, n(p[1]))))], &[0.0])
    }),
    ind!("ac", "Accelerator Oscillator", MO, false, [], |b, _| {
        let m = hl2(&px(b));
        let ao = sub(&sma(&m, 5), &sma(&m, 34));
        lv(vec![hist("AC", sub(&ao, &sma(&ao, 5)))], &[0.0])
    }),
    ind!("gator", "Gator Oscillator", MO, false, [], |b, _| {
        let m = hl2(&px(b));
        let jaw = shift(&rma(&m, 13), 8);
        let teeth = shift(&rma(&m, 8), 5);
        let lips = shift(&rma(&m, 5), 3);
        out(vec![hist("Upper", zip(&jaw, &teeth, |a, z| (a - z).abs())), hist("Lower", zip(&teeth, &lips, |a, z| -(a - z).abs()))])
    }),
    ind!("dpo", "Detrended Price Oscillator", MO, false, [("Length", 21.0)], |b, p| {
        let c = px(b).c;
        let l = n(p[0]);
        lv(vec![line("DPO", sub(&c, &shift(&sma(&c, l), l / 2 + 1)))], &[0.0])
    }),
    ind!("kst", "Know Sure Thing", MO, false, [("Signal", 9.0)], |b, p| {
        let c = px(b).c;
        let part = |r: usize, s: usize| sma(&roc_of(&c, r), s);
        let (a, bb, cc, d) = (part(10, 10), part(15, 10), part(20, 10), part(30, 15));
        let k: S = (0..c.len()).map(|i| a[i] + 2.0 * bb[i] + 3.0 * cc[i] + 4.0 * d[i]).collect();
        let s = sma(&k, n(p[0]));
        lv(vec![line("KST", k), line("Signal", s)], &[0.0])
    }),
    ind!("coppock", "Coppock Curve", MO, false, [("WMA", 10.0), ("Long RoC", 14.0), ("Short RoC", 11.0)], |b, p| {
        let c = px(b).c;
        lv(vec![line("Coppock", wma(&add(&roc_of(&c, n(p[1])), &roc_of(&c, n(p[2]))), n(p[0])))], &[0.0])
    }),
    ind!("fisher", "Fisher Transform", MO, false, [("Length", 9.0)], |b, p| {
        let (f, t) = fisher_of(&px(b), n(p[0]));
        lv(vec![line("Fisher", f), line("Trigger", t)], &[-1.5, 0.0, 1.5])
    }),
    ind!("rvgi", "Relative Vigor Index", MO, false, [("Length", 10.0)], |b, p| {
        let x = px(b);
        let sw = |v: &S| (0..v.len()).map(|i| if i < 3 { NAN } else { (v[i] + 2.0 * v[i - 1] + 2.0 * v[i - 2] + v[i - 3]) / 6.0 }).collect::<S>();
        let l = n(p[0]);
        let r = div(&sum(&sw(&sub(&x.c, &x.o)), l), &sum(&sw(&sub(&x.h, &x.l)), l));
        let s = sw(&r);
        lv(vec![line("RVGI", r), line("Signal", s)], &[0.0])
    }),
    ind!("connors", "Connors RSI", MO, false, [("RSI", 3.0), ("Streak", 2.0), ("Rank", 100.0)], |b, p| {
        let c = px(b).c;
        let mut streak = vec![0.0; c.len()];
        for i in 1..c.len() {
            streak[i] = if c[i] > c[i - 1] {
                if streak[i - 1] > 0.0 { streak[i - 1] + 1.0 } else { 1.0 }
            } else if c[i] < c[i - 1] {
                if streak[i - 1] < 0.0 { streak[i - 1] - 1.0 } else { -1.0 }
            } else {
                0.0
            };
        }
        let r1 = roc_of(&c, 1);
        let rank = roll(&r1, n(p[2]) + 1, |w| {
            let last = w[w.len() - 1];
            100.0 * w[..w.len() - 1].iter().filter(|v| **v < last).count() as f64 / (w.len() - 1) as f64
        });
        let (a, s) = (rsi(&c, n(p[0])), rsi(&streak, n(p[1])));
        lv(vec![line("CRSI", (0..c.len()).map(|i| (a[i] + s[i] + rank[i]) / 3.0).collect())], &[10.0, 90.0])
    }),
    ind!("stc", "Schaff Trend Cycle", MO, false, [("Length", 10.0), ("Fast", 23.0), ("Slow", 50.0)], |b, p| {
        lv(vec![line("STC", schaff(&px(b).c, n(p[0]), n(p[1]), n(p[2])))], &[25.0, 75.0])
    }),
    ind!("qqe", "QQE", MO, false, [("RSI", 14.0), ("Smoothing", 5.0), ("Factor", 4.236)], |b, p| {
        let r = ema(&rsi(&px(b).c, n(p[0])), n(p[1]));
        let wilders = n(p[0]) * 2 - 1;
        let dar = map(&ema(&ema(&map(&change(&r, 1), f64::abs), wilders), wilders), |v| v * p[2]);
        let mut t = nans(r.len());
        let (mut lo, mut hi, mut up, mut prev) = (0.0, 0.0, true, NAN);
        for i in 0..r.len() {
            if !dar[i].is_finite() {
                prev = r[i];
                continue;
            }
            let (nl, nh) = (r[i] - dar[i], r[i] + dar[i]);
            let new_lo = if prev > lo && r[i] > lo { nl.max(lo) } else { nl };
            let new_hi = if prev < hi && r[i] < hi { nh.min(hi) } else { nh };
            if r[i] > hi {
                up = true;
            } else if r[i] < lo {
                up = false;
            }
            lo = new_lo;
            hi = new_hi;
            t[i] = if up { lo } else { hi };
            prev = r[i];
        }
        lv(vec![line("RSI MA", r), line("Trail", t)], &[50.0])
    }),
    ind!("wavetrend", "WaveTrend", MO, false, [("Channel", 10.0), ("Average", 21.0)], |b, p| {
        let t = hlc3(&px(b));
        let l = n(p[0]);
        let esa = ema(&t, l);
        let d = ema(&zip(&t, &esa, |a, z| (a - z).abs()), l);
        let ci: S = (0..t.len()).map(|i| if d[i] == 0.0 { 0.0 } else { (t[i] - esa[i]) / (0.015 * d[i]) }).collect();
        let w1 = ema(&ci, n(p[1]));
        let w2 = sma(&w1, 4);
        lv(vec![line("WT1", w1), line("WT2", w2)], &[-60.0, 0.0, 60.0])
    }),
    ind!("squeeze", "Squeeze Momentum", MO, false, [("Length", 20.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]);
        let mid = zip(&highest(&x.h, l), &lowest(&x.l, l), |a, z| (a + z) / 2.0);
        let s = sma(&x.c, l);
        let src: S = (0..x.c.len()).map(|i| x.c[i] - (mid[i] + s[i]) / 2.0).collect();
        let m = linreg(&src, l, 0.0);
        let sd = stdev(&x.c, l);
        let kr = sma(&tr_of(&x.h, &x.l, &x.c), l);
        let on = (0..x.c.len()).map(|i| if 2.0 * sd[i] < 1.5 * kr[i] { 0.0 } else { NAN }).collect();
        out(vec![hist("Momentum", m), marks("Squeeze on", on)])
    }),
    ind!("elder_ray", "Elder Ray (Bull / Bear)", MO, false, [("Length", 13.0)], |b, p| {
        let x = px(b);
        let e = ema(&x.c, n(p[0]));
        lv(vec![hist("Bull", sub(&x.h, &e)), hist("Bear", sub(&x.l, &e))], &[0.0])
    }),
    ind!("bop", "Balance of Power", MO, false, [], |b, _| {
        lv(vec![line("BOP", b.iter().map(|x| if x.h == x.l { 0.0 } else { (x.c - x.o) / (x.h - x.l) }).collect())], &[0.0])
    }),
    ind!("psy", "Psychological Line", MO, false, [("Length", 12.0)], |b, p| {
        let d = change(&px(b).c, 1);
        let up = map(&d, |v| if v.is_nan() { NAN } else if v > 0.0 { 100.0 } else { 0.0 });
        lv(vec![line("PSY", sma(&up, n(p[0])))], &[25.0, 75.0])
    }),
    ind!("bias", "Bias (distance from SMA %)", MO, false, [("Length", 20.0)], |b, p| {
        let c = px(b).c;
        lv(vec![line("BIAS", pct(&c, &sma(&c, n(p[0]))))], &[0.0])
    }),
    ind!("imi", "Intraday Momentum Index", MO, false, [("Length", 14.0)], |b, p| {
        let l = n(p[0]);
        let up = sum(&b.iter().map(|x| (x.c - x.o).max(0.0)).collect::<S>(), l);
        let dn = sum(&b.iter().map(|x| (x.o - x.c).max(0.0)).collect::<S>(), l);
        lv(vec![line("IMI", zip(&up, &dn, |u, d| if u + d == 0.0 { 50.0 } else { 100.0 * u / (u + d) }))], &[30.0, 70.0])
    }),
    ind!("demarker", "DeMarker", MO, false, [("Length", 14.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]);
        let up = map(&change(&x.h, 1), |v| if v.is_nan() { NAN } else { v.max(0.0) });
        let dn = map(&change(&x.l, 1), |v| if v.is_nan() { NAN } else { (-v).max(0.0) });
        let (u, d) = (sma(&up, l), sma(&dn, l));
        lv(vec![line("DeM", zip(&u, &d, |u, d| if u + d == 0.0 { 0.5 } else { u / (u + d) }))], &[0.3, 0.7])
    }),
    // ---- volatility ----
    ind!("bb", "Bollinger Bands", VT, true, [("Length", 20.0), ("StdDev", 2.0)], |b, p| {
        let c = px(b).c;
        bands(sma(&c, n(p[0])), stdev(&c, n(p[0])), p[1])
    }),
    ind!("bbpct", "Bollinger %B", VT, false, [("Length", 20.0), ("StdDev", 2.0)], |b, p| {
        let c = px(b).c;
        let (m, d) = (sma(&c, n(p[0])), stdev(&c, n(p[0])));
        let v = (0..c.len()).map(|i| if d[i] == 0.0 { 0.5 } else { (c[i] - m[i] + p[1] * d[i]) / (2.0 * p[1] * d[i]) }).collect();
        lv(vec![line("%B", v)], &[0.0, 0.5, 1.0])
    }),
    ind!("bbw", "Bollinger Band Width", VT, false, [("Length", 20.0), ("StdDev", 2.0)], |b, p| {
        let c = px(b).c;
        let (m, d) = (sma(&c, n(p[0])), stdev(&c, n(p[0])));
        one("BBW", zip(&d, &m, |d, m| 2.0 * p[1] * d / m))
    }),
    ind!("keltner", "Keltner Channels", VT, true, [("Length", 20.0), ("Multiplier", 2.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]);
        bands(ema(&x.c, l), atr_of(&x, l), p[1])
    }),
    ind!("donchian", "Donchian Channels", VT, true, [("Length", 20.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]);
        let (h, lo) = (highest(&x.h, l), lowest(&x.l, l));
        let mid = zip(&h, &lo, |a, z| (a + z) / 2.0);
        out(vec![line("Upper", h), line("Basis", mid), line("Lower", lo)])
    }),
    ind!("price_channel", "Price Channel (previous bars)", VT, true, [("Length", 20.0)], |b, p| {
        let x = px(b);
        out(vec![line("Upper", shift(&highest(&x.h, n(p[0])), 1)), line("Lower", shift(&lowest(&x.l, n(p[0])), 1))])
    }),
    ind!("envelope", "Moving Average Envelope", VT, true, [("Length", 20.0), ("Percent", 2.5)], |b, p| {
        let m = sma(&px(b).c, n(p[0]));
        let k = p[1] / 100.0;
        out(vec![line("Upper", map(&m, |v| v * (1.0 + k))), line("Basis", m.clone()), line("Lower", map(&m, |v| v * (1.0 - k)))])
    }),
    ind!("starc", "STARC Bands", VT, true, [("Length", 6.0), ("Multiplier", 2.0)], |b, p| {
        let x = px(b);
        bands(sma(&x.c, n(p[0])), atr_of(&x, 15), p[1])
    }),
    ind!("linreg_channel", "Linear Regression Channel", VT, true, [("Length", 100.0), ("StdDev", 2.0)], |b, p| {
        let c = px(b).c;
        let l = n(p[0]).min(c.len().max(1));
        let (mut u, mut m, mut d) = (nans(c.len()), nans(c.len()), nans(c.len()));
        if c.len() >= l && l > 1 {
            let w = &c[c.len() - l..];
            let (slope, at) = linfit(w);
            let res = (w.iter().enumerate().map(|(i, v)| (v - at - slope * i as f64).powi(2)).sum::<f64>() / l as f64).sqrt();
            for i in 0..l {
                let y = at + slope * i as f64;
                let j = c.len() - l + i;
                m[j] = y;
                u[j] = y + p[1] * res;
                d[j] = y - p[1] * res;
            }
        }
        out(vec![line("Upper", u), line("Regression", m), line("Lower", d)])
    }),
    ind!("se_bands", "Standard Error Bands", VT, true, [("Length", 21.0), ("Multiplier", 2.0)], |b, p| {
        let c = px(b).c;
        let l = n(p[0]).max(3);
        let err = roll(&c, l, |w| {
            let (m, at) = linfit(w);
            (w.iter().enumerate().map(|(i, v)| (v - at - m * i as f64).powi(2)).sum::<f64>() / (w.len() - 2) as f64).sqrt()
        });
        bands(linreg(&c, l, 0.0), err, p[1])
    }),
    ind!("atr", "Average True Range", VT, false, [("Length", 14.0)], |b, p| one("ATR", atr_of(&px(b), n(p[0])))),
    ind!("natr", "Normalized ATR", VT, false, [("Length", 14.0)], |b, p| {
        let x = px(b);
        one("NATR", zip(&atr_of(&x, n(p[0])), &x.c, |a, c| 100.0 * a / c))
    }),
    ind!("trange", "True Range", VT, false, [], |b, _| {
        let x = px(b);
        one("TR", tr_of(&x.h, &x.l, &x.c))
    }),
    ind!("stdev", "Standard Deviation", VT, false, [("Length", 20.0)], |b, p| one("StdDev", stdev(&px(b).c, n(p[0])))),
    ind!("variance", "Variance", VT, false, [("Length", 20.0)], |b, p| one("Var", map(&stdev(&px(b).c, n(p[0])), |v| v * v))),
    ind!("hv", "Historical Volatility", VT, false, [("Length", 10.0)], |b, p| {
        let c = px(b).c;
        let r = map(&div(&c, &shift(&c, 1)), f64::ln);
        let mut r = r;
        if let Some(f) = r.first_mut() {
            *f = NAN;
        }
        one("HV %", map(&stdev(&r, n(p[0])), |v| v * 100.0 * 365f64.sqrt()))
    }),
    ind!("rvi", "Relative Volatility Index", VT, false, [("Length", 10.0), ("Smoothing", 14.0)], |b, p| {
        let c = px(b).c;
        let sd = stdev(&c, n(p[0]));
        let d = change(&c, 1);
        let up = ema(&zip(&d, &sd, |d, s| if d.is_nan() || s.is_nan() { NAN } else if d > 0.0 { s } else { 0.0 }), n(p[1]));
        let dn = ema(&zip(&d, &sd, |d, s| if d.is_nan() || s.is_nan() { NAN } else if d <= 0.0 { s } else { 0.0 }), n(p[1]));
        lv(vec![line("RVI", zip(&up, &dn, |u, d| if u + d == 0.0 { 50.0 } else { 100.0 * u / (u + d) }))], &[20.0, 80.0])
    }),
    ind!("chaikin_vol", "Chaikin Volatility", VT, false, [("Length", 10.0)], |b, p| {
        let x = px(b);
        let e = ema(&sub(&x.h, &x.l), n(p[0]));
        lv(vec![line("CV", roc_of(&e, n(p[0])))], &[0.0])
    }),
    ind!("ulcer", "Ulcer Index", VT, false, [("Length", 14.0)], |b, p| {
        let c = px(b).c;
        let l = n(p[0]);
        let d = pct(&c, &highest(&c, l));
        one("Ulcer", map(&sma(&map(&d, |v| v * v), l), f64::sqrt))
    }),
    ind!("adr", "Average Range", VT, false, [("Length", 14.0)], |b, p| {
        let x = px(b);
        one("Range", sma(&sub(&x.h, &x.l), n(p[0])))
    }),
    ind!("vixfix", "Williams Vix Fix", VT, false, [("Length", 22.0)], |b, p| {
        let x = px(b);
        let h = highest(&x.c, n(p[0]));
        out(vec![hist("VixFix", zip(&h, &x.l, |h, l| 100.0 * (h - l) / h))])
    }),
    // ---- volume ----
    ind!("volume", "Volume", VO, false, [("MA", 20.0)], |b, p| {
        let v = px(b).v;
        let m = sma(&v, n(p[0]));
        out(vec![hist("Volume", v), line("MA", m)])
    }),
    ind!("rvol", "Relative Volume", VO, false, [("Length", 20.0)], |b, p| {
        let v = px(b).v;
        lv(vec![hist("RVOL", div(&v, &sma(&v, n(p[0]))))], &[1.0])
    }),
    ind!("net_volume", "Net Volume", VO, false, [], |b, _| out(vec![hist("Net", signed_volume(&px(b)))])),
    ind!("obv", "On Balance Volume", VO, false, [], |b, _| one("OBV", cum(&signed_volume(&px(b))))),
    ind!("ad", "Accumulation / Distribution", VO, false, [], |b, _| one("A/D", cum(&mfv(&px(b))))),
    ind!("adosc", "Chaikin Oscillator", VO, false, [("Fast", 3.0), ("Slow", 10.0)], |b, p| {
        let ad = cum(&mfv(&px(b)));
        lv(vec![line("Osc", sub(&ema(&ad, n(p[0])), &ema(&ad, n(p[1]))))], &[0.0])
    }),
    ind!("cmf", "Chaikin Money Flow", VO, false, [("Length", 20.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]);
        lv(vec![line("CMF", div(&sum(&mfv(&x), l), &sum(&x.v, l)))], &[0.0])
    }),
    ind!("mfi", "Money Flow Index", VO, false, [("Length", 14.0)], |b, p| {
        let x = px(b);
        let t = hlc3(&x);
        let d = change(&t, 1);
        let l = n(p[0]);
        let flow = |pos: bool| sum(&(0..t.len()).map(|i| if d[i].is_nan() { NAN } else if (d[i] > 0.0) == pos && d[i] != 0.0 { t[i] * x.v[i] } else { 0.0 }).collect::<S>(), l);
        lv(vec![line("MFI", zip(&flow(true), &flow(false), |u, d| if u + d == 0.0 { 50.0 } else { 100.0 * u / (u + d) }))], &[20.0, 80.0])
    }),
    ind!("pvt", "Price Volume Trend", VO, false, [], |b, _| {
        let x = px(b);
        one("PVT", cum(&zip(&roc_of(&x.c, 1), &x.v, |r, v| r / 100.0 * v)))
    }),
    ind!("nvi", "Negative Volume Index", VO, false, [("Signal", 255.0)], |b, p| volume_index(b, n(p[0]), false)),
    ind!("pvi", "Positive Volume Index", VO, false, [("Signal", 255.0)], |b, p| volume_index(b, n(p[0]), true)),
    ind!("pvo", "Percentage Volume Oscillator", VO, false, [("Fast", 12.0), ("Slow", 26.0)], |b, p| {
        let v = px(b).v;
        lv(vec![line("PVO", pct(&ema(&v, n(p[0])), &ema(&v, n(p[1]))))], &[0.0])
    }),
    ind!("force", "Elder Force Index", VO, false, [("Length", 13.0)], |b, p| {
        let x = px(b);
        lv(vec![line("EFI", ema(&zip(&change(&x.c, 1), &x.v, |d, v| d * v), n(p[0])))], &[0.0])
    }),
    ind!("eom", "Ease of Movement", VO, false, [("Length", 14.0)], |b, p| {
        let x = px(b);
        let m = change(&hl2(&x), 1);
        let v = (0..x.c.len()).map(|i| if x.v[i] == 0.0 { 0.0 } else { m[i] * (x.h[i] - x.l[i]) / x.v[i] * 10000.0 }).collect::<S>();
        lv(vec![line("EOM", sma(&v, n(p[0])))], &[0.0])
    }),
    ind!("klinger", "Klinger Oscillator", VO, false, [("Fast", 34.0), ("Slow", 55.0), ("Signal", 13.0)], |b, p| {
        let x = px(b);
        let sv = zip(&change(&hlc3(&x), 1), &x.v, |d, v| if d >= 0.0 { v } else if d < 0.0 { -v } else { NAN });
        let k = sub(&ema(&sv, n(p[0])), &ema(&sv, n(p[1])));
        let s = ema(&k, n(p[2]));
        lv(vec![line("KVO", k), line("Signal", s)], &[0.0])
    }),
    ind!("vosc", "Volume Oscillator", VO, false, [("Fast", 5.0), ("Slow", 10.0)], |b, p| {
        let v = px(b).v;
        lv(vec![hist("VO %", pct(&sma(&v, n(p[0])), &sma(&v, n(p[1]))))], &[0.0])
    }),
    ind!("vroc", "Volume Rate of Change", VO, false, [("Length", 14.0)], |b, p| lv(vec![line("VROC", roc_of(&px(b).v, n(p[0])))], &[0.0])),
    ind!("delta", "Cumulative Volume Delta (estimate)", VO, false, [], |b, _| {
        let d: S = b.iter().map(|x| if x.h == x.l { 0.0 } else { x.v * ((x.c - x.l) - (x.h - x.c)) / (x.h - x.l) }).collect();
        lv(vec![line("CVD", cum(&d))], &[0.0])
    }),
    // ---- statistics ----
    ind!("zscore", "Z-Score", SS, false, [("Length", 20.0)], |b, p| {
        let c = px(b).c;
        let (m, d) = (sma(&c, n(p[0])), stdev(&c, n(p[0])));
        lv(vec![line("Z", (0..c.len()).map(|i| if d[i] == 0.0 { 0.0 } else { (c[i] - m[i]) / d[i] }).collect())], &[-2.0, 0.0, 2.0])
    }),
    ind!("er", "Efficiency Ratio", SS, false, [("Length", 10.0)], |b, p| one("ER", efficiency(&px(b).c, n(p[0])))),
    ind!("correl", "Correlation (close vs volume)", SS, false, [("Length", 20.0)], |b, p| {
        let x = px(b);
        let l = n(p[0]);
        let (ma, mb) = (sma(&x.c, l), sma(&x.v, l));
        let cov = sub(&sma(&zip(&x.c, &x.v, |a, z| a * z), l), &zip(&ma, &mb, |a, z| a * z));
        let sd = zip(&stdev(&x.c, l), &stdev(&x.v, l), |a, z| a * z);
        lv(vec![line("r", div(&cov, &sd))], &[-1.0, 0.0, 1.0])
    }),
    ind!("percentrank", "Percent Rank", SS, false, [("Length", 100.0)], |b, p| {
        lv(vec![line("Rank", roll(&px(b).c, n(p[0]) + 1, |w| {
            let last = w[w.len() - 1];
            100.0 * w[..w.len() - 1].iter().filter(|v| **v <= last).count() as f64 / (w.len() - 1) as f64
        }))], &[20.0, 80.0])
    }),
    // ---- market structure ----
    // As on the owner's TradingView: internal and swing blocks, 5 of each; filter 1 ATR,
    // 2 cumulative mean range; mitigation 1 High/Low, 2 Close.
    ind!("orderblocks", "Order Blocks", ST, true, [("Internal length", 5.0), ("Internal order blocks", 5.0), ("Swing order blocks", 5.0), ("Swing length", 50.0), ("Order block filter", 1.0), ("Order block mitigation", 1.0)], |b, p| {
        let o = super::smc_rules::Options { internal_len: n(p[0]), swing_len: n(p[3]), atr_filter: p[4] < 1.5, close_mitigation: p[5] >= 1.5, ..Default::default() };
        structure::order_blocks_with(b, &o, n(p[1]), n(p[2]))
    }),
    // Extend: bars past the third candle (the owner's 5000 runs to the right edge).
    ind!("fvg", "Fair Value Gaps", ST, true, [("Show", 250.0), ("Extend FVG", 5000.0), ("Auto threshold", 1.0)], |b, p| structure::fair_value_gaps_with(b, n(p[0]), n(p[1]), p[2] < 1.5)),
    Indicator { id: "smc", name: "Smart Money Concept", category: ST, overlay: true, params: &SMC_PARAMS, calc: |b, p| super::smc_output(b, None, p) },
    ind!("bos", "Break of Structure", ST, true, [("Internal", 5.0), ("Swing", 50.0)], |b, p| structure::break_of_structure(b, n(p[0]), n(p.get(1).copied().unwrap_or(50.0)))),
    // 1 Auto, 2 day, 3 week, 4 month, 5 year; anything else (an old layout's swing length) is Auto.
    // Timeframe: 1 Auto, 2 Daily, 3 Weekly, 4 Monthly, 5 Yearly, 6 1H, 7 4H (see
    // `structure::PIVOT_LOCKS`). The chart swaps in the locked timeframe's own candles where it
    // has them (`pivots_locked`); here the chart's candles are grouped instead.
    ind!("sr", "Support / Resistance (Pivot Points)", ST, true, [("Timeframe", 2.0), ("Pivots back", 15.0), ("Levels", 3.0), ("Rounding", 1.0)], |b, p| {
        let every = match n(p[0]) { k @ 2..=7 => k - 1, _ => 0 };
        // Rounding: 1 to cents like a hand-kept sheet, 2 none (TradingView).
        structure::pivots_chart(b, every, n(p[1]), n(p[2]), p[3] < 1.5)
    }),
    ind!("msb_ob", "Market Structure Break & Order Block", ST, true, [("ZigZag length", 9.0), ("Fib factor", 0.33), ("Show zigzag", 1.0), ("Delete old / broken boxes", 1.0)], |b, p| msb_output_with(b, n(p[0]), p[1], p[2] < 1.5, p[3] < 1.5)),
    ind!("swings", "Swing Highs / Lows", ST, true, [("Swing", 5.0)], |b, p| structure::swings(b, n(p[0]))),
    ind!("fractals", "Williams Fractals", ST, true, [], |b, _| structure::swings(b, 2)),
    ind!("zigzag", "Zig Zag", ST, true, [("Deviation %", 1.0)], |b, p| structure::zigzag(b, p[0])),
    ind!("autofib", "Auto Fibonacci Retracement", ST, true, [("Deviation", 3.0), ("Depth", 10.0)], |b, p| structure::auto_fib(b, p[0].min(50.0), n(p.get(1).copied().unwrap_or(10.0)))),
    ind!("autofib_ext", "Auto Fibonacci Extension", ST, true, [("Deviation", 3.0), ("Depth", 10.0)], |b, p| structure::auto_fib_extension(b, p[0].min(50.0), n(p[1]))),
    ind!("pivots", "Pivot Points (standard)", ST, true, [], |b, _| structure::pivots(b, structure::Pivot::Standard)),
    ind!("pivots_fib", "Pivot Points (Fibonacci)", ST, true, [], |b, _| structure::pivots(b, structure::Pivot::Fibonacci)),
    ind!("pivots_cam", "Pivot Points (Camarilla)", ST, true, [], |b, _| structure::pivots(b, structure::Pivot::Camarilla)),
    ind!("pivots_woodie", "Pivot Points (Woodie)", ST, true, [], |b, _| structure::pivots(b, structure::Pivot::Woodie)),
    ind!("pivots_dm", "Pivot Points (DeMark)", ST, true, [], |b, _| structure::pivots(b, structure::Pivot::DeMark)),
    ind!("sinwma", "Sine Weighted Moving Average", MA, true, [("Length", 14.0)], |b, p| extra::sinwma(b, n(p[0]))),
    ind!("swma", "Symmetric Weighted Moving Average", MA, true, [("Length", 10.0)], |b, p| extra::swma(b, n(p[0]))),
    ind!("pwma", "Pascal Weighted Moving Average", MA, true, [("Length", 10.0)], |b, p| extra::pwma(b, n(p[0]))),
    ind!("fwma", "Fibonacci Weighted Moving Average", MA, true, [("Length", 10.0)], |b, p| extra::fwma(b, n(p[0]))),
    ind!("ssf", "Super Smoother (Ehlers)", MA, true, [("Length", 10.0)], |b, p| extra::ssf(b, n(p[0]))),
    ind!("jma", "Jurik Moving Average", MA, true, [("Length", 7.0), ("Phase", 0.0)], |b, p| extra::jma(b, n(p[0]), p[1])),
    ind!("mama", "MESA Adaptive Moving Average", MA, true, [("Fast limit", 0.5), ("Slow limit", 0.05)], |b, p| extra::mama(b, p[0], p[1])),
    ind!("ht_trendline", "Hilbert Instantaneous Trendline", TR, true, [], |b, _| extra::ht_trendline(b)),
    ind!("ht_trendmode", "Hilbert Trend or Cycle Mode", TR, false, [], |b, _| extra::ht_trendmode(b)),
    ind!("ttm_trend", "TTM Trend", TR, false, [("Length", 6.0)], |b, p| extra::ttm_trend(b, n(p[0]))),
    ind!("avwap", "Anchored VWAP (calendar)", TR, true, [("Months", 1.0)], |b, p| extra::avwap(b, n(p[0]))),
    ind!("kdj", "KDJ", MO, false, [("Length", 9.0), ("Smoothing", 3.0)], |b, p| extra::kdj(b, n(p[0]), n(p[1]))),
    ind!("pgo", "Pretty Good Oscillator", MO, false, [("Length", 14.0)], |b, p| extra::pgo(b, n(p[0]))),
    ind!("cg", "Center of Gravity", MO, false, [("Length", 10.0)], |b, p| extra::cg(b, n(p[0]))),
    ind!("inertia", "Inertia", MO, false, [("Length", 20.0), ("RVI length", 14.0)], |b, p| {
        let c = px(b).c;
        let len = n(p[1]);
        let sd = map(&stdev(&c, len), |v| v * (len as f64 / (len.max(2) - 1) as f64).sqrt());
        let d = change(&c, 1);
        let up = ema(&zip(&d, &sd, |d, s| if d.is_nan() || s.is_nan() { NAN } else if d > 0.0 { s } else { 0.0 }), len);
        let dn = ema(&zip(&d, &sd, |d, s| if d.is_nan() || s.is_nan() { NAN } else if d < 0.0 { s } else { 0.0 }), len);
        let rvi = zip(&up, &dn, |u, d| if u + d == 0.0 { 50.0 } else { 100.0 * u / (u + d) });
        lv(vec![line("Inertia", linreg(&rvi, n(p[0]), 0.0))], &[50.0])
    }),
    ind!("cfo", "Forecast Oscillator", MO, false, [("Length", 9.0)], |b, p| extra::cfo(b, n(p[0]))),
    ind!("cti", "Correlation Trend Indicator", MO, false, [("Length", 12.0)], |b, p| extra::cti(b, n(p[0]))),
    ind!("brar", "BRAR", MO, false, [("Length", 26.0)], |b, p| extra::brar(b, n(p[0]))),
    ind!("qstick", "Qstick", MO, false, [("Length", 10.0)], |b, p| extra::qstick(b, n(p[0]))),
    ind!("rsx", "Jurik RSX", MO, false, [("Length", 14.0)], |b, p| extra::rsx(b, n(p[0]))),
    ind!("accbands", "Acceleration Bands", VT, true, [("Length", 20.0), ("Multiplier", 4.0)], |b, p| extra::accbands(b, n(p[0]), p[1])),
    ind!("thermo", "Elder Thermometer", VT, false, [("Length", 20.0)], |b, p| extra::thermo(b, n(p[0]))),
    ind!("pdist", "Price Distance", VT, false, [], |b, _| extra::pdist(b)),
    ind!("pvol", "Price Volume", VO, false, [], |b, _| extra::pvol(b)),
    ind!("pvr", "Price Volume Rank", VO, false, [], |b, _| extra::pvr(b)),
    ind!("aobv", "Archer On Balance Volume", VO, false, [("Fast", 4.0), ("Slow", 12.0)], |b, p| extra::aobv(b, n(p[0]), n(p[1]))),
    ind!("ht_dcperiod", "Hilbert Dominant Cycle Period", SS, false, [], |b, _| extra::ht_dcperiod(b)),
    ind!("ht_dcphase", "Hilbert Dominant Cycle Phase", SS, false, [], |b, _| extra::ht_dcphase(b)),
    ind!("ht_sine", "Hilbert Sine Wave", SS, false, [], |b, _| extra::ht_sine(b)),
    ind!("ht_phasor", "Hilbert Phasor", SS, false, [], |b, _| extra::ht_phasor(b)),
    ind!("kurtosis", "Kurtosis", SS, false, [("Length", 30.0)], |b, p| extra::kurtosis(b, n(p[0]))),
    ind!("skew", "Skew", SS, false, [("Length", 30.0)], |b, p| extra::skew(b, n(p[0]))),
    ind!("mad", "Mean Absolute Deviation", SS, false, [("Length", 30.0)], |b, p| extra::mad(b, n(p[0]))),
    ind!("rolling_median", "Rolling Median", SS, true, [("Length", 30.0)], |b, p| extra::quantile(b, n(p[0]), 0.5, "Median")),
    ind!("quantile", "Rolling Quantile", SS, true, [("Length", 30.0), ("Quantile", 0.75)], |b, p| extra::quantile(b, n(p[0]), p[1], "Quantile")),
    ind!("entropy", "Entropy", SS, false, [("Length", 10.0)], |b, p| extra::entropy(b, n(p[0]))),
    ind!("log_return", "Log Return", SS, false, [("Length", 1.0)], |b, p| extra::log_return(b, n(p[0]))),
    ind!("pct_return", "Percent Return", SS, false, [("Length", 1.0)], |b, p| extra::percent_return(b, n(p[0]))),
    ind!("drawdown", "Drawdown", SS, false, [], |b, _| extra::drawdown(b)),
];

fn volume_index(b: &[Bar], signal: usize, rising: bool) -> Output {
    let x = px(b);
    let r = roc_of(&x.c, 1);
    let mut v = 1000.0;
    let idx: S = (0..x.c.len())
        .map(|i| {
            if i > 0 && x.v[i] != x.v[i - 1] && (x.v[i] > x.v[i - 1]) == rising {
                v *= 1.0 + r[i] / 100.0;
            }
            v
        })
        .collect();
    let s = ema(&idx, signal);
    out(vec![line("Index", idx), line("Signal", s)])
}
