//! Tick and second candles, built from single price changes. Where the broker or exchange keeps
//! no tick history, the changes seen while OpenView runs are kept in small files, so that these
//! charts have a past next time.

use crate::core::{is_ticks, join, opens, parts, Bar, Source, Symbol};
use crate::feed::{Event, Key};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// One price change: when, at what price, and how much was traded (1 where that is not told).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    pub ms: i64,
    pub p: f64,
    pub v: f64,
}

impl Tick {
    fn bar(self) -> Bar {
        Bar { t: self.ms.div_euclid(1000), o: self.p, h: self.p, l: self.p, c: self.p, v: self.v }
    }
}

/// Changes kept in memory for a market, for a chart opened later.
const KEEP: usize = 100_000;

/// The candles of one timeframe, grown at both ends.
#[derive(Clone)]
struct Fold {
    tf: usize,
    head: Bar,
    tail: Bar,
    /// Changes in the first and in the last candle.
    head_n: usize,
    tail_n: usize,
    count: usize,
}

impl Fold {
    fn new(tf: usize) -> Fold {
        let none = Tick { ms: 0, p: 0.0, v: 0.0 }.bar();
        Fold { tf, head: none, tail: none, head_n: 0, tail_n: 0, count: 0 }
    }

    /// How many changes make a candle; None where the clock decides.
    fn size(&self) -> Option<usize> {
        is_ticks(self.tf).then(|| parts(self.tf).1 as usize)
    }

    /// Newer changes. The answer begins with the last candle as it was, brought up to date.
    fn newer(&mut self, ticks: &[Tick]) -> Vec<Bar> {
        let size = self.size();
        let mut out: Vec<Bar> = (self.count > 0).then_some(self.tail).into_iter().collect();
        for k in ticks {
            let b = k.bar();
            let t = opens(self.tf, b.t);
            let same = match size {
                Some(n) => self.tail_n < n,
                None => self.tail.t >= t,
            };
            if self.count > 0 && same {
                self.tail = join(self.tail, b);
                self.tail_n += 1;
                *out.last_mut().unwrap() = self.tail;
            } else {
                self.tail = Bar { t, ..b };
                self.tail_n = 1;
                self.count += 1;
                out.push(self.tail);
            }
            if self.count == 1 {
                (self.head, self.head_n) = (self.tail, self.tail_n);
            }
        }
        out
    }

    /// Older changes. Says how many of the first candles the answer replaces: 1 when the oldest
    /// one was not whole yet.
    fn older(&mut self, ticks: &[Tick]) -> (usize, Vec<Bar>) {
        if ticks.is_empty() {
            return (0, Vec::new());
        }
        let mut out: Vec<Bar> = Vec::new();
        let mut first = 0;
        let mut rest = ticks;
        let mut whole = None;
        if let Some(n) = self.size() {
            // Counted back from the oldest candle, so that the newer ones stay as they are.
            let take = if self.count == 0 { 0 } else { (n - self.head_n.min(n)).min(rest.len()) };
            let (before, last) = rest.split_at(rest.len() - take);
            whole = last.iter().map(|k| k.bar()).reduce(join);
            rest = before;
            first = rest.len() % n;
            self.head_n += take;
        }
        let mut in_first = 0;
        for (i, k) in rest.iter().enumerate() {
            let b = k.bar();
            let t = opens(self.tf, b.t);
            let fresh = match self.size() {
                Some(n) => i == 0 || i >= first && (i - first) % n == 0,
                None => out.last().is_none_or(|l| l.t != t),
            };
            if fresh {
                out.push(Bar { t, ..b });
            } else {
                let last = out.last_mut().unwrap();
                *last = join(*last, b);
            }
            in_first += usize::from(out.len() == 1);
        }
        // The newest of the older candles may be the start of the oldest one here.
        if self.size().is_none() && self.count > 0 && out.last().is_some_and(|l| l.t == self.head.t) {
            whole = out.pop();
        }
        let was = self.count;
        let mut replaced = 0;
        if let Some(b) = whole {
            self.head = join(b, self.head);
            out.push(self.head);
            replaced = 1;
            if was == 1 {
                (self.tail, self.tail_n) = (self.head, self.head_n);
            }
        }
        self.count += out.len() - replaced;
        if out.len() > replaced {
            self.head = out[0];
            self.head_n = in_first;
            if was == 0 {
                self.tail = out[out.len() - 1];
                self.tail_n = match self.size() {
                    Some(n) if out.len() > 1 || in_first == n => n,
                    _ => in_first,
                };
            }
        }
        (replaced, out)
    }
}

struct Chart {
    fold: Fold,
    depth: usize,
    /// Everything since this moment is in it.
    covered: i64,
    used: usize,
    told: bool,
}

/// A request for changes older than `before`, over about `span` seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask {
    /// Unix milliseconds; None for the newest there are.
    pub before: Option<i64>,
    pub span: i64,
}

/// The price changes of one market and the charts made of them.
pub struct Book {
    symbol: Symbol,
    charts: Vec<Chart>,
    raw: VecDeque<Tick>,
    /// `raw` is whole since this moment. None before the first answer.
    since: Option<i64>,
    /// Live changes that came before the first answer.
    early: Vec<Tick>,
    /// When the past read here ends: live changes up to then are already in it.
    seam: Option<i64>,
    asked: Option<Instant>,
    span: i64,
    empty: i64,
    ended: bool,
    store: Option<Store>,
    path: Option<PathBuf>,
    /// Changes read for each 1000 candles asked for, at the most.
    budget: usize,
}

/// A source quiet for this long before a moment has nothing older.
const QUIET: i64 = 10 * 86_400;

impl Book {
    pub fn new(symbol: Symbol, path: Option<PathBuf>, budget: usize) -> Book {
        Book { symbol, charts: Vec::new(), raw: VecDeque::new(), since: None, early: Vec::new(), seam: None, asked: None, span: 900, empty: 0, ended: false, store: None, path, budget }
    }

    /// Which charts to keep, with how many candles each.
    pub fn want(&mut self, charts: &[(usize, usize)]) -> Vec<Event> {
        self.charts.retain(|c| charts.iter().any(|w| w.0 == c.fold.tf));
        for &(tf, depth) in charts {
            if let Some(c) = self.charts.iter_mut().find(|c| c.fold.tf == tf) {
                c.depth = c.depth.max(depth);
                continue;
            }
            self.charts.push(Chart { fold: Fold::new(tf), depth, covered: self.since.unwrap_or(i64::MAX), used: 0, told: false });
        }
        let mut out = Vec::new();
        if self.since.is_some() {
            let raw: Vec<Tick> = if self.charts.iter().any(|c| !c.told) { self.raw.iter().copied().collect() } else { Vec::new() };
            for c in self.charts.iter_mut().filter(|c| !c.told) {
                if self.store.is_some() {
                    // What the file holds goes further back than memory.
                    let kept = self.path.as_deref().map(read).unwrap_or_default();
                    let from = raw.first().map_or(i64::MAX, |k| k.ms);
                    let (_, mut bars) = c.fold.older(&kept[..kept.partition_point(|k| k.ms < from)]);
                    let live = c.fold.newer(&raw);
                    bars.truncate(bars.len().saturating_sub(1));
                    bars.extend(live);
                    c.told = !bars.is_empty();
                    out.push(history(&self.symbol, c.fold.tf, bars));
                } else {
                    let (_, bars) = c.fold.older(&raw);
                    c.used = raw.len();
                    c.told = !bars.is_empty();
                    out.push(history(&self.symbol, c.fold.tf, bars));
                }
            }
        }
        out
    }

    pub fn idle(&self) -> bool {
        self.charts.is_empty()
    }
    pub fn recording(&self) -> bool {
        self.store.is_some()
    }

    fn lacking(&self, c: &Chart) -> bool {
        c.fold.count < c.depth && c.used < self.budget * c.depth.div_ceil(1000)
    }

    /// The next older stretch to read, if a chart lacks candles and nothing is on its way.
    pub fn ask(&mut self) -> Option<Ask> {
        if self.ended || self.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            return None;
        }
        let c = self.charts.iter().find(|c| self.lacking(c))?;
        self.asked = Some(Instant::now());
        Some(Ask { before: (c.covered < i64::MAX).then_some(c.covered), span: self.span })
    }

    /// The last request failed; it is made again.
    pub fn failed(&mut self) {
        self.asked = None;
    }

    /// The answer: what changed from `from` up to `before`. `end` when nothing older exists.
    pub fn older(&mut self, before: Option<i64>, from: i64, ticks: &[Tick], end: bool) -> Vec<Event> {
        self.asked = None;
        let edge = before.unwrap_or(i64::MAX);
        let mut out = Vec::new();
        if ticks.is_empty() {
            self.empty += self.span;
            self.span *= 4;
        } else {
            self.empty = 0;
            // Enough for quick answers, whatever the market's pace.
            self.span = match ticks.len() {
                0..=5_000 => self.span * 3,
                5_001..=40_000 => self.span,
                _ => self.span / 2,
            }
            .clamp(60, QUIET);
        }
        self.ended = end || self.empty > QUIET;
        for c in self.charts.iter_mut().filter(|c| c.covered == edge) {
            let (replaced, bars) = c.fold.older(ticks);
            c.covered = from;
            c.used += ticks.len();
            if bars.is_empty() {
                continue;
            }
            let key: Key = (self.symbol.clone(), c.fold.tf);
            out.push(if c.told { Event::Older(key, replaced, bars) } else { Event::History(key, bars) });
            c.told = true;
        }
        if self.since.unwrap_or(i64::MAX) == edge && self.raw.len() + ticks.len() <= KEEP {
            ticks.iter().rev().for_each(|k| self.raw.push_front(*k));
            self.since = Some(from);
        }
        self.since.get_or_insert(from);
        if self.seam.is_none() {
            self.seam = ticks.last().map(|k| k.ms);
        }
        if self.ended && self.raw.is_empty() && self.store.is_none() {
            out.extend(self.record());
        }
        let early = std::mem::take(&mut self.early);
        out.extend(self.live(&early));
        out
    }

    /// The source has no tick history at all: go on from the file, and add to it from now on.
    fn record(&mut self) -> Vec<Event> {
        let Some(path) = self.path.clone() else { return Vec::new() };
        let kept = read(&path);
        self.seam = kept.last().map(|k| k.ms);
        let mut out = Vec::new();
        for c in &mut self.charts {
            let (_, bars) = c.fold.older(&kept);
            c.told = !bars.is_empty();
            let key = (self.symbol.clone(), c.fold.tf);
            out.push(if bars.is_empty() { Event::NoData(key, crate::errors::NO_TICKS.into()) } else { Event::History(key, bars) });
        }
        self.store = Store::open(&path, kept.len());
        self.raw.extend(&kept[kept.len().saturating_sub(KEEP)..]);
        out
    }

    /// Changes as they happen, oldest first.
    pub fn live(&mut self, ticks: &[Tick]) -> Vec<Event> {
        if self.since.is_none() {
            self.early.extend_from_slice(ticks);
            // The answer is late: newer ones matter more.
            let over = self.early.len().saturating_sub(KEEP);
            self.early.drain(..over);
            return Vec::new();
        }
        let after = self.seam.unwrap_or(i64::MIN);
        let fresh = &ticks[ticks.partition_point(|k| k.ms <= after)..];
        if fresh.is_empty() {
            return Vec::new();
        }
        self.raw.extend(fresh);
        if self.raw.len() > KEEP + KEEP / 10 {
            let over = self.raw.len() - KEEP;
            self.raw.drain(..over);
            self.since = self.raw.front().map(|k| k.ms);
        }
        if let Some(s) = &mut self.store {
            s.add(fresh);
        }
        let symbol = &self.symbol;
        self.charts
            .iter_mut()
            .map(|c| {
                let bars = c.fold.newer(fresh);
                let key = (symbol.clone(), c.fold.tf);
                if std::mem::replace(&mut c.told, true) { Event::Extend(key, bars) } else { Event::History(key, bars) }
            })
            .collect()
    }
}

fn history(symbol: &Symbol, tf: usize, bars: Vec<Bar>) -> Event {
    let key = (symbol.clone(), tf);
    if bars.is_empty() { Event::NoData(key, crate::errors::NO_TICKS.into()) } else { Event::History(key, bars) }
}

// ---------------------------------------------------------------- the files

/// Bytes of one change on disk: time, price, amount.
const ROW: usize = 20;
/// A file is cut to `CUT` changes once it holds `FULL`: 10 MB at the most.
const FULL: usize = 500_000;
const CUT: usize = 300_000;
/// Markets recorded at the same time; the one unused for longest makes room.
const FILES: usize = 12;

/// Where the recordings are.
pub fn dir() -> PathBuf {
    let state = std::env::var_os("OPENVIEW_STATE").map(PathBuf::from).unwrap_or_else(crate::state::State::path);
    state.parent().map(PathBuf::from).unwrap_or_default().join("ticks")
}

/// The file for a market. `place` is the broker's server or the exchange: the same name at
/// another broker is another price.
pub fn file(dir: &Path, place: &str, symbol: &str) -> PathBuf {
    let safe = |s: &str| {
        s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"._#-".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect::<String>()
    };
    dir.join(format!("{}~{}.ticks", safe(place), safe(symbol)))
}

/// The markets recorded at `place`.
pub fn recorded(dir: &Path, place: &str) -> Vec<String> {
    let mark = file(dir, place, "");
    let mark = mark.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = |f: String| -> Option<String> {
        let coded = f.strip_suffix(".ticks")?.strip_prefix(&mark)?.as_bytes();
        let (mut out, mut i) = (Vec::new(), 0);
        while i < coded.len() {
            if coded[i] == b'%' {
                out.push(u8::from_str_radix(std::str::from_utf8(coded.get(i + 1..i + 3)?).ok()?, 16).ok()?);
                i += 3;
            } else {
                out.push(coded[i]);
                i += 1;
            }
        }
        String::from_utf8(out).ok()
    };
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| name(f.file_name().to_string_lossy().into_owned())).collect()
}

/// Every whole change in a file, in order of time.
fn read(path: &Path) -> Vec<Tick> {
    let mut bytes = Vec::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take((FULL * 2 * ROW) as u64).read_to_end(&mut bytes);
    }
    let mut out: Vec<Tick> = Vec::with_capacity(bytes.len() / ROW);
    for r in bytes.chunks_exact(ROW) {
        let eight = |i: usize| <[u8; 8]>::try_from(&r[i..i + 8]).unwrap();
        let k = Tick { ms: i64::from_le_bytes(eight(0)), p: f64::from_le_bytes(eight(8)), v: f32::from_le_bytes(r[16..20].try_into().unwrap()).into() };
        // A file damaged by a power cut must not break the chart.
        if k.p.is_finite() && k.v.is_finite() && k.p > 0.0 && k.ms > 0 && out.last().is_none_or(|l| l.ms <= k.ms) {
            out.push(k);
        }
    }
    out
}

fn bytes(ticks: &[Tick]) -> Vec<u8> {
    ticks.iter().flat_map(|k| k.ms.to_le_bytes().into_iter().chain(k.p.to_le_bytes()).chain((k.v as f32).to_le_bytes())).collect()
}

struct Store {
    path: PathBuf,
    waiting: Vec<Tick>,
    held: usize,
    wrote: Instant,
}

impl Store {
    fn open(path: &Path, held: usize) -> Option<Store> {
        let dir = path.parent()?;
        std::fs::create_dir_all(dir).ok()?;
        if !path.exists() {
            let mut files: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "ticks")).filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
            files.sort();
            let over = (files.len() + 1).saturating_sub(FILES);
            for (_, old) in files.iter().take(over) {
                let _ = std::fs::remove_file(old);
            }
            std::fs::write(path, []).ok()?;
        }
        // Whole rows only, should the last write have been cut short.
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
            let len = f.metadata().map_or(0, |m| m.len());
            let _ = f.set_len(len - len % ROW as u64);
        }
        Some(Store { path: path.into(), waiting: Vec::new(), held, wrote: Instant::now() })
    }

    fn add(&mut self, ticks: &[Tick]) {
        self.waiting.extend_from_slice(ticks);
        if self.waiting.len() >= 2_000 || self.wrote.elapsed() > Duration::from_secs(10) {
            self.flush();
        }
    }

    fn flush(&mut self) {
        self.wrote = Instant::now();
        let new = std::mem::take(&mut self.waiting);
        if new.is_empty() {
            return;
        }
        self.held += new.len();
        if self.held <= FULL {
            let file = std::fs::OpenOptions::new().append(true).create(true).open(&self.path);
            let _ = file.and_then(|mut f| f.write_all(&bytes(&new)));
            return;
        }
        let mut all = read(&self.path);
        all.extend(new);
        let kept = &all[all.len().saturating_sub(CUT)..];
        self.held = kept.len();
        let tmp = self.path.with_extension("tmp");
        let _ = std::fs::write(&tmp, bytes(kept)).and_then(|_| std::fs::rename(&tmp, &self.path));
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Files of an exchange whose own history is short.
pub fn exchange_file(symbol: &str) -> PathBuf {
    file(&dir(), &format!("{:?}", Source::Binance), symbol)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::read_timeframe;

    fn ticks(n: usize) -> Vec<Tick> {
        (0..n).map(|i| Tick { ms: 1_700_000_000_000 + i as i64 * 370, p: 100.0 + (i as f64 / 9.0).sin(), v: 1.0 }).collect()
    }

    /// Applies events as the app does.
    fn apply(bars: &mut Vec<Bar>, events: Vec<Event>, tf: usize) {
        for e in events {
            match e {
                Event::History(k, b) if k.1 == tf => *bars = b,
                Event::Older(k, n, b) if k.1 == tf => drop(bars.splice(..n, b)),
                Event::Extend(k, b) if k.1 == tf => {
                    bars.pop();
                    bars.extend(b);
                }
                _ => {}
            }
        }
    }

    fn market() -> Symbol {
        Symbol::new(Source::Mt5, "GOLD.i#")
    }

    #[test]
    fn grows_at_both_ends_without_losing_a_change() {
        let all = ticks(1000);
        for text in ["1T", "10T", "100T", "1s", "5s", "7s", "30s"] {
            let tf = read_timeframe(text).unwrap();
            let mut book = Book::new(market(), None, 1_000_000);
            let mut bars = Vec::new();
            apply(&mut bars, book.want(&[(tf, 1000)]), tf);
            // Live ones that overlap the first answer.
            apply(&mut bars, book.live(&all[690..703]), tf);
            assert_eq!(book.ask().unwrap().before, None);
            let mut before = None;
            for (a, b) in [(601, 700), (587, 601), (583, 587), (110, 583), (0, 110)] {
                apply(&mut bars, book.older(before, all[a].ms, &all[a..b], a == 0), tf);
                before = Some(all[a].ms);
                if a == 587 {
                    for k in all[703..].chunks(13) {
                        apply(&mut bars, book.live(k), tf);
                    }
                }
            }
            assert_eq!(bars.iter().map(|b| b.v).sum::<f64>(), 1000.0, "{text}: every change once");
            assert!(bars.windows(2).all(|w| w[0].t <= w[1].t), "{text}");
            assert_eq!((bars[0].o, bars.last().unwrap().c), (all[0].p, all[999].p), "{text}");
            if is_ticks(tf) {
                let n = parts(tf).1 as f64;
                assert!(bars[1..bars.len() - 1].iter().all(|b| b.v == n), "{text}: whole candles");
            } else {
                let mut fold = Fold::new(tf);
                assert_eq!(bars, fold.older(&all).1, "{text}: as built in one go");
                assert!(bars.windows(2).all(|w| w[0].t < w[1].t));
            }
        }
    }

    #[test]
    fn a_second_chart_starts_from_memory() {
        let all = ticks(500);
        let (one, five) = (read_timeframe("1T").unwrap(), read_timeframe("5s").unwrap());
        let mut book = Book::new(market(), None, 1_000_000);
        book.want(&[(one, 100)]);
        assert!(book.ask().is_some());
        assert!(book.ask().is_none(), "one request at a time");
        book.older(None, all[0].ms, &all, false);
        let got = book.want(&[(one, 100), (five, 1000)]);
        assert!(matches!(&got[..], [Event::History(k, b)] if k.1 == five && b.iter().map(|b| b.v).sum::<f64>() == 500.0));
        assert_eq!(book.ask().unwrap().before, Some(all[0].ms), "and asks for what it lacks");
    }

    #[test]
    fn records_where_the_broker_has_no_history() {
        let dir = std::env::temp_dir().join(format!("openview-ticks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = file(&dir, "Demo Server/1", "GOLD.i#");
        let tf = read_timeframe("10T").unwrap();
        let all = ticks(100);
        let start = || {
            let mut book = Book::new(market(), Some(path.clone()), 1_000_000);
            book.want(&[(tf, 1000)]);
            let mut last = Vec::new();
            for _ in 0..9 {
                match book.ask() {
                    Some(a) => last = book.older(a.before, a.before.unwrap_or(all[0].ms) - a.span * 1000, &[], false),
                    None => break,
                }
            }
            assert!(book.recording());
            (book, last)
        };
        let (mut book, said) = start();
        assert!(matches!(&said[..], [Event::NoData(..)]), "it says why it is empty");
        assert!(matches!(&book.live(&all[..60])[..], [Event::History(_, b)] if b.len() == 6));
        drop(book);
        assert_eq!(recorded(&dir, "Demo Server/1"), ["GOLD.i#"]);
        assert!(recorded(&dir, "Demo Server/2").is_empty(), "another broker, another price");
        // Next time the past is there; a file cut short by a crash loses only its last row.
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(&[1, 2, 3]).unwrap();
        let (mut book, said) = start();
        assert!(matches!(&said[..], [Event::History(_, b)] if b.len() == 6));
        assert!(matches!(&book.live(&all[55..100])[..], [Event::Extend(_, b)] if b.len() == 5), "nothing twice");
        drop(book);
        assert_eq!(read(&path), all);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_stay_small() {
        let dir = std::env::temp_dir().join(format!("openview-ticks-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for k in 0..FILES + 3 {
            drop(Store::open(&file(&dir, "x", &format!("S{k}")), 0));
        }
        assert_eq!(recorded(&dir, "x").len(), FILES);
        let path = file(&dir, "x", "BIG");
        let mut s = Store::open(&path, 0).unwrap();
        for part in ticks(FULL + 10).chunks(100_000) {
            s.add(part);
        }
        drop(s);
        assert!(std::fs::metadata(&path).unwrap().len() as usize <= FULL * ROW);
        assert_eq!(read(&path).last().unwrap().ms, ticks(FULL + 10).last().unwrap().ms, "the newest are kept");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
