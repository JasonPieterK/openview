//! Series building blocks. NaN means "no value yet"; windows skip leading NaNs.

pub type S = Vec<f64>;
pub const NAN: f64 = f64::NAN;

pub fn nans(n: usize) -> S {
    vec![NAN; n]
}
fn first(x: &[f64]) -> usize {
    x.iter().position(|v| v.is_finite()).unwrap_or(x.len())
}
pub fn zip(a: &[f64], b: &[f64], f: impl Fn(f64, f64) -> f64) -> S {
    a.iter().zip(b).map(|(&x, &y)| f(x, y)).collect()
}
pub fn map(a: &[f64], f: impl Fn(f64) -> f64) -> S {
    a.iter().map(|&x| f(x)).collect()
}
pub fn sub(a: &[f64], b: &[f64]) -> S {
    zip(a, b, |x, y| x - y)
}
pub fn add(a: &[f64], b: &[f64]) -> S {
    zip(a, b, |x, y| x + y)
}
pub fn div(a: &[f64], b: &[f64]) -> S {
    zip(a, b, |x, y| if y == 0.0 { 0.0 } else { x / y })
}

/// Apply `f` to every full window of `n` values.
pub fn roll(x: &[f64], n: usize, f: impl Fn(&[f64]) -> f64) -> S {
    let n = n.max(1);
    let mut out = nans(x.len());
    let start = first(x) + n - 1;
    for i in start..x.len() {
        out[i] = f(&x[i + 1 - n..=i]);
    }
    out
}
pub fn sum(x: &[f64], n: usize) -> S {
    roll(x, n, |w| w.iter().sum())
}
pub fn sma(x: &[f64], n: usize) -> S {
    roll(x, n, |w| w.iter().sum::<f64>() / w.len() as f64)
}
pub fn highest(x: &[f64], n: usize) -> S {
    roll(x, n, |w| w.iter().cloned().fold(f64::MIN, f64::max))
}
pub fn lowest(x: &[f64], n: usize) -> S {
    roll(x, n, |w| w.iter().cloned().fold(f64::MAX, f64::min))
}
/// Population standard deviation (TradingView default).
pub fn stdev(x: &[f64], n: usize) -> S {
    roll(x, n, |w| {
        let m = w.iter().sum::<f64>() / w.len() as f64;
        (w.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / w.len() as f64).sqrt()
    })
}
pub fn meandev(x: &[f64], n: usize) -> S {
    roll(x, n, |w| {
        let m = w.iter().sum::<f64>() / w.len() as f64;
        w.iter().map(|v| (v - m).abs()).sum::<f64>() / w.len() as f64
    })
}

/// Recursive average seeded with the SMA of the first `n` values.
fn recursive(x: &[f64], n: usize, alpha: f64) -> S {
    let n = n.max(1);
    let mut out = nans(x.len());
    let s = first(x);
    if s + n > x.len() {
        return out;
    }
    let mut prev = x[s..s + n].iter().sum::<f64>() / n as f64;
    out[s + n - 1] = prev;
    for i in s + n..x.len() {
        prev += alpha * (x[i] - prev);
        out[i] = prev;
    }
    out
}
/// TradingView `ta.ema`: starts on the first value, then moves `2 / (n + 1)` of the way
/// to each new value. A missing value keeps the last average.
pub fn ema(x: &[f64], n: usize) -> S {
    let alpha = 2.0 / (n.max(1) as f64 + 1.0);
    let mut prev = NAN;
    x.iter()
        .map(|&v| {
            if v.is_finite() {
                prev = if prev.is_finite() { prev + alpha * (v - prev) } else { v };
            }
            prev
        })
        .collect()
}
/// Wilder's smoothing (TradingView `ta.rma`).
pub fn rma(x: &[f64], n: usize) -> S {
    recursive(x, n, 1.0 / n.max(1) as f64)
}
pub fn wma(x: &[f64], n: usize) -> S {
    roll(x, n, |w| {
        let d = (w.len() * (w.len() + 1)) as f64 / 2.0;
        w.iter().enumerate().map(|(i, v)| v * (i + 1) as f64).sum::<f64>() / d
    })
}
/// Value `n` bars ago.
pub fn shift(x: &[f64], n: usize) -> S {
    (0..x.len()).map(|i| if i >= n { x[i - n] } else { NAN }).collect()
}
pub fn change(x: &[f64], n: usize) -> S {
    sub(x, &shift(x, n))
}
/// Running total that starts at zero and skips NaN.
pub fn cum(x: &[f64]) -> S {
    let mut t = 0.0;
    x.iter()
        .map(|v| {
            if v.is_finite() {
                t += v;
            }
            t
        })
        .collect()
}
/// Least-squares fit over each window: (slope, intercept at the window start).
pub fn linfit(w: &[f64]) -> (f64, f64) {
    let n = w.len() as f64;
    let sx = n * (n - 1.0) / 2.0;
    let sxx = (n - 1.0) * n * (2.0 * n - 1.0) / 6.0;
    let sy: f64 = w.iter().sum();
    let sxy: f64 = w.iter().enumerate().map(|(i, v)| i as f64 * v).sum();
    let d = n * sxx - sx * sx;
    let m = if d == 0.0 { 0.0 } else { (n * sxy - sx * sy) / d };
    (m, (sy - m * sx) / n)
}
/// Linear regression value `offset` bars back from the window end.
pub fn linreg(x: &[f64], n: usize, offset: f64) -> S {
    roll(x, n, |w| {
        let (m, b) = linfit(w);
        b + m * (w.len() as f64 - 1.0 - offset)
    })
}
pub fn rsi(x: &[f64], n: usize) -> S {
    let d = change(x, 1);
    let up = rma(&map(&d, |v| if v.is_finite() { v.max(0.0) } else { NAN }), n);
    let dn = rma(&map(&d, |v| if v.is_finite() { (-v).max(0.0) } else { NAN }), n);
    zip(&up, &dn, |u, d| {
        if !u.is_finite() || !d.is_finite() {
            NAN
        } else if d == 0.0 {
            // TradingView's RSI: no losses reads 100, even with no gains either.
            100.0
        } else {
            100.0 * u / (u + d)
        }
    })
}
/// Stochastic %K of `x` inside the range of `h` and `l`.
pub fn stoch(x: &[f64], h: &[f64], l: &[f64], n: usize) -> S {
    let hh = highest(h, n);
    let ll = lowest(l, n);
    (0..x.len())
        .map(|i| {
            let r = hh[i] - ll[i];
            if !r.is_finite() || !x[i].is_finite() {
                NAN
            } else if r == 0.0 {
                50.0
            } else {
                100.0 * (x[i] - ll[i]) / r
            }
        })
        .collect()
}
