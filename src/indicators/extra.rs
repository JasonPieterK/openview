//! Indicators matched to TA-Lib and pandas-ta-classic (see tests/compare.py).

use super::math::*;
use super::{Output, Plot, Style};
use crate::core::Bar;
use chrono::Datelike;
use std::f64::consts::PI;

fn col(b: &[Bar], f: impl Fn(&Bar) -> f64) -> S {
    b.iter().map(f).collect()
}
fn close(b: &[Bar]) -> S {
    col(b, |x| x.c)
}
fn plot(name: &'static str, values: S, style: Style) -> Plot {
    Plot { name, values, style }
}
fn lines(plots: Vec<(&'static str, S)>, levels: &[f64]) -> Output {
    Output { plots: plots.into_iter().map(|(n, v)| plot(n, v, Style::Line)).collect(), levels: levels.to_vec(), ..Default::default() }
}
fn single(name: &'static str, v: S) -> Output {
    lines(vec![(name, v)], &[])
}
fn hist(name: &'static str, v: S) -> Output {
    Output { plots: vec![plot(name, v, Style::Histogram)], ..Default::default() }
}

// Moving averages.

fn weighted(x: &[f64], w: &[f64]) -> S {
    let total: f64 = w.iter().sum();
    roll(x, w.len(), |win| win.iter().zip(w).map(|(v, k)| v * k).sum::<f64>() / total)
}
pub fn sinwma(b: &[Bar], len: usize) -> Output {
    let w: Vec<f64> = (1..=len).map(|i| (i as f64 * PI / (len as f64 + 1.0)).sin()).collect();
    single("SINWMA", weighted(&close(b), &w))
}
pub fn swma(b: &[Bar], len: usize) -> Output {
    let w: Vec<f64> = (0..len).map(|i| (i + 1).min(len - i) as f64).collect();
    single("SWMA", weighted(&close(b), &w))
}
pub fn pwma(b: &[Bar], len: usize) -> Output {
    let mut w = vec![1.0];
    for k in 1..len {
        w.push(w[k - 1] * (len - k) as f64 / k as f64);
    }
    single("PWMA", weighted(&close(b), &w))
}
pub fn fwma(b: &[Bar], len: usize) -> Output {
    let (mut a, mut c, mut w) = (1.0, 1.0, Vec::new());
    for _ in 0..len {
        w.push(a);
        (a, c) = (c, a + c);
    }
    single("FWMA", weighted(&close(b), &w))
}
/// Ehlers' two-pole super smoother.
pub fn ssf(b: &[Bar], len: usize) -> Output {
    let c = close(b);
    let x = PI * 2f64.sqrt() / len as f64;
    let a0 = (-x).exp();
    let (a1, b1) = (-a0 * a0, 2.0 * a0 * x.cos());
    let c1 = 1.0 - a1 - b1;
    let mut o = c.clone();
    for i in 2..c.len() {
        o[i] = c1 * c[i] + b1 * o[i - 1] + a1 * o[i - 2];
    }
    single("SSF", o)
}
/// Jurik's moving average, as reverse engineered in pandas-ta.
pub fn jma(b: &[Bar], len: usize, phase: f64) -> Output {
    let c = close(b);
    let mut o = nans(c.len());
    if c.is_empty() {
        return single("JMA", o);
    }
    let half = 0.5 * (len as f64 - 1.0);
    let ratio = if phase < -100.0 { 0.5 } else if phase > 100.0 { 2.5 } else { 1.5 + phase * 0.01 };
    let length1 = ((half.sqrt().ln() / 2f64.ln()) + 2.0).max(0.0);
    let pow1 = (length1 - 2.0).max(0.5);
    let length2 = length1 * half.sqrt();
    let bet = length2 / (length2 + 1.0);
    let beta = 0.45 * (len as f64 - 1.0) / (0.45 * (len as f64 - 1.0) + 2.0);
    let (mut volty, mut vsum) = (vec![0.0; c.len()], vec![0.0; c.len()]);
    let (mut det0, mut det1) = (0.0, 0.0);
    let (mut ma1, mut up, mut lo, mut prev) = (c[0], c[0], c[0], c[0]);
    for i in 1..c.len() {
        let price = c[i];
        let (d1, d2) = (price - up, price - lo);
        volty[i] = if d1.abs() != d2.abs() { d1.abs().max(d2.abs()) } else { 0.0 };
        vsum[i] = vsum[i - 1] + (volty[i] - volty[i.saturating_sub(10)]) / 10.0;
        let past = &vsum[i.saturating_sub(65)..=i];
        let avg = past.iter().sum::<f64>() / past.len() as f64;
        let d = if avg == 0.0 { 0.0 } else { volty[i] / avg };
        let r = length1.powf(1.0 / pow1).min(d).max(1.0);
        let power = r.powf(pow1);
        let kv = bet.powf(power.sqrt());
        up = if d1 > 0.0 { price } else { price - kv * d1 };
        lo = if d2 < 0.0 { price } else { price - kv * d2 };
        let alpha = beta.powf(power);
        ma1 = (1.0 - alpha) * price + alpha * ma1;
        det0 = (price - ma1) * (1.0 - beta) + beta * det0;
        let ma2 = ma1 + ratio * det0;
        det1 = (ma2 - prev) * (1.0 - alpha) * (1.0 - alpha) + alpha * alpha * det1;
        prev += det1;
        o[i] = prev;
    }
    let warm = len.saturating_sub(1).min(o.len());
    o[..warm].fill(NAN);
    single("JMA", o)
}

// Ehlers' Hilbert transform family, step for step as in TA-Lib.

struct Ht {
    period: S,
    smooth_period: S,
    in_phase: S,
    quadrature: S,
    mama: S,
    fama: S,
    phase: S,
    trend: S,
    mode: S,
}

fn hilbert(x: &[f64], i: usize, adj: f64) -> f64 {
    let at = |k: usize| if i >= k { x[i - k] } else { 0.0 };
    (0.0962 * at(0) + 0.5769 * at(2) - 0.5769 * at(4) - 0.0962 * at(6)) * adj
}

fn ht(b: &[Bar], fast: f64, slow: f64) -> Ht {
    let price = close(b);
    let n = price.len();
    let zero = || vec![0.0; n];
    let (mut smooth, mut det, mut q1, mut i1) = (zero(), zero(), zero(), zero());
    let mut o = Ht { period: nans(n), smooth_period: nans(n), in_phase: nans(n), quadrature: nans(n), mama: nans(n), fama: nans(n), phase: nans(n), trend: nans(n), mode: nans(n) };
    let (mut i2, mut q2, mut re, mut im, mut period, mut smooth_period) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut prev_phase, mut mama, mut fama) = (0.0f64, 0.0, 0.0);
    let (mut dc_phase, mut sine, mut lead) = (0.0f64, 0.0, 0.0);
    let mut averages = [0.0f64; 3];
    let mut days = 0;
    for t in 6..n {
        smooth[t] = (4.0 * price[t] + 3.0 * price[t - 1] + 2.0 * price[t - 2] + price[t - 3]) / 10.0;
        let adj = 0.075 * period + 0.54;
        det[t] = hilbert(&smooth, t, adj);
        q1[t] = hilbert(&det, t, adj);
        i1[t] = det[t - 3];
        let ji = hilbert(&i1, t, adj);
        let jq = hilbert(&q1, t, adj);
        let (prev_i2, prev_q2) = (i2, q2);
        q2 = 0.2 * (q1[t] + ji) + 0.8 * q2;
        i2 = 0.2 * (i1[t] - jq) + 0.8 * i2;
        re = 0.2 * (i2 * prev_i2 + q2 * prev_q2) + 0.8 * re;
        im = 0.2 * (i2 * prev_q2 - q2 * prev_i2) + 0.8 * im;
        let last = period;
        if im != 0.0 && re != 0.0 {
            period = 360.0 / (im / re).atan().to_degrees();
        }
        period = period.min(1.5 * last).max(0.67 * last).clamp(6.0, 50.0);
        period = 0.2 * period + 0.8 * last;
        smooth_period = 0.33 * period + 0.67 * smooth_period;
        o.period[t] = period;
        o.smooth_period[t] = smooth_period;
        o.in_phase[t] = i1[t];
        o.quadrature[t] = q1[t];

        // MESA adaptive average.
        let angle = if i1[t] != 0.0 { (q1[t] / i1[t]).atan().to_degrees() } else { 0.0 };
        let delta = (prev_phase - angle).max(1.0);
        prev_phase = angle;
        let alpha = if delta > 1.0 { (fast / delta).max(slow) } else { fast };
        mama = alpha * price[t] + (1.0 - alpha) * mama;
        fama = 0.5 * alpha * mama + (1.0 - 0.5 * alpha) * fama;
        o.mama[t] = mama;
        o.fama[t] = fama;

        // Dominant cycle phase, trendline and trend or cycle mode.
        let len = (smooth_period + 0.5) as usize;
        let (mut real, mut imag) = (0.0, 0.0);
        for k in 0..len.min(t + 1) {
            let a = k as f64 * 2.0 * PI / len as f64;
            real += a.sin() * smooth[t - k];
            imag += a.cos() * smooth[t - k];
        }
        let prev_dc = dc_phase;
        if imag.abs() > 0.0 {
            dc_phase = (real / imag).atan().to_degrees();
        } else if real < 0.0 {
            dc_phase -= 90.0;
        } else if real > 0.0 {
            dc_phase += 90.0;
        }
        dc_phase += 90.0 + 360.0 / smooth_period;
        if imag < 0.0 {
            dc_phase += 180.0;
        }
        if dc_phase > 315.0 {
            dc_phase -= 360.0;
        }
        o.phase[t] = dc_phase;

        let window = &price[(t + 1).saturating_sub(len)..=t];
        let average = if window.is_empty() { 0.0 } else { window.iter().sum::<f64>() / window.len() as f64 };
        let trend = (4.0 * average + 3.0 * averages[0] + 2.0 * averages[1] + averages[2]) / 10.0;
        averages = [average, averages[0], averages[1]];
        o.trend[t] = trend;

        let (prev_sine, prev_lead) = (sine, lead);
        sine = dc_phase.to_radians().sin();
        lead = (dc_phase + 45.0).to_radians().sin();
        let mut mode = 1.0;
        if (sine > lead && prev_sine <= prev_lead) || (sine < lead && prev_sine >= prev_lead) {
            days = 0;
            mode = 0.0;
        }
        days += 1;
        if (days as f64) < 0.5 * smooth_period {
            mode = 0.0;
        }
        let turn = dc_phase - prev_dc;
        if smooth_period != 0.0 && turn > 0.67 * 360.0 / smooth_period && turn < 1.5 * 360.0 / smooth_period {
            mode = 0.0;
        }
        if trend != 0.0 && ((smooth[t] - trend) / trend).abs() >= 0.015 {
            mode = 1.0;
        }
        o.mode[t] = mode;
    }
    // The filters need this long to settle (TA-Lib's lookback).
    for v in [&mut o.period, &mut o.smooth_period, &mut o.in_phase, &mut o.quadrature, &mut o.mama, &mut o.fama, &mut o.phase, &mut o.trend, &mut o.mode] {
        let k = v.len().min(63);
        v[..k].fill(NAN);
    }
    o
}

pub fn mama(b: &[Bar], fast: f64, slow: f64) -> Output {
    let x = ht(b, fast, slow);
    single_pair("MAMA", x.mama, "FAMA", x.fama)
}
fn single_pair(a: &'static str, x: S, b: &'static str, y: S) -> Output {
    lines(vec![(a, x), (b, y)], &[])
}
pub fn ht_trendline(b: &[Bar]) -> Output {
    single("Trendline", ht(b, 0.5, 0.05).trend)
}
pub fn ht_trendmode(b: &[Bar]) -> Output {
    hist("Trend mode", ht(b, 0.5, 0.05).mode)
}
pub fn ht_dcperiod(b: &[Bar]) -> Output {
    single("Period", ht(b, 0.5, 0.05).smooth_period)
}
pub fn ht_dcphase(b: &[Bar]) -> Output {
    single("Phase", ht(b, 0.5, 0.05).phase)
}
pub fn ht_sine(b: &[Bar]) -> Output {
    let p = ht(b, 0.5, 0.05).phase;
    let at = |shift: f64| map(&p, |v| (v + shift).to_radians().sin());
    lines(vec![("Sine", at(0.0)), ("Lead sine", at(45.0))], &[0.0])
}
pub fn ht_phasor(b: &[Bar]) -> Output {
    let x = ht(b, 0.5, 0.05);
    lines(vec![("In phase", x.in_phase), ("Quadrature", x.quadrature)], &[0.0])
}

// Trend.

pub fn ttm_trend(b: &[Bar], len: usize) -> Output {
    let before = shift(&sma(&col(b, |x| (x.h + x.l) / 2.0), len), 1);
    hist("Trend", zip(&close(b), &before, |c, a| if a.is_nan() { NAN } else if c > a { 1.0 } else { -1.0 }))
}
/// VWAP restarted at the start of every block of `months` calendar months (UTC).
pub fn avwap(b: &[Bar], months: usize) -> Output {
    let (mut pv, mut vv, mut key) = (0.0, 0.0, i64::MIN);
    let mut o = nans(b.len());
    for (i, x) in b.iter().enumerate() {
        let Some(day) = chrono::DateTime::from_timestamp(x.t, 0) else { continue };
        let k = (i64::from(day.year()) * 12 + i64::from(day.month0())).div_euclid(months as i64);
        if k != key {
            (key, pv, vv) = (k, 0.0, 0.0);
        }
        pv += (x.h + x.l + x.c) / 3.0 * x.v;
        vv += x.v;
        if vv > 0.0 {
            o[i] = pv / vv;
        }
    }
    single("AVWAP", o)
}

// Momentum.

pub fn kdj(b: &[Bar], len: usize, signal: usize) -> Output {
    let (h, l, c) = (col(b, |x| x.h), col(b, |x| x.l), close(b));
    let (hh, ll) = (highest(&h, len), lowest(&l, len));
    let raw: S = (0..c.len()).map(|i| if hh[i] == ll[i] { 0.0 } else { 100.0 * (c[i] - ll[i]) / (hh[i] - ll[i]) }).collect();
    let k = rma(&raw, signal);
    let d = rma(&k, signal);
    let j = zip(&k, &d, |k, d| 3.0 * k - 2.0 * d);
    lines(vec![("K", k), ("D", d), ("J", j)], &[20.0, 80.0])
}
pub fn pgo(b: &[Bar], len: usize) -> Output {
    let c = close(b);
    let (h, l) = (col(b, |x| x.h), col(b, |x| x.l));
    let tr = if c.is_empty() { Vec::new() } else { super::library::tr_of(&h, &l, &c) };
    let spread = ema(&rma(&tr, len), len);
    let mean = sma(&c, len);
    lines(vec![("PGO", (0..c.len()).map(|i| if spread[i] == 0.0 { 0.0 } else { (c[i] - mean[i]) / spread[i] }).collect())], &[-3.0, 0.0, 3.0])
}
pub fn cg(b: &[Bar], len: usize) -> Output {
    let c = close(b);
    let v = roll(&c, len, |w| {
        let top: f64 = w.iter().enumerate().map(|(i, v)| (w.len() - i) as f64 * v).sum();
        -top / w.iter().sum::<f64>()
    });
    single("CG", v)
}
/// Forecast oscillator: the gap between price and its regression forecast, in percent.
pub fn cfo(b: &[Bar], len: usize) -> Output {
    let c = close(b);
    let next = linreg(&c, len, -1.0);
    lines(vec![("CFO", zip(&c, &next, |c, f| 100.0 * (c - f) / c))], &[0.0])
}
pub fn cti(b: &[Bar], len: usize) -> Output {
    let v = roll(&close(b), len, |w| {
        let n = w.len() as f64;
        let (mx, my) = ((n - 1.0) / 2.0, w.iter().sum::<f64>() / n);
        let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
        for (i, y) in w.iter().enumerate() {
            let (dx, dy) = (i as f64 - mx, y - my);
            (xy, xx, yy) = (xy + dx * dy, xx + dx * dx, yy + dy * dy);
        }
        if xx * yy <= 0.0 { 0.0 } else { xy / (xx * yy).sqrt() }
    });
    lines(vec![("CTI", v)], &[-0.5, 0.0, 0.5])
}
pub fn brar(b: &[Bar], len: usize) -> Output {
    let prev = shift(&close(b), 1);
    let ho = sum(&col(b, |x| x.h - x.o), len);
    let ol = sum(&col(b, |x| x.o - x.l), len);
    let up = sum(&zip(&col(b, |x| x.h), &prev, |h, p| if p.is_nan() { NAN } else { (h - p).max(0.0) }), len);
    let dn = sum(&zip(&col(b, |x| x.l), &prev, |l, p| if p.is_nan() { NAN } else { (p - l).max(0.0) }), len);
    let ratio = |a: &[f64], b: &[f64]| zip(a, b, |a, b| if b == 0.0 { 0.0 } else { 100.0 * a / b });
    lines(vec![("BR", ratio(&up, &dn)), ("AR", ratio(&ho, &ol))], &[100.0])
}
pub fn qstick(b: &[Bar], len: usize) -> Output {
    lines(vec![("Qstick", sma(&col(b, |x| x.c - x.o), len))], &[0.0])
}
/// Jurik's smoothed RSI (the published RSX code).
pub fn rsx(b: &[Bar], len: usize) -> Output {
    let c = close(b);
    let mut out = nans(c.len());
    let f88 = if len >= 6 { len as f64 - 1.0 } else { 5.0 };
    let (f18, mut f90, mut f0, mut f8) = (3.0 / (len as f64 + 2.0), 0.0, 0.0, 0.0);
    let f20 = 1.0 - f18;
    // Three stages of two filters for the change, and three for its size.
    let mut f = [0.0f64; 12];
    let stage = |f: &mut [f64], mut x: f64| {
        for s in f.chunks_mut(2) {
            s[0] = f20 * s[0] + f18 * x;
            s[1] = f18 * s[0] + f20 * s[1];
            x = 1.5 * s[0] - 0.5 * s[1];
        }
        x
    };
    for i in len..c.len() {
        let (mut up, mut size) = (0.0, 0.0);
        if f90 == 0.0 {
            f90 = 1.0;
            f0 = 0.0;
            f8 = 100.0 * c[i];
        } else {
            f90 = if f88 <= f90 { f88 + 1.0 } else { f90 + 1.0 };
            let last = f8;
            f8 = 100.0 * c[i];
            let d = f8 - last;
            up = stage(&mut f[..6], d);
            size = stage(&mut f[6..], d.abs());
            if f88 >= f90 && f8 != last {
                f0 = 1.0;
            }
            if f88 == f90 && f0 == 0.0 {
                f90 = 0.0;
            }
        }
        let v = if f88 < f90 && size > 1e-10 { ((up / size + 1.0) * 50.0).clamp(0.0, 100.0) } else { 50.0 };
        if i as f64 > len as f64 - 1.0 + (len as f64 - 1.0).max(5.0) {
            out[i] = v;
        }
    }
    lines(vec![("RSX", out)], &[30.0, 70.0])
}

// Volatility.

pub fn accbands(b: &[Bar], len: usize, k: f64) -> Output {
    let ratio = |x: &Bar| if x.h + x.l == 0.0 { 0.0 } else { k * (x.h - x.l) / (x.h + x.l) };
    let up = sma(&col(b, |x| x.h * (1.0 + ratio(x))), len);
    let lo = sma(&col(b, |x| x.l * (1.0 - ratio(x))), len);
    lines(vec![("Upper", up), ("Middle", sma(&close(b), len)), ("Lower", lo)], &[])
}
pub fn thermo(b: &[Bar], len: usize) -> Output {
    let (h, l) = (col(b, |x| x.h), col(b, |x| x.l));
    let v: S = (0..b.len()).map(|i| if i == 0 { NAN } else { (l[i - 1] - l[i]).abs().max((h[i] - h[i - 1]).abs()) }).collect();
    let avg = ema(&v, len);
    Output { plots: vec![plot("Thermometer", v, Style::Histogram), plot("Average", avg, Style::Line)], ..Default::default() }
}
pub fn pdist(b: &[Bar]) -> Output {
    let prev = shift(&close(b), 1);
    single("PDIST", b.iter().zip(prev).map(|(x, p)| 2.0 * (x.h - x.l) + (x.o - p).abs() - (x.c - x.o).abs()).collect())
}

// Volume.

pub fn pvol(b: &[Bar]) -> Output {
    hist("PVOL", col(b, |x| x.c * x.v))
}
/// Price volume rank, 1 (both up) to 4 (both down).
pub fn pvr(b: &[Bar]) -> Output {
    let v = (0..b.len()).map(|i| {
        if i == 0 {
            return NAN;
        }
        let (price, volume) = (b[i].c >= b[i - 1].c, b[i].v >= b[i - 1].v);
        if price { if volume { 1.0 } else { 2.0 } } else if volume { 3.0 } else { 4.0 }
    });
    hist("PVR", v.collect())
}
pub fn aobv(b: &[Bar], fast: usize, slow: usize) -> Output {
    let d = change(&close(b), 1);
    let mut total = 0.0;
    let obv: S = d.iter().zip(b).map(|(d, x)| {
        total += if d.is_nan() || *d > 0.0 { x.v } else if *d < 0.0 { -x.v } else { 0.0 };
        total
    }).collect();
    lines(vec![("OBV", obv.clone()), ("Fast", ema(&obv, fast)), ("Slow", ema(&obv, slow))], &[])
}

// Statistics.

/// Sums of squared, cubed and fourth-power distances from the window mean, averaged.
fn moments(w: &[f64]) -> (f64, f64, f64) {
    let n = w.len() as f64;
    let mean = w.iter().sum::<f64>() / n;
    let m = |k: i32| w.iter().map(|v| (v - mean).powi(k)).sum::<f64>() / n;
    (m(2), m(3), m(4))
}
pub fn skew(b: &[Bar], len: usize) -> Output {
    let v = roll(&close(b), len.max(3), |w| {
        let (n, (m2, m3, _)) = (w.len() as f64, moments(w));
        if m2 <= 1e-14 { 0.0 } else { (n * (n - 1.0)).sqrt() / (n - 2.0) * m3 / m2.powf(1.5) }
    });
    lines(vec![("Skew", v)], &[0.0])
}
pub fn kurtosis(b: &[Bar], len: usize) -> Output {
    let v = roll(&close(b), len.max(4), |w| {
        let (n, (m2, _, m4)) = (w.len() as f64, moments(w));
        if m2 <= 1e-14 { 0.0 } else { (n - 1.0) / ((n - 2.0) * (n - 3.0)) * ((n + 1.0) * m4 / (m2 * m2) - 3.0 * (n - 1.0)) }
    });
    lines(vec![("Kurtosis", v)], &[0.0])
}
pub fn mad(b: &[Bar], len: usize) -> Output {
    single("MAD", meandev(&close(b), len))
}
pub fn quantile(b: &[Bar], len: usize, q: f64, name: &'static str) -> Output {
    let v = roll(&close(b), len, |w| {
        let mut s = w.to_vec();
        s.sort_by(f64::total_cmp);
        let at = q.clamp(0.0, 1.0) * (s.len() - 1) as f64;
        let (lo, hi) = (s[at.floor() as usize], s[at.ceil() as usize]);
        lo + (hi - lo) * at.fract()
    });
    single(name, v)
}
/// Shannon entropy of the window's share of its own total, in bits.
pub fn entropy(b: &[Bar], len: usize) -> Output {
    let v = roll(&close(b), len, |w| {
        let total: f64 = w.iter().sum();
        if total == 0.0 {
            return NAN;
        }
        w.iter().map(|v| v / total).filter(|p| *p > 0.0).map(|p| -p * p.log2()).sum()
    });
    single("Entropy", v)
}
pub fn log_return(b: &[Bar], len: usize) -> Output {
    let c = close(b);
    lines(vec![("Log return", zip(&c, &shift(&c, len), |a, p| (a / p).ln()))], &[0.0])
}
pub fn percent_return(b: &[Bar], len: usize) -> Output {
    let c = close(b);
    lines(vec![("Return %", zip(&c, &shift(&c, len), |a, p| 100.0 * (a / p - 1.0)))], &[0.0])
}
/// How far below the highest close so far, in percent.
pub fn drawdown(b: &[Bar]) -> Output {
    let mut top = f64::MIN;
    let v = b.iter().map(|x| {
        top = top.max(x.c);
        if top == 0.0 { 0.0 } else { 100.0 * (x.c / top - 1.0) }
    });
    hist("Drawdown %", v.collect())
}
