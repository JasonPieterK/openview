//! Pivots match the owner's hand-kept sheet and stay on their timeframe's numbers.
use openview::core::Bar;
use openview::indicators::structure::{floor_pivots, pivots_locked};
use openview::indicators::{by_id, sr_locked};

/// The sheet: P = ROUND((H+L+C)/3, 2), then every level from that P, each rounded to 2.
#[test]
fn same_as_the_sheet() {
    let (h, l, c) = (2650.37, 2611.08, 2638.44);
    let v = floor_pivots(h, l, c, true);
    // P, R1, S1, R2, S2, R3, S3
    let want = [2633.30, 2655.52, 2616.23, 2672.59, 2594.01, 2694.81, 2576.94];
    for (got, want) in v.iter().zip(want) {
        assert!((got - want).abs() < 1e-9, "{got} against {want}");
    }
    // The sheet's own cell formulas, written out.
    let p = ((h + l + c) / 3.0 * 100.0_f64).round() / 100.0;
    let r = |x: f64| (x * 100.0).round() / 100.0;
    let sheet = [p, r(2.0 * p - l), r(2.0 * p - h), r(p + (h - l)), r(p - (h - l)), r(h + 2.0 * (p - l)), r(l - 2.0 * (h - p))];
    assert_eq!(&v[..7], &sheet);
    // Below 100 (currencies) nothing is rounded.
    assert_eq!(floor_pivots(1.2345, 1.2201, 1.2301, true)[0], (1.2345 + 1.2201 + 1.2301) / 3.0);
}

fn hourly(days: i64) -> Vec<Bar> {
    // Monday 00:00 UTC, prices that wander.
    let start = 1_798_416_000 - 3 * 86_400;
    (0..days * 24)
        .map(|i| {
            let m = 2600.0 + 40.0 * ((i as f64) * 0.37).sin() + (i as f64) * 0.3;
            Bar { t: start + i * 3600, o: m, h: m + 3.0 + (i % 5) as f64, l: m - 2.0 - (i % 7) as f64, c: m + 1.0, v: 1.0 }
        })
        .collect()
}

/// Candles of `secs` seconds made from hourly ones, as the broker would send them.
fn group(b: &[Bar], secs: i64) -> Vec<Bar> {
    let mut out: Vec<Bar> = Vec::new();
    for x in b {
        match out.last_mut() {
            Some(g) if g.t.div_euclid(secs) == x.t.div_euclid(secs) => (g.h, g.l, g.c) = (g.h.max(x.h), g.l.min(x.l), x.c),
            _ => out.push(Bar { t: x.t.div_euclid(secs) * secs, ..*x }),
        }
    }
    out
}

fn newest(o: &openview::indicators::Output) -> Vec<(String, f64)> {
    let start = o.zones.last().unwrap().start;
    o.zones.iter().filter(|z| z.start == start).map(|z| (z.label.to_string(), z.top)).collect()
}

#[test]
fn locked_levels_are_the_same_on_every_chart() {
    let h1 = hourly(10);
    let (h4, d1) = (group(&h1, 14_400), group(&h1, 86_400));
    let params = [7.0, 15.0, 3.0, 1.0];
    // H4 pivots on the H1, H4 and daily charts.
    let on_h1 = newest(&sr_locked(&h1, &h4, &params));
    let on_h4 = newest(&sr_locked(&h4, &h4, &params));
    let on_d1 = newest(&sr_locked(&d1, &h4, &params));
    assert_eq!(on_h1.len(), 7, "P, R1–R3, S1–S3");
    assert_eq!(on_h1, on_h4);
    assert_eq!(on_h1, on_d1);
    // They come from the H4 candle before the running one.
    let prev = h4[h4.len() - 2];
    assert_eq!(on_h1[0].1, floor_pivots(prev.h, prev.l, prev.c, true)[0]);

    // Daily pivots, the default, on H1 and H4 charts, and the chart's own daily grouping.
    let daily = [2.0, 15.0, 3.0, 1.0];
    let a = newest(&sr_locked(&h1, &d1, &daily));
    assert_eq!(a, newest(&sr_locked(&h4, &d1, &daily)));
    assert_eq!(a, newest(&by_id("sr").unwrap().run(&h1, &daily)));
    let y = d1[d1.len() - 2];
    let want = floor_pivots(y.h, y.l, y.c, true);
    assert_eq!(a.iter().map(|x| x.1).collect::<Vec<_>>(), [want[0], want[1], want[2], want[3], want[4], want[5], want[6]]);
}

#[test]
fn each_period_covers_its_own_candles() {
    let h1 = hourly(4);
    let d1 = group(&h1, 86_400);
    let o = pivots_locked(&h1, &d1, 15, 1, true);
    // Day 1 has no day before it; days 2 to 4 each span their 24 hourly candles.
    let starts: Vec<usize> = o.zones.iter().filter(|z| z.label == "P").map(|z| z.start).collect();
    assert_eq!(starts, [24, 48, 72]);
    assert!(o.zones.iter().filter(|z| z.label == "P").all(|z| z.end == z.start + 23));
}

#[test]
fn defaults_are_daily_with_three_levels() {
    let d = by_id("sr").unwrap().defaults();
    assert_eq!(d, vec![2.0, 15.0, 3.0, 1.0, 1.0, 1.0, 1.0]);
}
