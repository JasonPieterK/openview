//! Market structure the way LuxAlgo's "Smart Money Concepts" draws it on TradingView:
//! internal and swing breaks (BOS / CHoCH), internal order blocks and fair value gaps.
//!
//! Own code, written from a plain description of the rules so that it gives the same
//! output; no part of that script is copied (it is CC BY-NC-SA 4.0, OpenView is MIT).
//!
//! The rules, bar by bar:
//! - A swing point of length `n` is found by "legs": when the bar `n` back is higher than
//!   all `n` newer bars a bearish leg starts and that bar is a swing high; when it is lower
//!   than all of them a bullish leg starts and it is a swing low. Highs are checked first.
//! - A break happens when the close crosses the latest swing level (above for a high, below
//!   for a low), once per swing point. It is a CHoCH when it goes against the trend set by
//!   the previous break, otherwise a BOS. Internal breaks are skipped while the internal
//!   level is the same as the swing level.
//! - Each break stores an order block (internal breaks an internal one, swing breaks a swing
//!   one): from the swing point to the bar before the break, the bar with the lowest low
//!   (bullish) or highest high (bearish). A bar whose range is at least twice the volatility
//!   counts with its high and low swapped; the volatility is ATR(200), or the running mean of
//!   the true range. A block goes away when a later wick goes through it, or with the Close
//!   setting a later close. The newest `show` blocks are drawn to the last bar.
//! - Equal highs and lows: swing points found with a short length (3). A swing high within
//!   `threshold` times ATR(200) of the one before is an equal high, a line between the two;
//!   lows the same.
//! - A gap is a third candle whose low is above the first candle's high (bullish) while the
//!   middle candle closed above that high too, and the middle candle's body, as a share of
//!   its open, is more than twice the running average of that share. Bearish mirrors it. A
//!   bullish gap goes away when price trades below its bottom; a bearish one as soon as price
//!   trades above its lower edge. The box runs from the middle candle to one bar after the
//!   third.
//!
//! When a block or gap goes away, the next one in the list is looked at only on the next bar.

use super::math::rma;
use crate::core::Bar;

/// A break of a swing level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Break {
    /// The swing point's bar.
    pub from: usize,
    /// The bar whose close broke it.
    pub to: usize,
    pub level: f64,
    pub bullish: bool,
    pub choch: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub bar: usize,
    pub high: f64,
    pub low: f64,
    pub bullish: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    /// The middle candle.
    pub bar: usize,
    /// The gap's edge on the third candle's side.
    pub near: f64,
    /// The edge on the first candle's side.
    pub far: f64,
    pub bullish: bool,
}

/// Two swing points at about the same price.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Equal {
    pub from: usize,
    pub to: usize,
    pub from_price: f64,
    pub to_price: f64,
    /// Equal highs; otherwise lows.
    pub high: bool,
}

/// The settings LuxAlgo's script offers for the parts this code draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub internal_len: usize,
    pub swing_len: usize,
    /// Volatility filter for order blocks: ATR(200) (true) or cumulative mean range.
    pub atr_filter: bool,
    /// Blocks go away on a close through them (true) or a wick (false, the default).
    pub close_mitigation: bool,
    /// Bars that confirm an equal high or low, and how close they must be, in ATRs.
    pub equal_len: usize,
    pub equal_threshold: f64,
    /// Gaps need a middle candle bigger than twice the average (LuxAlgo's Auto Threshold).
    pub gap_threshold: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { internal_len: 5, swing_len: 50, atr_filter: true, close_mitigation: false, equal_len: 3, equal_threshold: 0.1, gap_threshold: true }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Structure {
    pub internal: Vec<Break>,
    pub swing: Vec<Break>,
    /// Internal order blocks still standing, newest first.
    pub blocks: Vec<Block>,
    /// Swing order blocks still standing, newest first.
    pub swing_blocks: Vec<Block>,
    pub equals: Vec<Equal>,
    /// Gaps still open, newest first.
    pub gaps: Vec<Gap>,
}

#[derive(Clone, Copy)]
struct Level {
    price: f64,
    bar: usize,
    crossed: bool,
}

impl Level {
    const NONE: Level = Level { price: f64::NAN, bar: 0, crossed: false };
}

/// Finds new swing points for one length.
struct Legs {
    len: usize,
    /// true while a bullish leg runs.
    up: bool,
    started: bool,
    high: Level,
    low: Level,
}

impl Legs {
    fn new(len: usize) -> Legs {
        Legs { len: len.max(1), up: false, started: false, high: Level::NONE, low: Level::NONE }
    }
    fn step(&mut self, b: &[Bar], i: usize) {
        let n = self.len;
        let was = self.up;
        if i >= n {
            let k = i - n;
            let newer = &b[k + 1..=i];
            if newer.iter().all(|x| b[k].h > x.h) {
                self.up = false;
            } else if newer.iter().all(|x| b[k].l < x.l) {
                self.up = true;
            }
        }
        // A leg change on the very first bar has nothing to change from.
        if self.started && self.up != was {
            let k = i - n;
            if self.up {
                self.low = Level { price: b[k].l, bar: k, crossed: false };
            } else {
                self.high = Level { price: b[k].h, bar: k, crossed: false };
            }
        }
        self.started = true;
    }
}

/// Close crossing a level that may move from bar to bar: each side keeps last bar's pair.
#[derive(Default)]
struct Cross {
    last: Option<(f64, f64)>,
}

impl Cross {
    fn check(&mut self, close: f64, level: f64, up: bool) -> bool {
        let hit = match self.last {
            Some((c, l)) if level.is_finite() && l.is_finite() => {
                if up {
                    close > level && c <= l
                } else {
                    close < level && c >= l
                }
            }
            _ => false,
        };
        self.last = Some((close, level));
        hit
    }
}

/// Remove what `gone` says, looking past a removed item only on the next bar.
fn sweep<T>(list: &mut Vec<T>, gone: impl Fn(&T) -> bool) {
    let mut j = 0;
    while j < list.len() {
        if gone(&list[j]) {
            list.remove(j);
        }
        j += 1;
    }
}

pub fn run(b: &[Bar], internal_len: usize, swing_len: usize) -> Structure {
    run_with(b, &Options { internal_len, swing_len, ..Options::default() })
}

pub fn run_with(b: &[Bar], o: &Options) -> Structure {
    let (internal_len, swing_len) = (o.internal_len, o.swing_len);
    let n = b.len();
    let tr: Vec<f64> = (0..n)
        .map(|i| if i == 0 { b[0].h - b[0].l } else { (b[i].h - b[i].l).max((b[i].h - b[i - 1].c).abs()).max((b[i].l - b[i - 1].c).abs()) })
        .collect();
    let atr = rma(&tr, 200);
    // The running mean of the true range, for the other volatility filter.
    let mut sum = 0.0;
    let mean: Vec<f64> = tr.iter().enumerate().map(|(i, t)| { sum += t; sum / (i + 1) as f64 }).collect();
    let vol = |i: usize| if o.atr_filter { atr[i] } else { mean[i] };
    // Wide bars count upside down when picking an order block.
    let wide = |i: usize| vol(i).is_finite() && b[i].h - b[i].l >= 2.0 * vol(i);
    let top = |i: usize| if wide(i) { b[i].l } else { b[i].h };
    let bottom = |i: usize| if wide(i) { b[i].h } else { b[i].l };

    let mut out = Structure::default();
    let mut swing = Legs::new(swing_len);
    let mut inner = Legs::new(internal_len);
    // Trend after the last break: Some(true) bullish.
    let (mut swing_trend, mut inner_trend) = (None::<bool>, None::<bool>);
    let mut crosses: [Cross; 4] = Default::default();
    let mut share_sum = 0.0;
    let mut equal = Legs::new(o.equal_len.max(1));
    let (mut last_high, mut last_low): (Option<(usize, f64)>, Option<(usize, f64)>) = (None, None);

    for i in 0..n {
        let x = &b[i];
        sweep(&mut out.gaps, |g| if g.bullish { x.l < g.far } else { x.h > g.near });
        swing.step(b, i);
        inner.step(b, i);
        // Equal highs and lows from short swing points.
        let (eh, el) = (equal.high, equal.low);
        equal.step(b, i);
        for (high, now, was) in [(true, equal.high, eh), (false, equal.low, el)] {
            if now.price.is_finite() && (now.bar != was.bar || !was.price.is_finite()) {
                let last = if high { &mut last_high } else { &mut last_low };
                if let Some((k, p)) = *last {
                    if atr[i].is_finite() && (p - now.price).abs() < o.equal_threshold * atr[i] {
                        out.equals.push(Equal { from: k, to: now.bar, from_price: p, to_price: now.price, high });
                    }
                }
                *last = Some((now.bar, now.price));
            }
        }

        // Internal structure first, then swing.
        let (swing_high, swing_low) = (swing.high.price, swing.low.price);
        for internal in [true, false] {
            let (legs, trend) = if internal { (&mut inner, &mut inner_trend) } else { (&mut swing, &mut swing_trend) };
            let (hi_same, lo_same) = (legs.high.price == swing_high, legs.low.price == swing_low);
            let base = if internal { 0 } else { 2 };
            for up in [true, false] {
                let level = if up { legs.high } else { legs.low };
                let hit = crosses[base + usize::from(!up)].check(x.c, level.price, up);
                let same = if up { hi_same } else { lo_same };
                if !hit || level.crossed || (internal && same) {
                    continue;
                }
                let choch = *trend == Some(!up);
                *trend = Some(up);
                if up {
                    legs.high.crossed = true;
                } else {
                    legs.low.crossed = true;
                }
                let brk = Break { from: level.bar, to: i, level: level.price, bullish: up, choch };
                // The order block: the extreme bar from the swing point up to the bar before.
                let pick = (level.bar..i).reduce(|a, k| if (up && bottom(k) < bottom(a)) || (!up && top(k) > top(a)) { k } else { a });
                let blocks = if internal {
                    out.internal.push(brk);
                    &mut out.blocks
                } else {
                    out.swing.push(brk);
                    &mut out.swing_blocks
                };
                if let Some(k) = pick {
                    blocks.insert(0, Block { bar: k, high: top(k), low: bottom(k), bullish: up });
                    blocks.truncate(100);
                }
            }
        }
        let (down_at, up_at) = if o.close_mitigation { (x.c, x.c) } else { (x.l, x.h) };
        sweep(&mut out.blocks, |k| if k.bullish { down_at < k.low } else { up_at > k.high });
        sweep(&mut out.swing_blocks, |k| if k.bullish { down_at < k.low } else { up_at > k.high });

        if i >= 1 {
            let m = &b[i - 1];
            share_sum += ((m.c - m.o) / (m.o * 100.0)).abs();
        }
        if i >= 2 {
            let (a, m) = (&b[i - 2], &b[i - 1]);
            let share = (m.c - m.o) / (m.o * 100.0);
            let threshold = if o.gap_threshold { share_sum / i as f64 * 2.0 } else { 0.0 };
            if x.l > a.h && m.c > a.h && share > threshold {
                out.gaps.insert(0, Gap { bar: i - 1, near: x.l, far: a.h, bullish: true });
            } else if x.h < a.l && m.c < a.l && -share > threshold {
                out.gaps.insert(0, Gap { bar: i - 1, near: x.h, far: a.l, bullish: false });
            }
        }
    }
    out
}
