//! A study on a chart: an indicator with the person's inputs, style and visibility.

use crate::core::{Bar, synthetic};
use crate::custom::{self, Custom};
use crate::indicators::higher::Own;
use crate::indicators::{Indicator, Output};
use crate::state::Study;
use std::collections::HashMap;
use std::sync::Mutex;

pub const SOURCES: [&str; 7] = ["Close", "Open", "High", "Low", "HL2", "HLC3", "OHLC4"];

fn pick(b: &Bar, source: u8) -> f64 {
    match source {
        1 => b.o,
        2 => b.h,
        3 => b.l,
        4 => (b.h + b.l) / 2.0,
        5 => (b.h + b.l + b.c) / 3.0,
        6 => (b.o + b.h + b.l + b.c) / 4.0,
        _ => b.c,
    }
}

/// A source can be chosen only where the indicator reads nothing but the close.
pub fn takes_source(def: &Indicator) -> bool {
    static SEEN: Mutex<Option<HashMap<&'static str, bool>>> = Mutex::new(None);
    let Ok(mut seen) = SEEN.lock() else { return false };
    *seen.get_or_insert_default().entry(def.id).or_insert_with(|| {
        let a = synthetic(300, 900, 1_700_000_000, 100.0, 5);
        let b: Vec<Bar> = a.iter().map(|x| Bar { o: x.o * 1.01, h: x.h * 1.03, l: x.l * 0.97, v: x.v * 2.0 + 1.0, ..*x }).collect();
        let values = |bars: &[Bar]| -> Vec<u64> { def.run(bars, &def.defaults()).plots.iter().flat_map(|p| p.values.iter().map(|v| v.to_bits())).collect() };
        let first = values(&a);
        !first.is_empty() && first == values(&b)
    })
}

/// Compute what the chart shows for this study on the timeframe `tf`. `own`: candles of the
/// other timeframes it uses (`indicators::needs`), as far as they are loaded.
pub fn run(customs: &[Custom], s: &Study, bars: &[Bar], tf: usize, own: Own) -> Output {
    if s.hidden_on(tf) {
        return Output::default();
    }
    let changed: Vec<Bar>;
    let used = if s.source > 0 {
        changed = bars.iter().map(|b| Bar { c: pick(b, s.source), ..*b }).collect();
        &changed[..]
    } else {
        bars
    };
    let picked: Vec<(i64, Vec<Bar>)>;
    let lent: Vec<(i64, &[Bar])>;
    let own = if s.source > 0 && !own.is_empty() {
        picked = own.iter().map(|o| (o.0, o.1.iter().map(|b| Bar { c: pick(b, s.source), ..*b }).collect())).collect();
        lent = picked.iter().map(|o| (o.0, o.1.as_slice())).collect();
        &lent[..]
    } else {
        own
    };
    let mut out = crate::indicators::run_with(&s.id, used, &s.params, own).unwrap_or_else(|| custom::run(customs, &s.id, &s.params, used));
    if let Some(levels) = &s.levels {
        out.levels = levels.clone();
    }
    if s.offset != 0 {
        let by = s.offset.unsigned_abs().min(500) as usize;
        for p in &mut out.plots {
            let n = p.values.len();
            let k = by.min(n);
            if s.offset > 0 {
                p.values.rotate_right(k);
                p.values[..k].fill(f64::NAN);
            } else {
                p.values.rotate_left(k);
                p.values[n - k..].fill(f64::NAN);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indicators::by_id;

    #[test]
    fn inputs_change_what_is_computed() {
        let bars = synthetic(100, 60, 6000, 100.0, 2);
        let mut s = Study { id: "sma".into(), params: vec![1.0], ..Study::default() };
        assert!(takes_source(by_id("sma").unwrap()));
        assert!(!takes_source(by_id("stoch").unwrap()));
        s.source = 2;
        assert_eq!(run(&[], &s, &bars, 0, &[]).plots[0].values[99], bars[99].h);
        s.source = 0;
        s.offset = 3;
        let v = &run(&[], &s, &bars, 0, &[]).plots[0].values;
        assert!(v[2].is_nan() && v[99] == bars[96].c);
        s.hidden_tfs = 1;
        assert!(run(&[], &s, &bars, 0, &[]).plots.is_empty());
        assert!(!run(&[], &s, &bars, 1, &[]).plots.is_empty());
    }
}
