//! OpenView Signals: buy and sell marks when an ATR trailing line flips.
//! Everything here looks only backwards, so a printed signal never moves.

use crate::core::Bar;
use crate::indicators::by_id;
use crate::indicators::math::ema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub on: bool,
    pub atr_len: usize,
    pub atr_mult: f64,
    /// Only buy above the EMA and only sell below it.
    pub ema_filter: bool,
    pub ema_len: usize,
    /// Take-profit distances as multiples of the risk.
    pub tp: [f64; 3],
    pub buy_color: [u8; 3],
    pub sell_color: [u8; 3],
    pub labels: bool,
    pub levels: bool,
    pub score_panel: bool,
    pub alerts: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            on: false,
            atr_len: 14,
            atr_mult: 3.0,
            ema_filter: true,
            ema_len: 200,
            tp: [1.0, 2.0, 3.0],
            buy_color: [63, 169, 124],
            sell_color: [216, 101, 92],
            labels: true,
            levels: true,
            score_panel: true,
            alerts: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signal {
    /// Bar index and open time of the candle whose close made the signal.
    pub index: usize,
    pub t: i64,
    pub buy: bool,
    pub entry: f64,
    pub stop: f64,
    pub tp: [f64; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Score {
    /// Signals whose outcome is known.
    pub done: usize,
    /// How many reached TP1, TP2, TP3 before the stop.
    pub hit: [usize; 3],
    /// Stopped before reaching TP1.
    pub stopped: usize,
}

#[derive(Debug, Default)]
pub struct Report {
    pub signals: Vec<Signal>,
    /// The trailing line (stop loss) per bar.
    pub trail: Vec<f64>,
    pub score: Score,
}

/// Number of bars that are safe to use: the newest bar of a live series is still forming.
pub fn closed(shown: usize, loaded: usize) -> usize {
    shown.min(loaded.saturating_sub(1))
}

/// `bars` must hold closed candles only.
pub fn run(bars: &[Bar], s: &Settings) -> Report {
    let atr_len = s.atr_len.clamp(1, 500);
    let trail = by_id("atr_trail")
        .map(|i| i.run(bars, &[atr_len as f64, s.atr_mult]).plots.remove(0).values)
        .unwrap_or_default();
    let close: Vec<f64> = bars.iter().map(|b| b.c).collect();
    let filter = ema(&close, s.ema_len.clamp(1, 2000));
    let mut signals = Vec::new();
    let mut up: Option<bool> = None;
    for (i, b) in bars.iter().enumerate() {
        if !trail.get(i).is_some_and(|t| t.is_finite()) {
            continue;
        }
        let now_up = b.c > trail[i];
        let flipped = up.is_some_and(|u| u != now_up);
        up = Some(now_up);
        let allowed = !s.ema_filter || (filter[i].is_finite() && (b.c > filter[i]) == now_up);
        let risk = (b.c - trail[i]).abs();
        if flipped && allowed && risk > 0.0 {
            let side = if now_up { 1.0 } else { -1.0 };
            signals.push(Signal {
                index: i,
                t: b.t,
                buy: now_up,
                entry: b.c,
                stop: trail[i],
                tp: s.tp.map(|k| b.c + side * k * risk),
            });
        }
    }
    let score = score(bars, &trail, &signals);
    Report { signals, trail, score }
}

/// Follow each signal until the trailing stop, TP3 or the next signal. A candle that
/// touches both the stop and a target counts as stopped.
fn score(bars: &[Bar], trail: &[f64], signals: &[Signal]) -> Score {
    let mut out = Score::default();
    for (k, s) in signals.iter().enumerate() {
        let end = signals.get(k + 1).map(|n| n.index);
        let mut reached = 0;
        let mut over = false;
        let mut stop = s.stop;
        for i in s.index + 1..=end.unwrap_or(bars.len().saturating_sub(1)).min(bars.len().saturating_sub(1)) {
            let b = &bars[i];
            // The stop in force is the line as of the previous close, never looser than before.
            let line = trail[i - 1];
            stop = if s.buy { stop.max(line.min(bars[i - 1].c)) } else { stop.min(line.max(bars[i - 1].c)) };
            if (s.buy && b.l <= stop) || (!s.buy && b.h >= stop) {
                over = true;
                break;
            }
            while reached < 3 && ((s.buy && b.h >= s.tp[reached]) || (!s.buy && b.l <= s.tp[reached])) {
                reached += 1;
            }
            if reached == 3 {
                over = true;
                break;
            }
        }
        if !over && end.is_none() {
            continue; // still open
        }
        out.done += 1;
        for hit in out.hit.iter_mut().take(reached) {
            *hit += 1;
        }
        if reached == 0 {
            out.stopped += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::synthetic;

    #[test]
    fn signals_never_repaint() {
        let bars = synthetic(900, 60, 1_700_000_000, 100.0, 5);
        for filter in [false, true] {
            let s = Settings { ema_filter: filter, ema_len: 50, ..Settings::default() };
            let full = run(&bars, &s);
            assert!(full.signals.len() > 3, "need signals to test");
            for n in (1..bars.len()).step_by(7) {
                let part = run(&bars[..n], &s);
                let expected: Vec<Signal> = full.signals.iter().filter(|x| x.index < n).copied().collect();
                assert_eq!(part.signals, expected, "history changed at {n}");
            }
        }
    }

    #[test]
    fn the_forming_candle_is_left_out() {
        assert_eq!(closed(1000, 1000), 999); // live
        assert_eq!(closed(920, 1000), 920); // replay: every shown bar has closed
        assert_eq!(closed(0, 0), 0);
    }

    #[test]
    fn levels_and_score_add_up() {
        let bars = synthetic(900, 60, 1_700_000_000, 100.0, 9);
        let r = run(&bars, &Settings { ema_filter: false, ..Settings::default() });
        for s in &r.signals {
            let risk = (s.entry - s.stop).abs();
            assert!((s.tp[2] - s.entry).abs() - 3.0 * risk < 1e-9);
            assert_eq!(s.buy, s.tp[0] > s.entry);
        }
        let q = r.score;
        assert!(q.done > 0 && q.hit[0] + q.stopped == q.done && q.hit[0] >= q.hit[1] && q.hit[1] >= q.hit[2]);
    }
}
