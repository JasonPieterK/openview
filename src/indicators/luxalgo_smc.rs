// This work is licensed under a Attribution-NonCommercial-ShareAlike 4.0 International
// (CC BY-NC-SA 4.0) https://creativecommons.org/licenses/by-nc-sa/4.0/
// © LuxAlgo

//! "Smart Money Concepts [LuxAlgo]", ported to Rust from LuxAlgo's Pine Script on TradingView
//! (https://www.tradingview.com/script/CnB3fSph-Smart-Money-Concepts-SMC-LuxAlgo/).
//!
//! This file alone is a changed version of LuxAlgo's work and stays under CC BY-NC-SA 4.0:
//! credit LuxAlgo, no commercial use, and share changes under the same licence. The rest of
//! OpenView is MIT. Changes: written in Rust, run over all candles at once; no alerts.

use super::higher::{self, Own};
use super::inputs::{beside, points, rgb, spec, Kind, Reader, Spec};
use super::math::rma;
use super::{Art, Output, Rgba, Zone};
use crate::core::Bar;

const GREEN: f64 = rgb(8, 153, 129, 0);
const RED: f64 = rgb(242, 54, 69, 0);
const BLUE: f64 = rgb(33, 87, 243, 0);
const GRAY: f64 = rgb(135, 139, 148, 0);
const MONO_BULLISH: Rgba = [178, 181, 190, 255];
const MONO_BEARISH: Rgba = [93, 96, 107, 255];

pub const SMART: &str = "Smart Money Concepts";
pub const INTERNAL: &str = "Real Time Internal Structure";
pub const SWING: &str = "Real Time Swing Structure";
pub const BLOCKS: &str = "Order Blocks";
pub const EQUAL: &str = "EQH/EQL";
pub const GAPS: &str = "Fair Value Gaps";
pub const LEVELS: &str = "Highs & Lows MTF";
pub const ZONES: &str = "Premium & Discount Zones";

const KINDS: Kind = Kind::Pick(&["All", "BOS", "CHoCH"]);
const SIZES: Kind = Kind::Pick(&["Tiny", "Small", "Normal"]);
const LINES: Kind = Kind::Pick(&["Solid", "Dashed", "Dotted"]);

/// The script's settings with its names, order and defaults.
pub const SPECS: [Spec; 52] = [
    spec(SMART, "Mode", Kind::Pick(&["Historical", "Present"]), 0.0),
    spec(SMART, "Style", Kind::Pick(&["Colored", "Monochrome"]), 0.0),
    spec(SMART, "Color Candles", Kind::Switch, 0.0),
    spec(INTERNAL, "Show Internal Structure", Kind::Switch, 1.0),
    spec(INTERNAL, "Bullish Structure", KINDS, 0.0),
    beside(INTERNAL, "Bullish colour", Kind::Colour, GREEN),
    spec(INTERNAL, "Bearish Structure", KINDS, 0.0),
    beside(INTERNAL, "Bearish colour", Kind::Colour, RED),
    spec(INTERNAL, "Confluence Filter", Kind::Switch, 0.0),
    spec(INTERNAL, "Internal Label Size", SIZES, 0.0),
    spec(SWING, "Show Swing Structure", Kind::Switch, 1.0),
    spec(SWING, "Bullish Structure", KINDS, 0.0),
    beside(SWING, "Bullish colour", Kind::Colour, GREEN),
    spec(SWING, "Bearish Structure", KINDS, 0.0),
    beside(SWING, "Bearish colour", Kind::Colour, RED),
    spec(SWING, "Swing Label Size", SIZES, 1.0),
    spec(SWING, "Show Swings Points", Kind::Switch, 0.0),
    beside(SWING, "Swings length", Kind::Whole(10.0, 500.0), 50.0),
    spec(SWING, "Show Strong/Weak High/Low", Kind::Switch, 1.0),
    spec(BLOCKS, "Internal Order Blocks", Kind::Switch, 1.0),
    beside(BLOCKS, "Internal blocks shown", Kind::Whole(1.0, 20.0), 5.0),
    spec(BLOCKS, "Swing Order Blocks", Kind::Switch, 0.0),
    beside(BLOCKS, "Swing blocks shown", Kind::Whole(1.0, 20.0), 5.0),
    spec(BLOCKS, "Order Block Filter", Kind::Pick(&["Atr", "Cumulative Mean Range"]), 0.0),
    spec(BLOCKS, "Order Block Mitigation", Kind::Pick(&["Close", "High/Low"]), 1.0),
    spec(BLOCKS, "Internal Bullish OB", Kind::Colour, rgb(49, 121, 245, 80)),
    spec(BLOCKS, "Internal Bearish OB", Kind::Colour, rgb(247, 124, 128, 80)),
    spec(BLOCKS, "Bullish OB", Kind::Colour, rgb(24, 72, 204, 80)),
    spec(BLOCKS, "Bearish OB", Kind::Colour, rgb(178, 40, 51, 80)),
    spec(EQUAL, "Equal High/Low", Kind::Switch, 1.0),
    spec(EQUAL, "Bars Confirmation", Kind::Whole(1.0, 500.0), 3.0),
    spec(EQUAL, "Threshold", Kind::Number(0.0, 0.5, 0.1), 0.1),
    spec(EQUAL, "Label Size", SIZES, 0.0),
    spec(GAPS, "Fair Value Gaps", Kind::Switch, 0.0),
    spec(GAPS, "Auto Threshold", Kind::Switch, 1.0),
    spec(GAPS, "Timeframe", Kind::Timeframe, 0.0),
    spec(GAPS, "Bullish FVG", Kind::Colour, rgb(0, 255, 104, 70)),
    spec(GAPS, "Bearish FVG", Kind::Colour, rgb(255, 0, 8, 70)),
    spec(GAPS, "Extend FVG", Kind::Whole(0.0, 5000.0), 1.0),
    spec(LEVELS, "Daily", Kind::Switch, 0.0),
    beside(LEVELS, "Daily line", LINES, 0.0),
    beside(LEVELS, "Daily colour", Kind::Colour, BLUE),
    spec(LEVELS, "Weekly", Kind::Switch, 0.0),
    beside(LEVELS, "Weekly line", LINES, 0.0),
    beside(LEVELS, "Weekly colour", Kind::Colour, BLUE),
    spec(LEVELS, "Monthly", Kind::Switch, 0.0),
    beside(LEVELS, "Monthly line", LINES, 0.0),
    beside(LEVELS, "Monthly colour", Kind::Colour, BLUE),
    spec(ZONES, "Premium/Discount Zones", Kind::Switch, 0.0),
    spec(ZONES, "Premium Zone", Kind::Colour, RED),
    spec(ZONES, "Equilibrium Zone", Kind::Colour, GRAY),
    spec(ZONES, "Discount Zone", Kind::Colour, GREEN),
];

const TINY: f32 = 10.0;
const SMALL: f32 = 11.5;
/// Lines and labels TradingView keeps for this script; the oldest go first.
const MOST: usize = 500;
/// How far past the newest candle a box that extends right reaches.
const EDGE: f64 = 5000.0;

/// One kind of structure: internal or swing.
#[derive(Clone, Copy, Debug)]
struct Side {
    show: bool,
    /// All, BOS or CHoCH, for bullish and bearish breaks.
    kinds: [usize; 2],
    colours: [Rgba; 2],
    size: f32,
}

impl Side {
    fn shows(&self, x: &Break) -> bool {
        self.show && matches!((self.kinds[usize::from(!x.bullish)], x.choch), (0, _) | (1, false) | (2, true))
    }
}

/// A line to a higher timeframe's last high and low.
#[derive(Clone, Copy, Debug)]
struct Mtf {
    show: bool,
    dash: u8,
    colour: Rgba,
}

#[derive(Clone, Debug)]
pub struct Settings {
    present: bool,
    candles: bool,
    internal: Side,
    confluence: bool,
    swing: Side,
    swings: bool,
    pub swing_len: usize,
    extremes: bool,
    internal_blocks: Option<usize>,
    swing_blocks: Option<usize>,
    atr_filter: bool,
    close_mitigation: bool,
    /// Internal bullish and bearish, then swing.
    block_colours: [Rgba; 4],
    equal: bool,
    equal_len: usize,
    equal_threshold: f64,
    equal_size: f32,
    gaps: bool,
    gap_threshold: bool,
    gap_secs: i64,
    gap_colours: [Rgba; 2],
    gap_extend: usize,
    mtf: [Mtf; 3],
    zones: bool,
    zone_colours: [Rgba; 3],
}

impl Settings {
    /// From values that `inputs::clean` made sound.
    pub fn read(values: &[f64]) -> Settings {
        let mut r = Reader::new(values);
        let present = r.at() == 1;
        let mono = r.at() == 1;
        let candles = r.on();
        let pair = |c: [Rgba; 2]| if mono { [MONO_BULLISH, MONO_BEARISH] } else { c };
        let clear = |c: Rgba, m: Rgba, a: u8| if mono { [m[0], m[1], m[2], a] } else { c };
        let show = r.on();
        let (k0, c0, k1, c1) = (r.at(), r.colour(), r.at(), r.colour());
        let confluence = r.on();
        let internal = Side { show, kinds: [k0, k1], colours: pair([c0, c1]), size: points(r.at()) };
        let show = r.on();
        let (k0, c0, k1, c1) = (r.at(), r.colour(), r.at(), r.colour());
        let swing = Side { show, kinds: [k0, k1], colours: pair([c0, c1]), size: points(r.at()) };
        let (swings, swing_len, extremes) = (r.on(), r.at(), r.on());
        let mut blocks = || { let on = r.on(); let n = r.at(); on.then_some(n) };
        let (internal_blocks, swing_blocks) = (blocks(), blocks());
        let (atr_filter, close_mitigation) = (r.at() == 0, r.at() == 0);
        let block_colours = std::array::from_fn(|k| clear(r.colour(), if k % 2 == 0 { MONO_BULLISH } else { MONO_BEARISH }, 51));
        let (equal, equal_len, equal_threshold, equal_size) = (r.on(), r.at(), r.num(), points(r.at()));
        let (gaps, gap_threshold, gap_secs) = (r.on(), r.on(), r.num() as i64);
        let gap_colours = [clear(r.colour(), MONO_BULLISH, 77), clear(r.colour(), MONO_BEARISH, 77)];
        let gap_extend = r.at();
        let mtf = std::array::from_fn(|_| Mtf { show: r.on(), dash: r.at() as u8, colour: r.colour() });
        let zones = r.on();
        let zone_colours = [clear(r.colour(), MONO_BEARISH, 255), r.colour(), clear(r.colour(), MONO_BULLISH, 255)];
        Settings {
            present, candles, internal, confluence, swing, swings, swing_len, extremes, internal_blocks, swing_blocks, atr_filter, close_mitigation, block_colours,
            equal, equal_len, equal_threshold, equal_size, gaps, gap_threshold, gap_secs, gap_colours, gap_extend, mtf, zones, zone_colours,
        }
    }

    /// Timeframes (in seconds) whose own candles make the output complete.
    pub fn needs(&self) -> Vec<i64> {
        let mut out: Vec<i64> = MTF.iter().zip(&self.mtf).filter(|m| m.1.show).map(|m| m.0 .1).collect();
        if self.gaps && self.gap_secs > 0 {
            out.push(self.gap_secs);
        }
        out
    }
}

const MTF: [(&str, i64); 3] = [("D", 86_400), ("W", 604_800), ("M", 2_592_000)];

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
    /// The bar the box starts on: the middle candle.
    pub bar: usize,
    /// The bar that made it.
    pub made: usize,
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

/// A swing point and its name against the one before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swing {
    pub bar: usize,
    pub price: f64,
    pub high: bool,
    pub name: &'static str,
}

/// The range since the last swing points, stretched by newer extremes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trailing {
    pub top: f64,
    pub bottom: f64,
    /// The bar of the last swing point: where the zones start.
    pub bar: usize,
    pub top_bar: usize,
    pub bottom_bar: usize,
    /// The swing trend that names the extremes strong or weak.
    pub trend: Option<bool>,
}

/// What the script drew, in the order it drew it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Internal(Break),
    Swing(Break),
    Equal(Equal),
    Point(Swing),
}

#[derive(Debug, Default, Clone)]
pub struct Found {
    pub events: Vec<Event>,
    /// Order blocks still standing, newest first.
    pub internal_blocks: Vec<Block>,
    pub swing_blocks: Vec<Block>,
    /// Gaps still open, newest first.
    pub gaps: Vec<Gap>,
    pub trailing: Option<Trailing>,
    /// Per candle: the internal trend it closed in is bullish.
    pub bullish: Vec<bool>,
}

#[derive(Clone, Copy)]
struct Pivot {
    now: f64,
    last: f64,
    bar: usize,
    crossed: bool,
}

/// The script's `getCurrentStructure` for one length: swing points by "legs".
struct Legs {
    size: usize,
    up: bool,
    high: Pivot,
    low: Pivot,
}

impl Legs {
    fn new(size: usize) -> Legs {
        let none = Pivot { now: f64::NAN, last: f64::NAN, bar: 0, crossed: false };
        Legs { size: size.max(1), up: false, high: none, low: none }
    }
    /// A new swing point: Some(true) a high, Some(false) a low.
    fn step(&mut self, b: &[Bar], i: usize) -> Option<bool> {
        let was = self.up;
        let k = i.checked_sub(self.size)?;
        let newer = &b[k + 1..=i];
        if newer.iter().all(|x| b[k].h > x.h) {
            self.up = false;
        } else if newer.iter().all(|x| b[k].l < x.l) {
            self.up = true;
        }
        if self.up == was {
            return None;
        }
        let high = !self.up;
        let (p, price) = if high { (&mut self.high, b[k].h) } else { (&mut self.low, b[k].l) };
        *p = Pivot { now: price, last: p.now, bar: k, crossed: false };
        Some(high)
    }
}

/// Close crossing a level that may move from bar to bar: each side keeps last bar's pair.
#[derive(Default)]
struct Cross(Option<(f64, f64)>);

impl Cross {
    fn check(&mut self, close: f64, level: f64, up: bool) -> bool {
        let before = self.0.replace((close, level));
        before.is_some_and(|(c, l)| level.is_finite() && l.is_finite() && if up { close > level && c <= l } else { close < level && c >= l })
    }
}

/// Pine's `for ... in` keeps counting when an item is removed: the next one waits a bar.
fn sweep<T>(list: &mut Vec<T>, gone: impl Fn(&T) -> bool) {
    let mut j = 0;
    while j < list.len() {
        if gone(&list[j]) {
            list.remove(j);
        }
        j += 1;
    }
}

/// Run the script over all candles.
pub fn find(b: &[Bar], o: &Settings, own: Own) -> Found {
    let n = b.len();
    let mut out = Found::default();
    let tr: Vec<f64> = (0..n)
        .map(|i| if i == 0 { b[0].h - b[0].l } else { (b[i].h - b[i].l).max((b[i].h - b[i - 1].c).abs()).max((b[i].l - b[i - 1].c).abs()) })
        .collect();
    let atr = rma(&tr, 200);
    let mut sum = 0.0;
    // The cumulative mean range divides by the bar's number, which is 0 on the first.
    let volatility: Vec<f64> = if o.atr_filter {
        atr.clone()
    } else {
        tr.iter().enumerate().map(|(i, t)| { sum += t; if i == 0 { f64::INFINITY } else { sum / i as f64 } }).collect()
    };
    // Candles twice as tall as usual count upside down when picking an order block.
    let parsed: Vec<(f64, f64)> = b.iter().zip(&volatility).map(|(x, v)| if x.h - x.l >= 2.0 * v { (x.l, x.h) } else { (x.h, x.l) }).collect();
    // The gaps' timeframe: which chart candle starts which of its candles.
    let higher = if o.gaps && o.gap_secs > higher::step(b) { higher::spans(b, o.gap_secs, own) } else { Vec::new() };
    let (mut next_span, mut share_sum) = (0, 0.0);

    let (mut swing, mut inner, mut equal) = (Legs::new(o.swing_len), Legs::new(5), Legs::new(o.equal_len));
    let (mut swing_trend, mut inner_trend) = (None::<bool>, None::<bool>);
    let mut crosses: [Cross; 4] = Default::default();
    let mut trail = Trailing { top: f64::NAN, bottom: f64::NAN, bar: 0, top_bar: 0, bottom_bar: 0, trend: None };

    for i in 0..n {
        let x = &b[i];
        out.bullish.push(inner_trend == Some(true));
        // updateTrailingExtremes, then what is drawn from it: both before this bar's structure.
        if x.h >= trail.top {
            (trail.top, trail.top_bar) = (x.h, i);
        }
        if x.l <= trail.bottom {
            (trail.bottom, trail.bottom_bar) = (x.l, i);
        }
        if i + 1 == n && trail.top.is_finite() && trail.bottom.is_finite() {
            out.trailing = Some(Trailing { trend: swing_trend, ..trail });
        }
        sweep(&mut out.gaps, |g| if g.bullish { x.l < g.far } else { x.h > g.near });

        if let Some(high) = swing.step(b, i) {
            let p = if high { swing.high } else { swing.low };
            if high {
                (trail.top, trail.top_bar) = (p.now, p.bar);
            } else {
                (trail.bottom, trail.bottom_bar) = (p.now, p.bar);
            }
            trail.bar = p.bar;
            let name = match (high, p.now > p.last, p.now < p.last) {
                (true, true, _) => "HH",
                (true, ..) => "LH",
                (false, _, true) => "LL",
                (false, ..) => "HL",
            };
            out.events.push(Event::Point(Swing { bar: p.bar, price: p.now, high, name }));
        }
        inner.step(b, i);
        let was = (equal.high, equal.low);
        if let Some(high) = equal.step(b, i) {
            let (old, new) = if high { (was.0, equal.high) } else { (was.1, equal.low) };
            if (old.now - new.now).abs() < o.equal_threshold * atr[i] {
                out.events.push(Event::Equal(Equal { from: old.bar, to: new.bar, from_price: old.now, to_price: new.now, high }));
            }
        }

        // displayStructure: internal first, then swing.
        let (swing_high, swing_low) = (swing.high.now, swing.low.now);
        let (up_wick, down_wick) = (x.h - x.c.max(x.o), x.c.min(x.o - x.l));
        for internal in [true, false] {
            let (legs, trend) = if internal { (&mut inner, &mut inner_trend) } else { (&mut swing, &mut swing_trend) };
            for up in [true, false] {
                let p = if up { &mut legs.high } else { &mut legs.low };
                let hit = crosses[if internal { 0 } else { 2 } + usize::from(!up)].check(x.c, p.now, up);
                let same = internal && p.now == if up { swing_high } else { swing_low };
                let filtered = internal && o.confluence && !(if up { up_wick > down_wick } else { up_wick < down_wick });
                if !hit || p.crossed || same || filtered {
                    continue;
                }
                p.crossed = true;
                let from = p.bar;
                let x = Break { from, to: i, level: p.now, bullish: up, choch: *trend == Some(!up) };
                *trend = Some(up);
                out.events.push(if internal { Event::Internal(x) } else { Event::Swing(x) });
                // storeOrderBlock: the extreme candle from the swing point to the one before.
                let pick = (from..i).reduce(|a, k| if (up && parsed[k].1 < parsed[a].1) || (!up && parsed[k].0 > parsed[a].0) { k } else { a });
                let blocks = if internal { &mut out.internal_blocks } else { &mut out.swing_blocks };
                if let Some(k) = pick {
                    if blocks.len() >= 100 {
                        blocks.pop();
                    }
                    blocks.insert(0, Block { bar: k, high: parsed[k].0, low: parsed[k].1, bullish: up });
                }
            }
        }
        let (down, up) = if o.close_mitigation { (x.c, x.c) } else { (x.l, x.h) };
        for blocks in [&mut out.internal_blocks, &mut out.swing_blocks] {
            sweep(blocks, |k| if k.bullish { down < k.low } else { up > k.high });
        }

        // drawFairValueGaps: on a bar that starts a candle of the gaps' timeframe.
        if !o.gaps {
            continue;
        }
        let three = if higher.is_empty() {
            (i >= 1).then(|| (i.checked_sub(2).map(|k| b[k]), b[i - 1], *x, i - 1))
        } else {
            while next_span < higher.len() && higher[next_span].over.is_none_or(|s| s.0 < i) {
                next_span += 1;
            }
            higher.get(next_span).filter(|s| next_span >= 1 && s.over.is_some_and(|v| v.0 == i)).map(|s| {
                let mid = &higher[next_span - 1];
                (next_span.checked_sub(2).map(|k| higher[k].bar), mid.bar, s.bar, mid.over.map_or(0, |v| v.0))
            })
        };
        let Some((first, mid, third, start)) = three else { continue };
        let share = (mid.c - mid.o) / (mid.o * 100.0);
        share_sum += share.abs();
        let threshold = if o.gap_threshold { share_sum / i as f64 * 2.0 } else { 0.0 };
        let Some(first) = first else { continue };
        if third.l > first.h && mid.c > first.h && share > threshold {
            out.gaps.insert(0, Gap { bar: start, made: i, near: third.l, far: first.h, bullish: true });
        }
        if third.h < first.l && mid.c < first.l && -share > threshold {
            out.gaps.insert(0, Gap { bar: start, made: i, near: third.h, far: first.l, bullish: false });
        }
    }
    out
}

/// What is drawn, one entry a line or label. `slot`: in Present mode a new one in a slot
/// takes the place of the one before.
struct Drawn {
    slot: usize,
    art: Art,
}

fn newest(list: Vec<Drawn>, present: bool) -> Vec<Art> {
    let mut kept: Vec<Drawn> = Vec::new();
    for d in list {
        if present {
            kept.retain(|k| k.slot != d.slot);
        }
        kept.push(d);
    }
    let skip = kept.len().saturating_sub(MOST);
    kept.into_iter().skip(skip).map(|d| d.art).collect()
}

fn line(a: (f64, f64), b: (f64, f64), color: Rgba, dash: u8) -> Art {
    Art::Line { a, b, color, width: 1.0, left: false, right: false, dash }
}

fn text(at: (f64, f64), text: &str, ink: Rgba, side: i8, size: f32) -> Art {
    Art::Text { at, text: text.into(), ink, back: None, side, size }
}

fn mark(start: usize, end: usize, top: f64, bottom: f64, bullish: bool, label: &'static str, minor: bool) -> Zone {
    Zone { start, end, top: top.max(bottom), bottom: top.min(bottom), bullish, label, minor, color: None, level: false, fill: false }
}

pub fn output(b: &[Bar], values: &[f64], own: Own) -> Output {
    let n = b.len();
    if n == 0 {
        return Output::default();
    }
    let o = Settings::read(values);
    let f = find(b, &o, own);
    let end = n as f64 - 1.0;
    let mut out = Output::default();
    let (mut lines, mut labels) = (Vec::new(), Vec::new());
    let middle = |a: usize, b: usize| (0.5 * (a + b) as f64).round();
    for e in &f.events {
        match e {
            Event::Internal(x) | Event::Swing(x) => {
                let internal = matches!(e, Event::Internal(_));
                let side = if internal { &o.internal } else { &o.swing };
                if !side.shows(x) {
                    continue;
                }
                let name = if x.choch { "CHoCH" } else { "BOS" };
                let ink = side.colours[usize::from(!x.bullish)];
                let slot = usize::from(!x.bullish) + if internal { 0 } else { 2 };
                lines.push(Drawn { slot, art: line((x.from as f64, x.level), (x.to as f64, x.level), ink, u8::from(internal)) });
                labels.push(Drawn { slot, art: text((middle(x.from, x.to), x.level), name, ink, if x.bullish { 1 } else { -1 }, side.size) });
                out.marks.push(mark(x.from, x.to, x.level, x.level, x.bullish, name, internal));
            }
            Event::Equal(x) if o.equal => {
                let (name, ink) = if x.high { ("EQH", o.swing.colours[1]) } else { ("EQL", o.swing.colours[0]) };
                let slot = 4 + usize::from(x.high);
                lines.push(Drawn { slot, art: line((x.from as f64, x.from_price), (x.to as f64, x.to_price), ink, 2) });
                labels.push(Drawn { slot, art: text((middle(x.from, x.to), x.to_price), name, ink, if x.high { 1 } else { -1 }, o.equal_size) });
                out.marks.push(mark(x.from, x.to, x.from_price, x.to_price, !x.high, name, true));
            }
            Event::Point(x) if o.swings => {
                let ink = o.swing.colours[usize::from(x.high)];
                labels.push(Drawn { slot: 6 + usize::from(x.high), art: text((x.bar as f64, x.price), x.name, ink, if x.high { 1 } else { -1 }, SMALL) });
                out.marks.push(mark(x.bar, x.bar, x.price, x.price, !x.high, x.name, false));
            }
            _ => {}
        }
    }
    let lines = newest(lines, o.present);
    let labels = newest(labels, o.present);

    for (blocks, show, colours, internal) in [(&f.swing_blocks, o.swing_blocks, 2, false), (&f.internal_blocks, o.internal_blocks, 0, true)] {
        for k in blocks.iter().take(show.unwrap_or(0)) {
            let c = o.block_colours[colours + usize::from(!k.bullish)];
            out.art.push(Art::Box { a: (k.bar as f64, k.high), b: (end + EDGE, k.low), fill: Some(c), border: (!internal).then_some(c), text: String::new(), ink: c, halign: 0, size: SMALL });
            out.marks.push(mark(k.bar, n - 1, k.high, k.low, k.bullish, "OB", internal));
        }
    }
    for g in f.gaps.iter().rev() {
        let c = o.gap_colours[usize::from(!g.bullish)];
        let mid = (g.near + g.far) / 2.0;
        let right = (g.made + o.gap_extend) as f64;
        for (top, bottom) in [(g.near, mid), (mid, g.far)] {
            out.art.push(Art::Box { a: (g.bar as f64, top), b: (right, bottom), fill: Some(c), border: Some(c), text: String::new(), ink: c, halign: 0, size: SMALL });
        }
        out.marks.push(mark(g.bar, (g.made + o.gap_extend).min(n - 1), g.near, g.far, g.bullish, "FVG", false));
    }
    if let Some(t) = f.trailing {
        if o.zones {
            let (top, bottom, from) = (t.top, t.bottom, t.bar);
            let mix = |a: f64| a * top + (1.0 - a) * bottom;
            let half = middle(from, n - 1);
            let bands = [("Premium", top, mix(0.95), half, top, 1), ("Equilibrium", mix(0.525), mix(0.475), end, mix(0.5), 2), ("Discount", mix(0.05), bottom, half, bottom, -1)];
            for ((name, hi, lo, at, level, side), c) in bands.into_iter().zip(o.zone_colours) {
                out.art.push(Art::Box { a: (from as f64, hi), b: (end, lo), fill: Some([c[0], c[1], c[2], 51]), border: None, text: String::new(), ink: c, halign: 0, size: SMALL });
                out.art.push(text((at, level), name, c, side, SMALL));
                out.marks.push(mark(from, n - 1, hi, lo, name == "Discount", name, false));
            }
        }
        if o.extremes {
            let high = if t.trend == Some(false) { "Strong High" } else { "Weak High" };
            let low = if t.trend == Some(true) { "Strong Low" } else { "Weak Low" };
            for (name, bar, price, side, ink) in [(high, t.top_bar, t.top, 1, o.swing.colours[1]), (low, t.bottom_bar, t.bottom, -1, o.swing.colours[0])] {
                out.art.push(line((bar as f64, price), (end + 20.0, price), ink, 0));
                out.art.push(text((end + 20.0, price), name, ink, side, TINY));
                out.marks.push(mark(bar, n - 1, price, price, side < 0, name, false));
            }
        }
    }
    out.art.extend(lines);
    out.art.extend(labels);
    let chart = higher::step(b);
    for ((name, secs), m) in MTF.into_iter().zip(o.mtf).filter(|m| m.1.show && chart <= m.0 .1) {
        // The chart's own timeframe gives the last closed candle, a lower one the period before.
        let (bar, over) = if chart == secs {
            let k = n.saturating_sub(2);
            (b[k], Some((k, k)))
        } else {
            let spans = higher::spans(b, secs, own);
            let Some(s) = spans.len().checked_sub(2).map(|k| spans[k]) else { continue };
            (s.bar, s.over)
        };
        let (a, z) = over.unwrap_or((0, 0));
        let high = (a..=z).reduce(|x, k| if b[k].h > b[x].h { k } else { x }).unwrap_or(0);
        let low = (a..=z).reduce(|x, k| if b[k].l < b[x].l { k } else { x }).unwrap_or(0);
        for (letter, from, price) in [("H", high, bar.h), ("L", low, bar.l)] {
            out.art.push(line((from as f64, price), (end + 20.0, price), m.colour, m.dash));
            out.art.push(text((end + 20.0, price), &format!("P{name}{letter}"), m.colour, 2, SMALL));
        }
    }
    if o.candles {
        out.art.push(Art::Candles(f.bullish.iter().map(|&up| Some(o.swing.colours[usize::from(!up)])).collect()));
    }
    out
}
