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
//! - Each internal break stores an order block: from the swing point to the bar before the
//!   break, the bar with the lowest low (bullish) or highest high (bearish). A bar whose range
//!   is at least twice ATR(200) counts with its high and low swapped. A block goes away when
//!   a later wick goes through it. The newest `show` blocks are drawn to the last bar.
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

#[derive(Debug, Default, Clone)]
pub struct Structure {
    pub internal: Vec<Break>,
    pub swing: Vec<Break>,
    /// Internal order blocks still standing, newest first.
    pub blocks: Vec<Block>,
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
    let n = b.len();
    let tr: Vec<f64> = (0..n)
        .map(|i| if i == 0 { b[0].h - b[0].l } else { (b[i].h - b[i].l).max((b[i].h - b[i - 1].c).abs()).max((b[i].l - b[i - 1].c).abs()) })
        .collect();
    let atr = rma(&tr, 200);
    // Wide bars count upside down when picking an order block.
    let wide = |i: usize| atr[i].is_finite() && b[i].h - b[i].l >= 2.0 * atr[i];
    let top = |i: usize| if wide(i) { b[i].l } else { b[i].h };
    let bottom = |i: usize| if wide(i) { b[i].h } else { b[i].l };

    let mut out = Structure::default();
    let mut swing = Legs::new(swing_len);
    let mut inner = Legs::new(internal_len);
    // Trend after the last break: Some(true) bullish.
    let (mut swing_trend, mut inner_trend) = (None::<bool>, None::<bool>);
    let mut crosses: [Cross; 4] = Default::default();
    let mut share_sum = 0.0;

    for i in 0..n {
        let x = &b[i];
        sweep(&mut out.gaps, |g| if g.bullish { x.l < g.far } else { x.h > g.near });
        swing.step(b, i);
        inner.step(b, i);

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
                if internal {
                    out.internal.push(brk);
                    // The order block: the extreme bar from the swing point up to the bar before.
                    let pick = (level.bar..i).reduce(|a, k| if (up && bottom(k) < bottom(a)) || (!up && top(k) > top(a)) { k } else { a });
                    if let Some(k) = pick {
                        out.blocks.insert(0, Block { bar: k, high: top(k), low: bottom(k), bullish: up });
                        out.blocks.truncate(100);
                    }
                } else {
                    out.swing.push(brk);
                }
            }
        }
        sweep(&mut out.blocks, |o| if o.bullish { x.l < o.low } else { x.h > o.high });

        if i >= 1 {
            let m = &b[i - 1];
            share_sum += ((m.c - m.o) / (m.o * 100.0)).abs();
        }
        if i >= 2 {
            let (a, m) = (&b[i - 2], &b[i - 1]);
            let share = (m.c - m.o) / (m.o * 100.0);
            let threshold = share_sum / i as f64 * 2.0;
            if x.l > a.h && m.c > a.h && share > threshold {
                out.gaps.insert(0, Gap { bar: i - 1, near: x.l, far: a.h, bullish: true });
            } else if x.h < a.l && m.c < a.l && -share > threshold {
                out.gaps.insert(0, Gap { bar: i - 1, near: x.h, far: a.l, bullish: false });
            }
        }
    }
    out
}
