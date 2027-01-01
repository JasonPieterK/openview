//! Placing and checking the lines an agent draws: points land on real candles,
//! and a trend line is measured against the candles it claims to follow.

use crate::core::Bar;

/// A time as an agent may say it: candles back from the newest (0, -10, ...),
/// unix seconds, or "YYYY-MM-DD HH:MM" in UTC. Counting uses the candles
/// themselves, so weekends and closed hours are not counted.
pub fn time(bars: &[Bar], step: i64, v: &serde_json::Value) -> Option<i64> {
    if let Some(text) = v.as_str() {
        let text = text.trim().trim_end_matches('Z').replace('T', " ");
        let read = chrono::NaiveDateTime::parse_from_str(&text, "%Y-%m-%d %H:%M").ok().or_else(|| chrono::NaiveDate::parse_from_str(&text, "%Y-%m-%d").ok()?.and_hms_opt(0, 0, 0))?;
        return Some(read.and_utc().timestamp());
    }
    let t = v.as_f64().filter(|t| t.is_finite())?;
    if t.abs() >= 1e7 {
        return Some(t as i64);
    }
    let newest = bars.len().checked_sub(1)?;
    let k = t as i64;
    Some(match usize::try_from(-k) {
        Ok(back) => bars[newest.saturating_sub(back)].t,
        Err(_) => bars[newest].t + k * step,
    })
}

/// The candle that holds this time, if it is one that is loaded.
pub fn candle(bars: &[Bar], step: i64, t: i64) -> Option<usize> {
    let i = bars.partition_point(|b| b.t <= t).checked_sub(1)?;
    (t < bars[i].t + step).then_some(i)
}

/// How far a price may be from a wick and still count as meaning that wick:
/// a quarter of the average candle's height.
pub fn tolerance(bars: &[Bar]) -> f64 {
    let recent = &bars[bars.len().saturating_sub(100)..];
    if recent.is_empty() {
        return 0.0;
    }
    0.25 * recent.iter().map(|b| b.h - b.l).sum::<f64>() / recent.len() as f64
}

/// The high or low closest to `price` on candle `i` or two either side, when it
/// is within twice the tolerance.
pub fn snap(bars: &[Bar], i: usize, price: f64) -> Option<(usize, f64)> {
    let reach = 2.0 * tolerance(bars);
    let from = i.saturating_sub(2);
    let to = (i + 3).min(bars.len());
    (from..to)
        .flat_map(|k| [(k, bars[k].h), (k, bars[k].l)])
        .filter(|(_, p)| (p - price).abs() <= reach)
        // The same distance: the candle that was asked for wins.
        .min_by(|a, b| (a.1 - price).abs().total_cmp(&(b.1 - price).abs()).then(a.0.abs_diff(i).cmp(&b.0.abs_diff(i))))
}

#[derive(Debug, PartialEq)]
pub struct Check {
    /// True when most closes are above the line.
    pub support: bool,
    /// Separate visits of the wick to the line, the two anchors included.
    pub touches: usize,
    /// Candles that closed on the wrong side.
    pub broken: usize,
}

/// Measure the line through candle `a` and candle `b`, from the earlier one to
/// the newest candle.
pub fn check(bars: &[Bar], a: (usize, f64), b: (usize, f64)) -> Option<Check> {
    let (a, b) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    if a.0 == b.0 || b.0 >= bars.len() {
        return None;
    }
    let slope = (b.1 - a.1) / (b.0 - a.0) as f64;
    let at = |i: usize| a.1 + slope * (i - a.0) as f64;
    let above = (a.0..=b.0).filter(|&i| bars[i].c > at(i)).count();
    let support = above * 2 > b.0 - a.0 + 1;
    let tol = tolerance(bars);
    let (mut touches, mut broken, mut touching) = (0, 0, false);
    for (i, bar) in bars.iter().enumerate().skip(a.0) {
        let line = at(i);
        let wick = if support { bar.l } else { bar.h };
        let near = (wick - line).abs() <= tol;
        touches += usize::from(near && !touching);
        touching = near;
        broken += usize::from(if support { bar.c < line - tol } else { bar.c > line + tol });
    }
    Some(Check { support, touches, broken })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Hourly candles with a weekend hole, lows rising by 1 a candle.
    fn bars() -> Vec<Bar> {
        (0..40)
            .map(|i| {
                let t = i as i64 * 3600 + if i >= 30 { 48 * 3600 } else { 0 } + 1_700_000_000 / 3600 * 3600;
                let low = 100.0 + i as f64 + if i % 10 == 0 { 0.0 } else { 3.0 };
                Bar { t, o: low + 1.0, h: low + 4.0, l: low, c: low + 2.0, v: 1.0 }
            })
            .collect()
    }

    #[test]
    fn counting_back_skips_the_closed_hours() {
        let b = bars();
        assert_eq!(time(&b, 3600, &json!(0)), Some(b[39].t));
        // Ten candles back is over the hole, not ten hours back.
        assert_eq!(time(&b, 3600, &json!(-10)), Some(b[29].t));
        assert_eq!(time(&b, 3600, &json!(2)), Some(b[39].t + 7200));
        assert_eq!(time(&b, 3600, &json!("2026-12-29 10:00")), Some(1_798_538_400));
        assert_eq!(candle(&b, 3600, b[29].t + 60), Some(29));
        assert_eq!(candle(&b, 3600, b[29].t + 7200), None);
    }

    #[test]
    fn a_point_snaps_to_the_wick_it_means() {
        let b = bars();
        // Asked one candle late and a little off.
        assert_eq!(snap(&b, 11, 110.3), Some((10, 110.0)));
        assert_eq!(snap(&b, 11, 500.0), None);
    }

    #[test]
    fn a_line_along_the_lows_is_support() {
        let b = bars();
        let got = check(&b, (0, 100.0), (20, 120.0)).unwrap();
        assert_eq!(got, Check { support: true, touches: 4, broken: 0 });
        // Through the middle of the candles: the four dips close under it.
        assert_eq!(check(&b, (0, 104.5), (20, 124.5)).unwrap().broken, 4);
    }
}
