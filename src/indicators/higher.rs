//! Candles of a higher timeframe laid over the chart's own.

use crate::core::Bar;

/// Candles of other timeframes that the app has loaded for this symbol: (seconds, candles).
pub type Own<'a> = &'a [(i64, &'a [Bar])];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub bar: Bar,
    /// The chart's candles inside it, first and last; None when it is older than the chart.
    pub over: Option<(usize, usize)>,
}

/// The shortest step between two candles, in seconds.
pub fn step(b: &[Bar]) -> i64 {
    b.windows(2).map(|w| w[1].t - w[0].t).filter(|d| *d > 0).min().unwrap_or(60)
}

fn period(t: i64, secs: i64) -> i64 {
    match secs {
        // Weeks start on Monday.
        604_800 => (t + 3 * 86_400).div_euclid(604_800),
        2_592_000 | 7_776_000 | 15_552_000 | 31_104_000 => {
            use chrono::Datelike;
            let d = chrono::DateTime::from_timestamp(t, 0).map(|d| d.date_naive()).unwrap_or_default();
            (i64::from(d.year()) * 12 + i64::from(d.month0())).div_euclid(secs / 2_592_000)
        }
        _ => t.div_euclid(secs.max(1)),
    }
}

fn joined(b: &[Bar]) -> Bar {
    b[1..].iter().fold(b[0], |a, x| Bar { h: a.h.max(x.h), l: a.l.min(x.l), c: x.c, v: a.v + x.v, ..a })
}

/// The chart as candles of `secs`: from that timeframe's own candles where they are loaded,
/// else put together from the chart's.
pub fn spans(chart: &[Bar], secs: i64, own: Own) -> Vec<Span> {
    let Some(last) = chart.last() else { return Vec::new() };
    let mut out: Vec<Span> = Vec::new();
    if let Some((_, own)) = own.iter().find(|o| o.0 == secs && !o.1.is_empty()) {
        let own = &own[..own.partition_point(|x| x.t <= last.t)];
        for (k, x) in own.iter().enumerate() {
            let a = chart.partition_point(|c| c.t < x.t);
            let z = own.get(k + 1).map_or(chart.len(), |next| chart.partition_point(|c| c.t < next.t));
            // The running one holds only what the chart shows, also in a replay.
            let whole = z > a && k + 1 == own.len() && a > 0;
            out.push(Span { bar: if whole { joined(&chart[a..z]) } else { *x }, over: (z > a).then(|| (a, z - 1)) });
        }
        return out;
    }
    let mut a = 0;
    for i in 1..=chart.len() {
        if i == chart.len() || period(chart[i].t, secs) != period(chart[a].t, secs) {
            out.push(Span { bar: joined(&chart[a..i]), over: Some((a, i - 1)) });
            a = i;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_make_days_and_own_days_reach_further_back() {
        let b: Vec<Bar> = (0..60).map(|i| { let c = 100.0 + i as f64; Bar { t: i * 3600, o: c, h: c + 1.0, l: c - 1.0, c, v: 1.0 } }).collect();
        let s = spans(&b, 86_400, &[]);
        assert_eq!(s.iter().map(|x| x.over.unwrap()).collect::<Vec<_>>(), [(0, 23), (24, 47), (48, 59)]);
        assert_eq!((s[1].bar.h, s[1].bar.l, s[1].bar.c), (148.0, 123.0, 147.0));
        let day = |k: i64, h: f64| Bar { t: k * 86_400, o: 1.0, h, l: 0.0, c: 1.0, v: 1.0 };
        let own = [day(-1, 5.0), day(0, 6.0), day(1, 7.0), day(2, 999.0), day(3, 8.0)];
        let s = spans(&b, 86_400, &[(86_400, &own)]);
        assert_eq!((s.len(), s[0].over, s[1].over, s[1].bar.h), (4, None, Some((0, 23)), 6.0));
        assert_eq!(s[3].bar.h, 160.0, "the running day knows no later candle");
    }
}
