//! MetaTrader 5: runs the Python helper, turns its lines into events and sends it requests.

use crate::core::{built_from, merge, resample, secs, Bar, Source, Symbol};
use crate::feed::{Event, Out, Want};
use crate::ticks::{self, Book, Tick};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub login: u64,
    pub server: String,
    /// The account holder's name, as the terminal shows it.
    pub name: String,
    pub currency: String,
    pub leverage: u64,
    pub balance: f64,
    pub equity: f64,
    pub margin: f64,
    pub free: f64,
    pub profit: f64,
    pub demo: bool,
    /// False while Algo Trading is off in the terminal or the account forbids it.
    pub trade_allowed: bool,
    /// The broker's day number and what was closed during it.
    pub day: i64,
    pub day_closed: f64,
    /// Last ping to the broker's server, in milliseconds.
    pub ping: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Position {
    pub ticket: u64,
    pub symbol: String,
    pub buy: bool,
    pub volume: f64,
    pub open: f64,
    pub now: f64,
    /// 0 means none.
    pub sl: f64,
    pub tp: f64,
    pub profit: f64,
    pub swap: f64,
    pub time: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deal {
    pub ticket: u64,
    pub position: u64,
    pub symbol: String,
    pub buy: bool,
    /// True when the deal opened a position.
    pub entry: bool,
    pub volume: f64,
    pub price: f64,
    pub profit: f64,
    pub commission: f64,
    pub swap: f64,
    pub time: i64,
    /// Why the terminal made it: 4 a stop loss, 5 a take profit.
    #[serde(default)]
    pub reason: u8,
}

/// What the helper says of a request that found its work already done; not a failure.
pub const UNCHANGED: &str = "already set";
pub const GONE: &str = "already closed";

/// The mark OpenView puts on its own orders.
pub const MAGIC: u64 = 560_142;

/// A limit or stop order waiting at the broker.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Resting {
    pub ticket: u64,
    pub symbol: String,
    pub buy: bool,
    /// True for a stop order, false for a limit order.
    pub stop: bool,
    pub volume: f64,
    pub price: f64,
    pub sl: f64,
    pub tp: f64,
    pub magic: u64,
    /// When it was placed.
    pub time: i64,
}

/// What an order would take, as the terminal works it out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cost {
    pub symbol: String,
    pub buy: bool,
    pub volume: f64,
    /// None when the terminal cannot say.
    pub margin: Option<f64>,
}

/// What the broker says about a symbol.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spec {
    pub name: String,
    /// The broker's folder, such as `Forex\Majors\EURUSD`.
    pub path: String,
    pub desc: String,
    pub digits: u8,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// In the terminal's Market Watch.
    pub watch: bool,
    /// Quoted, but the broker takes no orders in it.
    pub quote_only: bool,
    /// Whether prices still come in; None while that is not known.
    pub live: Option<bool>,
}

impl Spec {
    pub fn offer(&self) -> crate::core::Offer<'_> {
        crate::core::Offer { name: &self.name, path: &self.path, live: self.live, quote_only: self.quote_only, watched: self.watch }
    }
    /// The nearest volume the broker accepts.
    pub fn clamp(&self, volume: f64) -> f64 {
        let step = if self.step > 0.0 { self.step } else { 0.01 };
        let v = (volume / step).round() * step;
        // Rounding again removes the float tail of the multiplication.
        (v.clamp(self.min.max(step), if self.max > 0.0 { self.max } else { f64::MAX }) * 1e8).round() / 1e8
    }
}

/// What the person lets OpenView do with MetaTrader. With both off no helper runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switches {
    pub charts: bool,
    pub trading: bool,
}

impl Default for Switches {
    fn default() -> Self {
        Switches { charts: true, trading: true }
    }
}

impl Switches {
    pub fn any(self) -> bool {
        self.charts || self.trading
    }
}

/// Who asks for an order: the person or an agent, or a closing rule the person set before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Person,
    Rule,
}

pub const TRADING_OFF: &str = "Trading is off. Turn it on in Settings, MetaTrader.";
pub const CHARTS_OFF: &str = "MT5 charts are off. Turn them on in Settings, MetaTrader.";
pub const LOCKED: &str = "OpenView is locked. Unlock it with the PIN first.";

/// What every order has to pass on its way out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    pub mt5: Switches,
    pub locked: bool,
}

impl Gate {
    pub fn refuses(self, by: By) -> Option<&'static str> {
        if !self.mt5.trading {
            Some(TRADING_OFF)
        } else {
            (self.locked && by == By::Person).then_some(LOCKED)
        }
    }
}

/// A trading request. Sent once; never repeated.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// `deviation`: the most the price may move against it, in points; None is the usual 20.
    Market { symbol: String, buy: bool, volume: f64, sl: f64, tp: f64, deviation: Option<u32> },
    /// `volume` 0 closes all of it.
    Close { ticket: u64, volume: f64 },
    Modify { ticket: u64, sl: f64, tp: f64 },
    /// A limit (`stop` false) or stop order that waits for `price`.
    Pending { symbol: String, buy: bool, stop: bool, volume: f64, price: f64, sl: f64, tp: f64 },
    /// Remove a waiting order.
    Cancel { ticket: u64 },
    /// Another price for a waiting order; `stop` may turn it from a limit into a stop order.
    Move { ticket: u64, price: f64, stop: bool },
}

pub enum Msg {
    Want(Want),
    Switches(Switches),
    /// The last is the login and server of the account the app showed when it was sent.
    Order(u64, Order, (u64, String)),
    History(u32),
    /// Show a symbol in the terminal's Market Watch, or take it out.
    Select(String, bool),
    /// Read the broker's symbols again now.
    Symbols,
    /// Work out what an order would take: symbol, buy, volume, price (0 for the price now).
    Cost(String, bool, f64, f64),
    /// How many orders the person may soon send at once.
    Hands(usize),
    /// Log the terminal in to another account. An empty password takes the one the terminal saved.
    Login { login: u64, server: String, password: String },
}

/// The candle lengths MetaTrader has itself.
pub const NATIVE: [i64; 21] = [60, 120, 180, 240, 300, 360, 600, 720, 900, 1200, 1800, 3600, 7200, 10800, 14400, 21600, 28800, 43200, 86400, 604_800, 2_592_000];
/// Candles per chart unless the person scrolls back further.
const BARS: usize = 1000;
/// Price changes read for each 1000 candles asked for.
const BUDGET: usize = 300_000;

/// Which helper a line is for: the quick one with the prices, or the one that reads history.
#[derive(Clone, Copy, Debug, PartialEq)]
enum To {
    Quick,
    Slow,
}

/// What the helpers sent and what the app wants, brought together: candles of any length from
/// those MetaTrader has, tick charts, and which account all of it belongs to.
#[derive(Default)]
struct Mixer {
    /// What is read from the terminal, and what the app asked for: less with charts off.
    want: Want,
    asked: Want,
    /// Charts are switched off.
    dark: bool,
    account: Option<(u64, String)>,
    /// By symbol and MetaTrader's candle length: the timeframes made from it.
    made: BTreeMap<(String, i64), Vec<usize>>,
    /// Candles held for the timeframes MetaTrader does not have.
    parts: HashMap<(String, i64), Vec<Bar>>,
    /// The newest candles seen live, for a history that was read a moment before them.
    fresh: HashMap<(String, i64), Vec<Bar>>,
    loaded: HashSet<(String, i64)>,
    /// Candles already read once, but wanted again for a timeframe just added.
    again: HashSet<(String, i64)>,
    books: BTreeMap<String, Book>,
    /// The day's opening price, and the last quote.
    opens: HashMap<String, f64>,
    quotes: HashMap<String, (f64, f64)>,
    /// Tickets and volumes of the open trades: when they change, there are new deals.
    held: Vec<(u64, u64)>,
    /// Whether the terminal is there and logged in; None before the quick helper said so.
    up: Option<bool>,
    dir: PathBuf,
}

impl Mixer {
    fn new(dir: PathBuf) -> Mixer {
        Mixer { dir, ..Mixer::default() }
    }

    fn wanted(&mut self, want: Want) -> (Vec<Event>, Vec<(To, Value)>) {
        self.asked = want;
        self.want = if self.dark {
            // One price stays: it tells the broker's day, which the daily loss limit goes by.
            let clock = self.asked.watch.iter().chain(self.asked.charts.iter().map(|k| &k.0)).find(|s| s.src == Source::Mt5);
            Want { watch: clock.cloned().into_iter().collect(), ..Want::default() }
        } else {
            self.asked.clone()
        };
        let before = std::mem::take(&mut self.made);
        let mut ticked: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
        for (s, tf) in self.want.charts.iter().filter(|k| k.0.src == Source::Mt5) {
            match built_from(*tf, &NATIVE) {
                Some(base) => self.made.entry((s.name.clone(), base)).or_default().push(*tf),
                None => ticked.entry(s.name.clone()).or_default().push((*tf, self.depth(s, *tf))),
            }
        }
        for (key, tfs) in &self.made {
            if before.get(key).is_some_and(|was| tfs.iter().any(|tf| !was.contains(tf))) {
                self.again.insert(key.clone());
            }
        }
        let made = &self.made;
        self.loaded.retain(|k| made.contains_key(k));
        self.fresh.retain(|k, _| made.contains_key(k));
        self.parts.retain(|k, _| made.contains_key(k));
        // A market once recorded goes on being recorded; the others stop.
        if let Some((_, server)) = self.account.as_ref().filter(|_| !self.dark) {
            for name in ticks::recorded(&self.dir, server) {
                ticked.entry(name).or_default();
            }
        }
        if self.dark {
            self.books.clear();
        }
        self.books.retain(|n, b| ticked.contains_key(n) || b.recording());
        let mut events = Vec::new();
        if let Some((_, server)) = &self.account {
            for (name, charts) in ticked {
                let book = self.books.entry(name.clone()).or_insert_with(|| Book::new(Symbol::new(Source::Mt5, &name), Some(ticks::file(&self.dir, server, &name)), BUDGET));
                events.extend(book.want(&charts));
            }
        }
        (events, self.lines())
    }

    /// Charts switched on or off.
    fn show(&mut self, charts: bool) -> (Vec<Event>, Vec<(To, Value)>) {
        self.dark = !charts;
        let (mut events, lines) = self.wanted(self.asked.clone());
        if charts {
            // A market that stands still sends nothing new, so its last price is told again.
            for (name, &(last, ask)) in &self.quotes {
                let s = Symbol::new(Source::Mt5, name);
                events.push(Event::Quote(s.clone(), last, change(last, self.opens.get(name).copied())));
                events.push(Event::BidAsk(s, last, ask));
            }
        }
        (events, lines)
    }

    fn depth(&self, s: &Symbol, tf: usize) -> usize {
        self.want.depth.iter().find(|d| d.0 .0 == *s && d.0 .1 == tf).map_or(BARS, |d| d.1.max(BARS))
    }

    /// Everything the helpers have to know, for a new wish or a helper just started.
    fn lines(&mut self) -> Vec<(To, Value)> {
        let mut out = vec![(To::Quick, self.quick()), (To::Slow, self.slow())];
        out.extend(self.up.map(terminal));
        out.extend(self.asks());
        out
    }

    /// The MetaTrader symbols on a chart, in the order asked for: the one in front of the person
    /// comes first.
    fn front(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for (s, _) in self.want.charts.iter().filter(|k| k.0.src == Source::Mt5) {
            if !out.contains(&s.name.as_str()) {
                out.push(&s.name);
            }
        }
        out
    }

    fn watch(&self) -> Vec<&str> {
        let mut out = self.front();
        out.extend(self.want.watch.iter().filter(|s| s.src == Source::Mt5).map(|s| s.name.as_str()));
        let mut seen = HashSet::new();
        out.retain(|n| seen.insert(*n));
        out
    }

    /// Prices, and the newest candles of what is loaded.
    fn quick(&self) -> Value {
        let live: Vec<_> = self.loaded.iter().map(|(name, base)| json!([name, base])).collect();
        json!({"cmd": "want", "charts": live, "front": self.front(), "watch": self.watch(), "ticks": self.books.keys().collect::<Vec<_>>()})
    }

    /// Whole histories: symbol, candle length, how many, and whether to send them again.
    fn slow(&mut self) -> Value {
        let mut charts: Vec<(String, i64, i64, bool)> = Vec::new();
        for (s, tf) in self.want.charts.iter().filter(|k| k.0.src == Source::Mt5) {
            let Some(base) = built_from(*tf, &NATIVE) else { continue };
            let count = (self.depth(s, *tf) as i64 * (secs(*tf) / base).max(1)).min(30_000);
            match charts.iter_mut().find(|c| (&c.0, c.1) == (&s.name, base)) {
                Some(c) => c.2 = c.2.max(count),
                None => charts.push((s.name.clone(), base, count, self.again.contains(&(s.name.clone(), base)))),
            }
        }
        self.again.clear();
        json!({"cmd": "want", "charts": charts, "opens": if self.dark { Vec::new() } else { self.watch() }, "select": self.front()})
    }

    fn asks(&mut self) -> Vec<(To, Value)> {
        self.books.iter_mut().filter_map(|(name, b)| b.ask().map(|a| (To::Slow, json!({"cmd": "ticks", "symbol": name, "before": a.before, "span": a.span})))).collect()
    }

    /// The history helper was started afresh: whatever it was asked is asked again.
    fn restarted(&mut self) -> Vec<(To, Value)> {
        self.books.values_mut().for_each(Book::failed);
        self.lines()
    }

    /// Forget what was loaded, as after a break in the connection.
    fn clear(&mut self) {
        self.loaded.clear();
        self.fresh.clear();
        self.parts.clear();
        self.again.clear();
        self.books.clear();
        self.opens.clear();
        self.quotes.clear();
        self.held.clear();
    }

    /// One line from a helper: what the app is told, and what the helpers are asked next.
    fn line(&mut self, line: &str) -> (Vec<Event>, Vec<(To, Value)>) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return Default::default() };
        let name = v["symbol"].as_str().unwrap_or("").to_string();
        let symbol = Symbol::new(Source::Mt5, &name);
        // Read for an account that is no longer the one in the terminal.
        if v["login"].as_u64().is_some_and(|l| self.account.as_ref().is_some_and(|a| a.0 != l)) && v["ev"] != "hello" {
            return Default::default();
        }
        let ticks = || -> Vec<Tick> {
            let list = |k: &str| v[k].as_array().into_iter().flatten();
            list("t").zip(list("p")).filter_map(|(t, p)| Some(Tick { ms: t.as_i64()?, p: p.as_f64().filter(|p| p.is_finite())?, v: 1.0 })).collect()
        };
        match v["ev"].as_str().unwrap_or("") {
            "hello" => {
                let new = (v["login"].as_u64().unwrap_or(0), v["server"].as_str().unwrap_or("").to_string());
                let switched = self.account.as_ref().is_some_and(|a| *a != new);
                self.clear();
                self.account = Some(new);
                let (mut events, mut lines) = self.wanted(self.asked.clone());
                if switched {
                    events.insert(0, Event::Switched(Source::Mt5));
                }
                lines.insert(0, (To::Slow, json!({"cmd": "reset"})));
                (events, lines)
            }
            "seen" => {
                let one = |a: &Value| Some((a[0].as_u64().filter(|&l| l > 0)?, a[1].as_str().filter(|s| !s.is_empty())?.to_string()));
                let read = |k: &str| -> Vec<(u64, String)> { v[k].as_array().into_iter().flatten().filter_map(one).collect() };
                let (list, mut gone) = (read("accounts"), read("gone"));
                // The one in use stays on the list, whatever the journal says.
                gone.retain(|a| self.account.as_ref() != Some(a));
                (if list.is_empty() && gone.is_empty() { Vec::new() } else { vec![Event::Seen(list, gone)] }, Vec::new())
            }
            "status" => {
                let up = v["up"] == true;
                self.up = Some(up);
                (parse(&v), vec![terminal(up)])
            }
            "bars" => {
                let key = (name, v["tf"].as_i64().unwrap_or(0));
                let mut bars: Vec<Bar> = v["bars"].as_array().into_iter().flatten().filter_map(bar).collect();
                let Some(tfs) = self.made.get(&key).cloned() else { return Default::default() };
                for b in self.fresh.get(&key).into_iter().flatten() {
                    if bars.last().is_some_and(|l| b.t >= l.t) {
                        merge(&mut bars, *b);
                    }
                }
                if bars.is_empty() {
                    return Default::default();
                }
                let events = tfs.iter().map(|&tf| Event::History((symbol.clone(), tf), if secs(tf) == key.1 { bars.clone() } else { resample(tf, &bars) })).collect();
                if tfs.iter().any(|&tf| secs(tf) != key.1) {
                    self.parts.insert(key.clone(), bars);
                }
                let first = self.loaded.insert(key);
                (events, if first { vec![(To::Quick, self.quick())] } else { Vec::new() })
            }
            "bar" => {
                let key = (name, v["tf"].as_i64().unwrap_or(0));
                let Some((b, tfs)) = bar(&v["bar"]).zip(self.made.get(&key)) else { return Default::default() };
                let fresh = self.fresh.entry(key.clone()).or_default();
                merge(fresh, b);
                fresh.drain(..fresh.len().saturating_sub(3));
                let mut events = Vec::new();
                for &tf in tfs {
                    if secs(tf) == key.1 {
                        events.push(Event::Bar((symbol.clone(), tf), b));
                    } else if let Some(all) = self.parts.get_mut(&key) {
                        merge(all, b);
                        let t = crate::core::opens(tf, b.t);
                        let from = all.partition_point(|x| x.t < t);
                        events.extend(resample(tf, &all[from..]).first().map(|b| Event::Bar((symbol.clone(), tf), *b)));
                    }
                }
                (events, Vec::new())
            }
            "nodata" => {
                let tfs = self.made.get(&(name, v["tf"].as_i64().unwrap_or(0))).cloned().unwrap_or_default();
                (tfs.into_iter().map(|tf| Event::NoData((symbol.clone(), tf), v["text"].as_str().unwrap_or("").to_string())).collect(), Vec::new())
            }
            "ticks" => (self.books.get_mut(&name).map(|b| b.live(&ticks())).unwrap_or_default(), Vec::new()),
            "past" => {
                let events = self.books.get_mut(&name).map(|b| b.older(v["before"].as_i64(), v["from"].as_i64().unwrap_or(0), &ticks(), false)).unwrap_or_default();
                (events, self.asks())
            }
            "open" => {
                let Some(open) = v["open"].as_f64() else { return Default::default() };
                self.opens.insert(name.clone(), open);
                (self.quotes.get(&name).map(|q| Event::Quote(symbol, q.0, change(q.0, Some(open)))).into_iter().collect(), Vec::new())
            }
            "quote" => {
                let Some(last) = v["last"].as_f64() else { return Default::default() };
                let ask = v["ask"].as_f64().unwrap_or(last);
                let open = self.opens.get(&name).copied();
                self.quotes.insert(name, (last, ask));
                (vec![Event::Quote(symbol.clone(), last, change(last, open)), Event::BidAsk(symbol, last, ask)], Vec::new())
            }
            "positions" => {
                let events = parse(&v);
                let mut asks = Vec::new();
                if let Some(Event::Positions(p)) = events.first() {
                    let held: Vec<_> = p.iter().map(|p| (p.ticket, p.volume.to_bits())).collect();
                    if held != self.held {
                        self.held = held;
                        asks.push((To::Slow, json!({"cmd": "deals"})));
                    }
                }
                (events, asks)
            }
            _ => (parse(&v), Vec::new()),
        }
    }
}

/// For the history helper: with no terminal there it waits to be told, and does not look itself.
fn terminal(up: bool) -> (To, Value) {
    (To::Slow, json!({"cmd": "terminal", "up": up}))
}

/// Percent since the day opened.
fn change(last: f64, open: Option<f64>) -> f64 {
    open.filter(|o| *o != 0.0).map_or(0.0, |o| (last - o) / o * 100.0)
}

fn order_line(id: u64, o: &Order, (login, server): &(u64, String)) -> Value {
    let mut line = match o {
        Order::Market { symbol, buy, volume, sl, tp, deviation } => json!({"cmd": "order", "id": id, "symbol": symbol, "side": if *buy { "buy" } else { "sell" }, "volume": volume, "sl": sl, "tp": tp, "deviation": deviation}),
        Order::Close { ticket, volume } => json!({"cmd": "close", "id": id, "ticket": ticket, "volume": volume}),
        Order::Modify { ticket, sl, tp } => json!({"cmd": "modify", "id": id, "ticket": ticket, "sl": sl, "tp": tp}),
        Order::Pending { symbol, buy, stop, volume, price, sl, tp } => json!({"cmd": "pending", "id": id, "symbol": symbol, "side": if *buy { "buy" } else { "sell" }, "stop": stop, "volume": volume, "price": price, "sl": sl, "tp": tp}),
        Order::Cancel { ticket } => json!({"cmd": "cancel", "id": id, "ticket": ticket}),
        Order::Move { ticket, price, stop } => json!({"cmd": "move", "id": id, "ticket": ticket, "price": price, "stop": stop}),
    };
    (line["login"], line["server"]) = (json!(login), json!(server));
    line
}

fn bar(v: &Value) -> Option<Bar> {
    let n = |i: usize| v.get(i)?.as_f64().filter(|x| x.is_finite());
    Some(Bar { t: v.get(0)?.as_i64()?, o: n(1)?, h: n(2)?, l: n(3)?, c: n(4)?, v: n(5)? })
}

/// A helper's line that needs nothing but itself.
fn parse(v: &Value) -> Vec<Event> {
    let data = || v["data"].clone();
    let one = |e: Option<Event>| e.into_iter().collect::<Vec<_>>();
    match v["ev"].as_str().unwrap_or("") {
        "status" => {
            let up = v["up"] == true;
            let text = if up { "Live".into() } else { crate::errors::BRIDGE_OFF.text(v["text"].as_str().unwrap_or("")) };
            vec![Event::Status(Source::Mt5, up, text)]
        }
        "symbols" => {
            let specs: Vec<Spec> = serde_json::from_value(v["list"].clone()).unwrap_or_default();
            vec![Event::Symbols(Source::Mt5, specs.iter().map(|s| s.name.clone()).collect()), Event::Specs(specs)]
        }
        "value" => one(v["symbol"].as_str().zip(v["per_unit"].as_f64()).map(|(s, p)| Event::Value(s.to_string(), p))),
        "cost" => one(v["symbol"].as_str().zip(v["volume"].as_f64()).map(|(s, volume)| Event::Cost(Cost { symbol: s.into(), buy: v["side"] == "buy", volume, margin: v["margin"].as_f64().filter(|m| m.is_finite()) }))),
        "account" => one(serde_json::from_value(data()).ok().map(Event::Account)),
        "positions" => one(serde_json::from_value(data()).ok().map(Event::Positions)),
        "orders" => one(serde_json::from_value(data()).ok().map(Event::Resting)),
        "deals" => one(serde_json::from_value(data()).ok().map(Event::Deals)),
        "switched" => vec![Event::Login(v["ok"] == true, v["text"].as_str().unwrap_or("").to_string())],
        "result" => one(v["id"].as_u64().map(|id| Event::Traded(id, v["ok"] == true, v["text"].as_str().unwrap_or("").to_string()))),
        _ => Vec::new(),
    }
}

/// The packaged Python and helper, or what a developer points at.
pub fn helper() -> Option<(PathBuf, PathBuf)> {
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
    let script = std::env::var_os("OPENVIEW_MT5_HELPER").map(PathBuf::from).unwrap_or_else(|| beside.join("openview-mt5").join("openview_mt5.py"));
    let python = std::env::var_os("OPENVIEW_MT5_PYTHON").map(PathBuf::from).unwrap_or_else(|| {
        if cfg!(windows) {
            beside.join("openview-mt5").join("python").join("python.exe")
        } else {
            "python3".into()
        }
    });
    (script.is_file() && (python.is_file() || python.components().count() == 1)).then_some((python, script))
}

type Waiting = Arc<Mutex<HashSet<u64>>>;

/// Helpers that only send orders, at the most: a bulk action goes out side by side. One is
/// always ready; the others are there while the person could start such an action.
const SENDERS: usize = 4;
/// How long the others stay after the last sign of that.
const SPARE: Duration = Duration::from_secs(120);

/// How many of them to keep: more at once, fewer only after a while.
fn crew(have: usize, asked: usize, quiet: Duration) -> usize {
    let asked = asked.clamp(1, SENDERS);
    if asked < have && quiet < SPARE { have } else { asked }
}

struct Running {
    child: Child,
    stdin: ChildStdin,
    /// Set once it was told to end: from then on only its answers to orders count.
    ended: Arc<AtomicBool>,
    /// An order helper that has joined the terminal.
    ready: Arc<AtomicBool>,
    /// Orders it was given and has not answered.
    busy: Arc<AtomicUsize>,
}

/// The ready helper with the fewest unanswered orders, from (ready, unanswered) of each.
fn idlest(helpers: impl Iterator<Item = (bool, usize)>) -> Option<usize> {
    helpers.enumerate().filter(|(_, h)| h.0).min_by_key(|(_, h)| h.1).map(|(i, _)| i)
}

impl Running {
    fn send(&mut self, v: &Value) -> bool {
        // One write for the whole line.
        self.stdin.write_all(format!("{v}\n").as_bytes()).and_then(|_| self.stdin.flush()).is_ok()
    }

    /// Closing its input ends a helper; one still at an order gets the time to answer it.
    fn end(self) {
        self.ended.store(true, Ordering::Relaxed);
        let Running { mut child, stdin, .. } = self;
        drop(stdin);
        std::thread::spawn(move || {
            for _ in 0..350 {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

/// What the loop waits for, in one queue, so that it sleeps until there is something to do.
enum Note {
    /// From the app; `Over` when the app has gone.
    App(Msg),
    Over,
    /// From the readers: an order was answered, lines to send on, or a helper that ended.
    Answered,
    Send(Vec<(To, Value)>),
    Gone,
}

type Shared = Arc<Mutex<Mixer>>;

/// Starts one helper. `role` is its argument; the quick one has none.
fn start(out: &Out, waiting: &Waiting, role: Option<&str>, mixer: &Shared, notes: &Sender<Note>, up: &Arc<AtomicBool>) -> Option<Running> {
    let (python, script) = helper()?;
    let mut c = Command::new(python);
    // The packaged Python reads nothing from the person's own Python setup.
    if cfg!(windows) {
        c.arg("-I");
    }
    c.arg("-u").arg(script).args(role).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    // numpy comes with the MetaTrader package and would keep a thread and a buffer for each core.
    c.env("OPENBLAS_NUM_THREADS", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    let mut child = c.spawn().ok()?;
    let stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let orders = role == Some("--orders");
    let ended = Arc::new(AtomicBool::new(false));
    let over = ended.clone();
    let ready = Arc::new(AtomicBool::new(false));
    let joined = ready.clone();
    let busy = Arc::new(AtomicUsize::new(0));
    let (open, up) = (busy.clone(), up.clone());
    let (out, waiting, mixer, notes) = (out.clone(), waiting.clone(), mixer.clone(), notes.clone());
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if orders && line.contains("\"ready\"") {
                joined.store(true, Ordering::Relaxed);
                continue;
            }
            // Sent on under the lock, so that two helpers' news keep their order.
            let Ok(mut m) = mixer.lock() else { break };
            let over = over.load(Ordering::Relaxed);
            let (events, lines) = if over && !line.contains("\"result\"") { Default::default() } else { m.line(&line) };
            up.store(m.up == Some(true), Ordering::Relaxed);
            for e in events {
                if let Event::Traded(id, ..) = &e {
                    if let Ok(mut w) = waiting.lock() {
                        w.remove(id);
                    }
                    if orders {
                        open.fetch_sub(1, Ordering::Relaxed);
                        let _ = notes.send(Note::Answered);
                    }
                }
                out.send(e);
            }
            if !lines.is_empty() {
                // Something came or went, not just a price: shown at once.
                (out.wake)(true);
                let _ = notes.send(Note::Send(lines));
            }
        }
        let _ = notes.send(Note::Gone);
    });
    Some(Running { child, stdin, ended, ready, busy })
}

/// Fails every request that will never be answered.
fn give_up(out: &Out, waiting: &Waiting, why: &str) {
    let ids: Vec<u64> = waiting.lock().map(|mut w| w.drain().collect()).unwrap_or_default();
    for id in ids {
        out.send(Event::Traded(id, false, why.to_string()));
    }
}

pub(crate) fn run(rx: Receiver<Msg>, out: Out, mut may: Switches) {
    let waiting: Waiting = Arc::default();
    let mixer: Shared = Arc::new(Mutex::new(Mixer { dark: !may.charts, ..Mixer::new(ticks::dir()) }));
    let (tell, notes) = std::sync::mpsc::channel();
    let app = tell.clone();
    std::thread::spawn(move || {
        for m in rx {
            if app.send(Note::App(m)).is_err() {
                return;
            }
        }
        let _ = app.send(Note::Over);
    });
    let off = || out.send(Event::Status(Source::Mt5, false, "Off".into()));
    if !may.any() {
        off();
    }
    let mut quick: Option<Running> = None;
    let mut slow: Option<Running> = None;
    let mut days = 30u32;
    let mut retry_at = Instant::now();
    let mut slow_at = Instant::now();
    let mut senders: Vec<Running> = Vec::new();
    let mut senders_at = Instant::now();
    // Whether the terminal is there, as the helpers last said, without a look at the mixer.
    let live: Arc<AtomicBool> = Arc::default();
    // How many senders the app wants, and when it last wanted as many as there are.
    let (mut hands, mut busy_at) = (1usize, Instant::now());
    let mut ended_at: Option<Instant> = None;
    let mut asked: HashMap<u64, Instant> = HashMap::new();
    let gone = |r: &mut Option<Running>| r.as_mut().is_some_and(|r| !matches!(r.child.try_wait(), Ok(None)));
    'run: loop {
        if gone(&mut quick) {
            quick = None;
            give_up(&out, &waiting, "The MetaTrader link stopped. Check MetaTrader 5 before trying again.");
            out.send(Event::Status(Source::Mt5, false, crate::errors::BRIDGE_OFF.text("the link stopped")));
            retry_at = Instant::now() + Duration::from_secs(5);
        }
        if gone(&mut slow) {
            slow = None;
            slow_at = Instant::now() + Duration::from_secs(5);
        }
        if may.any() && quick.is_none() && Instant::now() >= retry_at {
            quick = start(&out, &waiting, None, &mixer, &tell, &live);
            if quick.is_some() {
                let lines = mixer.lock().map(|mut m| m.lines()).unwrap_or_default();
                let _ = tell.send(Note::Send(lines));
            } else {
                out.send(Event::Status(Source::Mt5, false, crate::errors::BRIDGE_OFF.text("the MetaTrader files are missing; install OpenView again")));
                retry_at = Instant::now() + Duration::from_secs(30);
            }
        }
        // Without a terminal there is nothing to send an order to.
        let up = quick.is_some() && live.load(Ordering::Relaxed);
        if hands >= senders.len() {
            busy_at = Instant::now();
        }
        if may.trading && up && Instant::now() >= senders_at {
            senders.retain_mut(|r| matches!(r.child.try_wait(), Ok(None)));
            let keep = crew(senders.len(), hands, busy_at.elapsed());
            senders.drain(keep.min(senders.len())..).for_each(Running::end);
            if senders.len() < keep {
                senders.extend((senders.len()..keep).filter_map(|_| start(&out, &waiting, Some("--orders"), &mixer, &tell, &live)));
                senders_at = Instant::now() + if senders.len() < keep { Duration::from_secs(5) } else { Duration::ZERO };
            }
        }
        if quick.is_some() && slow.is_none() && Instant::now() >= slow_at {
            slow = start(&out, &waiting, Some("--history"), &mixer, &tell, &live);
            slow_at = Instant::now() + Duration::from_secs(5);
            if let Some(r) = &mut slow {
                r.send(&json!({"cmd": "history", "days": days}));
                let lines = mixer.lock().map(|mut m| m.restarted()).unwrap_or_default();
                let _ = tell.send(Note::Send(lines));
            }
        }
        // An order without an answer is reported, never resent.
        let late: Vec<u64> = asked.iter().filter(|(_, at)| at.elapsed() > Duration::from_secs(30)).map(|a| *a.0).collect();
        for id in late {
            asked.remove(&id);
            if waiting.lock().is_ok_and(|mut w| w.remove(&id)) {
                out.send(Event::Traded(id, false, "No answer from MetaTrader. Check MetaTrader 5 before trying again.".into()));
            }
        }
        // Until something comes, or one of the things above is due.
        let now = Instant::now();
        let mut wait = Duration::from_secs(1);
        for at in [(may.any() && quick.is_none()).then_some(retry_at), (quick.is_some() && slow.is_none()).then_some(slow_at)].into_iter().flatten() {
            wait = wait.min(at.saturating_duration_since(now));
        }
        // One that closed its output is gone a moment later.
        if ended_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            wait = wait.min(Duration::from_millis(20));
        }
        let first = match notes.recv_timeout(wait) {
            Ok(note) => Some(note),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let (mut answered, mut due) = (false, false);
        for note in first.into_iter().chain(notes.try_iter()) {
            let msg = match note {
                Note::App(m) => m,
                Note::Over => break 'run,
                Note::Gone => {
                    ended_at = Some(Instant::now());
                    continue;
                }
                Note::Answered => {
                    answered = true;
                    continue;
                }
                Note::Send(lines) => {
                    for (to, line) in lines {
                        if let Some(r) = if to == To::Quick { &mut quick } else { &mut slow } {
                            r.send(&line);
                        }
                    }
                    continue;
                }
            };
            match msg {
                Msg::Want(w) => {
                    let Ok(mut m) = mixer.lock() else { break 'run };
                    let (events, lines) = m.wanted(w);
                    for e in events {
                        out.send(e);
                    }
                    let _ = tell.send(Note::Send(lines));
                }
                Msg::Switches(now) if now != may => {
                    if !now.trading {
                        senders.drain(..).for_each(Running::end);
                    }
                    let Ok(mut m) = mixer.lock() else { break 'run };
                    if now.any() {
                        let (events, lines) = m.show(now.charts);
                        for e in events {
                            out.send(e);
                        }
                        let _ = tell.send(Note::Send(lines));
                    } else {
                        quick.take().into_iter().chain(slow.take()).for_each(Running::end);
                        m.clear();
                        (m.dark, m.up) = (true, None);
                        live.store(false, Ordering::Relaxed);
                        off();
                    }
                    may = now;
                    // Whoever has to start for this does so before the next message is read.
                    due = true;
                    (retry_at, slow_at, senders_at) = (Instant::now(), Instant::now(), Instant::now());
                }
                Msg::Switches(_) => {}
                Msg::History(d) => {
                    days = d;
                    let _ = tell.send(Note::Send(vec![(To::Slow, json!({"cmd": "history", "days": days}))]));
                }
                Msg::Select(name, on) => {
                    let _ = tell.send(Note::Send(vec![(To::Slow, json!({"cmd": "select", "symbol": name, "on": on}))]));
                }
                Msg::Symbols => {
                    let _ = tell.send(Note::Send(vec![(To::Slow, json!({"cmd": "symbols"}))]));
                }
                // The app's gate has already refused it; this holds for one sent just before.
                Msg::Order(id, ..) if !may.trading => {
                    out.send(Event::Traded(id, false, TRADING_OFF.into()));
                }
                Msg::Cost(symbol, buy, volume, price) => {
                    let _ = tell.send(Note::Send(vec![(To::Quick, json!({"cmd": "cost", "symbol": symbol, "side": if buy { "buy" } else { "sell" }, "volume": volume, "price": price}))]));
                }
                Msg::Order(id, o, of) => {
                    if let Ok(mut w) = waiting.lock() {
                        w.insert(id);
                    }
                    asked.insert(id, Instant::now());
                    // An idle sender takes it; the reading helper stands in while none is ready.
                    senders.retain_mut(|r| matches!(r.child.try_wait(), Ok(None)));
                    let line = order_line(id, &o, &of);
                    let pick = idlest(senders.iter().map(|r| (r.ready.load(Ordering::Relaxed), r.busy.load(Ordering::Relaxed))));
                    // Written once: a failed write may still have arrived, so no other helper gets it.
                    let sent = quick.is_some()
                        && match pick {
                            Some(i) => {
                                senders[i].busy.fetch_add(1, Ordering::Relaxed);
                                senders[i].send(&line)
                            }
                            None => quick.as_mut().is_some_and(|r| r.send(&line)),
                        };
                    busy_at = Instant::now();
                    if !sent && waiting.lock().is_ok_and(|mut w| w.remove(&id)) {
                        out.send(Event::Traded(id, false, "The order was not passed to MetaTrader 5. Check MetaTrader 5 before trying again.".into()));
                    }
                }
                Msg::Hands(n) => hands = n,
                Msg::Login { login, server, password } => {
                    let line = json!({"cmd": "switch", "account": login, "server": server, "password": password});
                    if !quick.as_mut().is_some_and(|r| r.send(&line)) {
                        out.send(Event::Login(false, "MetaTrader 5 is not connected.".into()));
                    }
                }
            }
            if due {
                break;
            }
        }
        if answered {
            for r in [&mut quick, &mut slow].into_iter().flatten() {
                r.send(&json!({"cmd": "refresh"}));
            }
        }
    }
    // Closing stdin ends the helpers.
    for Running { mut child, stdin, .. } in quick.into_iter().chain(slow).chain(senders) {
        drop(stdin);
        let _ = child.wait();
    }
    // Recorded prices not yet on disk.
    if let Ok(mut m) = mixer.lock() {
        m.books.clear();
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_helpers_come_at_once_and_go_after_a_while() {
        let soon = Duration::from_secs(5);
        assert_eq!(crew(0, 0, soon), 1, "one is always ready");
        assert_eq!(crew(1, 3, soon), 3);
        assert_eq!(crew(1, 40, soon), SENDERS);
        assert_eq!(crew(4, 1, soon), 4);
        assert_eq!(crew(4, 2, SPARE + soon), 2);
    }

    #[test]
    fn an_order_goes_to_an_idle_helper() {
        assert_eq!(idlest([(true, 1), (false, 0), (true, 0)].into_iter()), Some(2));
        assert_eq!(idlest([(false, 0)].into_iter()), None);
    }

    #[test]
    fn the_history_helper_is_told_whether_the_terminal_is_there() {
        let mut m = Mixer::new(PathBuf::new());
        let told = |lines: Vec<(To, Value)>| lines.into_iter().filter(|l| l.1["cmd"] == "terminal").map(|l| (l.0, l.1["up"] == true)).collect::<Vec<_>>();
        assert_eq!(told(m.lines()), [], "nobody knows yet");
        assert_eq!(told(m.line(r#"{"ev":"status","up":false,"text":""}"#).1), [(To::Slow, false)]);
        // One started afresh hears it too.
        assert_eq!(told(m.restarted()), [(To::Slow, false)]);
        assert_eq!(told(m.line(r#"{"ev":"status","up":true,"text":""}"#).1), [(To::Slow, true)]);
    }

    #[test]
    fn volume_follows_the_broker() {
        let s = Spec { min: 0.01, max: 50.0, step: 0.01, ..Spec::default() };
        assert_eq!(s.clamp(0.123), 0.12);
        assert_eq!(s.clamp(0.0), 0.01);
        assert_eq!(s.clamp(1000.0), 50.0);
        assert_eq!(s.clamp(0.07), 0.07);
    }

    #[test]
    fn parses_helper_lines() {
        let mut m = Mixer::new(PathBuf::new());
        assert!(matches!(m.line(r#"{"ev":"status","up":false,"text":""}"#).0[..], [Event::Status(Source::Mt5, false, _)]));
        let q = m.line(r#"{"ev":"quote","symbol":"XAUUSD","last":2000.0,"ask":2000.5}"#).0;
        assert!(matches!(q[..], [Event::Quote(..), Event::BidAsk(..)]));
        // The day's opening price comes later, from the other helper.
        assert!(matches!(m.line(r#"{"ev":"open","symbol":"XAUUSD","open":1600.0}"#).0[..], [Event::Quote(_, 2000.0, c)] if c == 25.0));
        assert!(matches!(m.line(r#"{"ev":"result","id":7,"ok":true,"text":""}"#).0[..], [Event::Traded(7, true, _)]));
        assert!(m.line("nonsense").0.is_empty());
    }

    fn tf(text: &str) -> usize {
        crate::core::read_timeframe(text).unwrap()
    }

    #[test]
    fn makes_what_metatrader_does_not_have() {
        let gold = Symbol::new(Source::Mt5, "GOLD");
        let mut m = Mixer::new(PathBuf::new());
        let charts = |list: &[&str]| Want { charts: list.iter().map(|t| (gold.clone(), tf(t))).collect(), ..Want::default() };
        let slow = |lines: Vec<(To, Value)>| lines.into_iter().find(|l| l.0 == To::Slow).unwrap().1["charts"].clone();
        assert_eq!(slow(m.wanted(charts(&["1m", "7m", "15m"])).1), json!([["GOLD", 60, 7000, false], ["GOLD", 900, 1000, false]]));
        let (events, lines) = m.line(r#"{"ev":"bars","symbol":"GOLD","tf":60,"bars":[[360,1,2,0.5,1.5,1],[420,2,3,2,3,1],[480,3,9,3,4,1]]}"#);
        assert!(matches!(&events[..], [Event::History((_, 0), a), Event::History(k, b)] if a.len() == 3 && k.1 == tf("7m") && b.len() == 2 && b[1].h == 9.0 && b[1].v == 2.0));
        assert_eq!(lines[0].1["charts"], json!([["GOLD", 60]]), "from now on its newest candle is followed");
        let live = m.line(r#"{"ev":"bar","symbol":"GOLD","tf":60,"bar":[480,3,10,3,8,2]}"#).0;
        assert!(matches!(&live[..], [Event::Bar(..), Event::Bar(_, b)] if (b.t, b.o, b.h, b.c, b.v) == (420, 2.0, 10.0, 8.0, 3.0)));
        // The same candles are asked for again when a new timeframe needs them.
        assert_eq!(slow(m.wanted(charts(&["1m", "7m", "11m"])).1)[0], json!(["GOLD", 60, 11000, true]));
        assert_eq!(slow(m.lines())[0], json!(["GOLD", 60, 11000, false]), "once");
        // Scrolled back.
        let deep = Want { depth: vec![((gold.clone(), 0), 3000)], ..charts(&["1m"]) };
        assert_eq!(slow(m.wanted(deep).1)[0], json!(["GOLD", 60, 3000, false]));
    }

    #[test]
    fn another_account_leaves_nothing_of_the_last() {
        let gold = Symbol::new(Source::Mt5, "GOLD");
        let mut m = Mixer::new(PathBuf::new());
        m.wanted(Want { charts: vec![(gold.clone(), 0)], ..Want::default() });
        assert!(m.line(r#"{"ev":"hello","login":1,"server":"A"}"#).0.is_empty());
        let bars = |login: u64| format!(r#"{{"ev":"bars","login":{login},"symbol":"GOLD","tf":60,"bars":[[60,1,2,0.5,1.5,1]]}}"#);
        assert_eq!(m.line(&bars(1)).0.len(), 1);
        let (events, lines) = m.line(r#"{"ev":"hello","login":2,"server":"B"}"#);
        assert!(matches!(events[..], [Event::Switched(Source::Mt5)]));
        assert_eq!(lines[0].1["cmd"], "reset");
        assert!(m.line(&bars(1)).0.is_empty(), "read before the switch, arrived after it");
        assert_eq!(m.line(&bars(2)).0.len(), 1);
    }

    #[test]
    fn deleted_accounts_are_told_but_never_the_one_in_use() {
        let mut m = Mixer::new(PathBuf::new());
        m.line(r#"{"ev":"hello","login":1,"server":"A"}"#);
        let events = m.line(r#"{"ev":"seen","accounts":[],"gone":[[1,"A"],[2,"B"]]}"#).0;
        assert!(matches!(&events[..], [Event::Seen(list, gone)] if list.is_empty() && gone == &[(2, "B".to_string())]));
    }

    #[test]
    fn the_newest_journal_line_of_an_account_wins() {
        let root = env!("CARGO_MANIFEST_DIR");
        let dir = std::env::temp_dir().join(format!("openview-journal-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        std::fs::write(dir.join("logs/20270101.log"), "'1': authorized on A\n'2': authorized on B 2\naccount 'C' - '3' has been deleted\n").unwrap();
        std::fs::write(dir.join("logs/20270102.log"), "account 'A' - '1' has been deleted\naccount 'B 2' - '2' has been deleted\n'2': authorized on B 2 through x\n").unwrap();
        let code = "import sys,openview_mt5 as h\nprint(h.seen_accounts(sys.argv[1]))";
        let out = Command::new("python3").args(["-c", code]).arg(&dir).env("PYTHONPATH", format!("{root}/tests/fake_mt5{}{root}/mt5", if cfg!(windows) { ";" } else { ":" })).output().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "([(2, 'B 2')], [(1, 'A'), (3, 'C')])");
    }

    #[test]
    fn the_account_goes_first_and_a_short_gap_keeps_the_link() {
        let root = env!("CARGO_MANIFEST_DIR");
        let code = r#"
import io, json, sys, MetaTrader5 as m, openview_mt5 as h
h.log = lambda what: None
h.terminal_running = lambda: True
out, real = io.StringIO(), sys.stdout
sys.stdout = out
b = h.Bridge()
b.connect()
b.status(True)
first = [json.loads(l)["ev"] for l in out.getvalue().splitlines()][:5]
down, m.account_info = [], lambda: None
m.shutdown = lambda: down.append(1)
b.poll()
short = len(down)
b.lost -= h.GAP + 1
b.poll()
print(first, short, len(down), file=real)
"#;
        let out = Command::new("python3").args(["-c", code]).env("PYTHONPATH", format!("{root}/tests/fake_mt5{}{root}/mt5", if cfg!(windows) { ";" } else { ":" })).env("FAKE_CONTROL", "none").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "['hello', 'account', 'positions', 'orders', 'seen'] 0 1", "{}", String::from_utf8_lossy(&out.stderr));
    }

    /// The real helpers against the pretend terminal, with the mixer between them.
    struct Rig {
        lines: Receiver<String>,
        quick: Running,
        slow: Running,
        mixer: Mixer,
        control: PathBuf,
        dir: PathBuf,
    }

    impl Rig {
        fn start(name: &str, control: Value) -> Rig {
            let dir = std::env::temp_dir().join(format!("openview-rig-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let file = dir.join("control.json");
            std::fs::write(&file, control.to_string()).unwrap();
            let root = env!("CARGO_MANIFEST_DIR");
            let (tx, lines) = std::sync::mpsc::channel();
            let run = |role: Option<&str>| {
                let mut c = Command::new("python3");
                c.arg("-u").arg(format!("{root}/mt5/openview_mt5.py")).args(role).env("PYTHONPATH", format!("{root}/tests/fake_mt5")).env("FAKE_CONTROL", &file).env("FAKE_MOVE", "1");
                let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
                let (stdin, stdout, tx) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), tx.clone());
                std::thread::spawn(move || BufReader::new(stdout).lines().map_while(Result::ok).try_for_each(|l| tx.send(l)));
                Running { child, stdin, ended: Default::default(), ready: Default::default(), busy: Default::default() }
            };
            Rig { quick: run(None), slow: run(Some("--history")), lines, mixer: Mixer::new(dir.join("ticks")), control: file, dir }
        }

        fn control(&self, v: Value) {
            let new = self.dir.join("new.json");
            std::fs::write(&new, v.to_string()).unwrap();
            std::fs::rename(new, &self.control).unwrap();
        }

        fn send(&mut self, lines: Vec<(To, Value)>) {
            for (to, line) in lines {
                if to == To::Quick { &mut self.quick } else { &mut self.slow }.send(&line);
            }
        }

        fn want(&mut self, name: &str, tfs: &[&str]) -> Vec<Event> {
            let s = Symbol::new(Source::Mt5, name);
            let (events, lines) = self.mixer.wanted(Want { charts: tfs.iter().map(|t| (s.clone(), tf(t))).collect(), ..Want::default() });
            self.send(lines);
            events
        }

        /// Hands over events until one is what is waited for; says how long that took.
        fn until(&mut self, what: &str, mut done: impl FnMut(&Event) -> bool) -> Duration {
            let start = Instant::now();
            loop {
                let left = Duration::from_secs(20).saturating_sub(start.elapsed());
                let line = self.lines.recv_timeout(left).unwrap_or_else(|_| panic!("never came: {what}"));
                let (events, lines) = self.mixer.line(&line);
                self.send(lines);
                if events.iter().fold(false, |a, e| done(e) || a) {
                    return start.elapsed();
                }
            }
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            for r in [&mut self.quick, &mut self.slow] {
                let _ = r.child.kill();
                let _ = r.child.wait();
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    #[cfg_attr(windows, ignore = "needs python3 and the pretend terminal")]
    fn a_history_still_downloading_is_read_until_whole() {
        let mut rig = Rig::start("partial", json!({"bars": [0, 120, 120, 480, 480, 480, 1000]}));
        rig.want("XAUUSD", &["1m"]);
        let mut seen = Vec::new();
        rig.until("the whole history", |e| {
            if let Event::History(_, b) = e {
                seen.push(b.len());
            }
            seen.last() == Some(&1000)
        });
        // A minute may turn over between two reads; the new candle is then news of its own.
        seen.dedup();
        assert_eq!(seen, [120, 480, 1000], "each step is shown");
    }

    #[test]
    #[cfg_attr(windows, ignore = "needs python3 and the pretend terminal")]
    fn a_slow_history_never_holds_up_the_prices() {
        let mut rig = Rig::start("slow", json!({"slow": 1.5}));
        rig.want("XAUUSD", &["1m", "1H"]);
        rig.until("the first price", |e| matches!(e, Event::Quote(..)));
        let (mut last, mut worst, mut charts) = (Instant::now(), Duration::ZERO, 0);
        rig.until("both charts", |e| {
            if matches!(e, Event::Quote(..)) {
                worst = worst.max(last.elapsed());
                last = Instant::now();
            }
            charts += usize::from(matches!(e, Event::History(..)));
            charts == 2
        });
        assert!(worst < Duration::from_millis(1200), "prices stood still for {worst:?}");
    }

    #[test]
    #[cfg_attr(windows, ignore = "needs python3 and the pretend terminal")]
    fn another_login_is_noticed_and_loaded_at_once() {
        let list = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| json!({"name": n})).collect() };
        let mut rig = Rig::start("switch", json!({"login": 1, "server": "A", "symbols": list(&["XAUUSD", "EURUSD"])}));
        rig.want("XAUUSD", &["1H"]);
        rig.until("the first account", |e| matches!(e, Event::Specs(s) if s.len() == 2));
        // As the terminal does it: no account for a moment, then the other one.
        rig.control(json!({"out": true}));
        std::thread::sleep(Duration::from_millis(900));
        rig.control(json!({"login": 2, "server": "B", "symbols": [{"name": "XAUUSD", "dead": true}, {"name": "GOLD.i#"}, {"name": "VIEW", "trade_mode": 0}, {"name": "FAR", "visible": false, "quiet": true}]}));
        let noticed = rig.until("the switch", |e| matches!(e, Event::Switched(_)));
        let mut specs = Vec::new();
        let listed = rig.until("its symbols", |e| {
            if let Event::Specs(s) = e {
                specs = s.clone();
            }
            !specs.is_empty()
        });
        assert!(noticed < Duration::from_secs(2) && listed < Duration::from_secs(4), "{noticed:?}, {listed:?}");
        let of = |n: &str| specs.iter().find(|s| s.name == n).unwrap();
        assert_eq!((of("XAUUSD").live, of("GOLD.i#").live, of("FAR").live), (Some(false), Some(true), None));
        assert!(of("VIEW").quote_only && of("VIEW").watch && !of("FAR").watch);
        let offers: Vec<_> = specs.iter().map(Spec::offer).collect();
        assert_eq!(crate::core::locked(&offers, false)[0].name, "GOLD.i#");
        rig.want("GOLD.i#", &["1H"]);
        rig.until("its chart", |e| matches!(e, Event::History(k, _) if k.0.name == "GOLD.i#"));
        // A symbol added in the terminal shows up by itself.
        rig.control(json!({"login": 2, "server": "B", "symbols": list(&["GOLD.i#", "NEW"])}));
        rig.until("the new symbol", |e| matches!(e, Event::Specs(s) if s.iter().any(|s| s.name == "NEW")));
    }

    #[test]
    #[cfg_attr(windows, ignore = "needs python3 and the pretend terminal")]
    fn the_app_changes_the_account() {
        let mut rig = Rig::start("login", json!({"login": 1, "server": "A"}));
        rig.want("XAUUSD", &["1H"]);
        rig.until("the first account", |e| matches!(e, Event::Account(a) if a.login == 1));
        // What the terminal refuses is said, and the password is not.
        rig.quick.send(&json!({"cmd": "switch", "account": 2, "server": "B", "password": "wrong"}));
        rig.until("the refusal", |e| matches!(e, Event::Login(false, why) if why.contains("did not log in") && !why.contains("wrong")));
        rig.quick.send(&json!({"cmd": "switch", "account": 2, "server": "B", "password": ""}));
        rig.until("the other account", |e| matches!(e, Event::Account(a) if a.login == 2 && a.server == "B"));
    }

    #[test]
    #[cfg_attr(windows, ignore = "needs python3 and the pretend terminal")]
    fn tick_charts_from_the_broker_and_then_live() {
        let mut rig = Rig::start("ticks", json!({}));
        rig.want("XAUUSD", &["10T", "5s"]);
        let (ten, five) = (tf("10T"), tf("5s"));
        let mut bars: HashMap<usize, Vec<Bar>> = HashMap::new();
        let mut live = 0;
        rig.until("whole charts and live candles", |e| {
            match e {
                Event::History(k, b) => drop(bars.insert(k.1, b.clone())),
                Event::Older(k, n, b) => drop(bars.get_mut(&k.1).unwrap().splice(..n, b.iter().copied())),
                Event::Extend(k, b) => {
                    let all = bars.get_mut(&k.1).unwrap();
                    all.pop();
                    all.extend(b);
                    live += 1;
                }
                _ => {}
            }
            live > 12 && bars.len() == 2 && bars.values().all(|b| b.len() >= 1000)
        });
        let (ten, five) = (&bars[&ten], &bars[&five]);
        assert!(ten[1..ten.len() - 1].iter().all(|b| b.v == 10.0), "ten changes each");
        // Four changes a second: twenty in five seconds, and no hole between past and live.
        assert!(five.windows(2).all(|w| w[1].t - w[0].t == 5));
        assert!(five[1..five.len() - 1].iter().all(|b| b.v == 20.0), "{:?}", five.iter().map(|b| b.v).filter(|v| *v != 20.0).collect::<Vec<_>>());
    }

    #[test]
    #[cfg_attr(windows, ignore = "needs python3 and the pretend terminal")]
    fn records_ticks_the_broker_does_not_keep() {
        let mut rig = Rig::start("record", json!({"ticks": false}));
        rig.want("XAUUSD", &["1T"]);
        rig.until("the reason it is empty", |e| matches!(e, Event::NoData(_, why) if why == crate::errors::NO_TICKS));
        let mut n = 0;
        rig.until("candles from live prices", |e| {
            n += usize::from(matches!(e, Event::History(..) | Event::Extend(..)));
            n > 4
        });
        // The chart is closed and the app started again: the past is there.
        rig.want("XAUUSD", &[]);
        assert!(rig.mixer.books.contains_key("XAUUSD"), "it goes on recording");
        rig.mixer.books.clear();
        let got = rig.want("XAUUSD", &["1T"]);
        assert!(got.is_empty());
        rig.until("the recorded past", |e| matches!(e, Event::History(_, b) if b.len() >= 4));
    }

    #[test]
    fn charts_off_reads_one_price_for_the_clock_and_no_candles() {
        let gold = Symbol::new(Source::Mt5, "GOLD");
        let mut m = Mixer::new(PathBuf::new());
        let want = Want { charts: vec![(gold.clone(), 0), (gold.clone(), tf("10T"))], watch: vec![gold, Symbol::new(Source::Mt5, "EURUSD")], ..Want::default() };
        m.line(r#"{"ev":"hello","login":1,"server":"A"}"#);
        m.wanted(want.clone());
        m.line(r#"{"ev":"quote","symbol":"GOLD","last":2000.0,"ask":2000.5}"#);
        assert_eq!(m.books.len(), 1);
        let (_, lines) = m.show(false);
        assert_eq!(lines[0].1, json!({"cmd": "want", "charts": [], "front": [], "watch": ["GOLD"], "ticks": []}));
        assert_eq!(lines[1].1, json!({"cmd": "want", "charts": [], "opens": [], "select": []}));
        assert!(m.books.is_empty());
        assert_eq!(m.wanted(want).1[1].1["charts"], json!([]), "also for what is asked for later");
        let (events, lines) = m.show(true);
        assert!(events.iter().any(|e| matches!(e, Event::Quote(s, 2000.0, _) if s.name == "GOLD")), "a price that stands still is told again");
        assert_eq!(lines[1].1["charts"].as_array().unwrap().len(), 1);
    }

    /// The switches against the real helper: with both off none runs.
    #[test]
    #[cfg(target_os = "linux")]
    fn both_switches_off_leave_no_helper_running() {
        let root = env!("CARGO_MANIFEST_DIR");
        std::env::set_var("OPENVIEW_MT5_HELPER", format!("{root}/mt5/openview_mt5.py"));
        std::env::set_var("PYTHONPATH", format!("{root}/tests/fake_mt5"));
        let (tx, rx) = std::sync::mpsc::channel();
        let (etx, events) = std::sync::mpsc::channel();
        let out = Out { tx: etx, wake: Arc::new(|_| {}) };
        let off = Switches { charts: false, trading: false };
        let (id, tid) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            // Its own children are counted, not those of tests beside it.
            let _ = id.send(std::fs::read_link("/proc/thread-self").unwrap());
            run(rx, out, off)
        });
        let children = PathBuf::from("/proc").join(tid.recv().unwrap()).join("children");
        let count = || std::fs::read_to_string(&children).unwrap_or_default().split_whitespace().count();
        let wait = |what: &str, done: &mut dyn FnMut(&Event) -> bool| {
            let until = Instant::now() + Duration::from_secs(20);
            while !done(&events.recv_timeout(until.saturating_duration_since(Instant::now())).unwrap_or_else(|_| panic!("never came: {what}"))) {}
        };
        let settle = |n: usize| {
            let until = Instant::now() + Duration::from_secs(10);
            while count() != n && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(count(), n);
        };
        wait("off", &mut |e| matches!(e, Event::Status(_, false, t) if t == "Off"));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(count(), 0, "none was started");
        let gold = Symbol::new(Source::Mt5, "XAUUSD");
        tx.send(Msg::Want(Want { charts: vec![(gold.clone(), 0)], watch: vec![gold], ..Want::default() })).unwrap();
        // Trading alone: the account comes, candles do not, and an order goes through.
        tx.send(Msg::Switches(Switches { charts: false, trading: true })).unwrap();
        let mut candles = 0;
        wait("the account", &mut |e| {
            candles += usize::from(matches!(e, Event::History(..) | Event::Bar(..)));
            matches!(e, Event::Account(a) if a.day > 0)
        });
        settle(3);
        // Several trades to act on at once: more helpers, ready before they are needed.
        tx.send(Msg::Hands(9)).unwrap();
        settle(2 + SENDERS);
        tx.send(Msg::Order(1, Order::Close { ticket: 1, volume: 0.0 }, demo())).unwrap();
        wait("an answer", &mut |e| {
            candles += usize::from(matches!(e, Event::History(..) | Event::Bar(..)));
            matches!(e, Event::Traded(1, true, _))
        });
        assert_eq!(candles, 0);
        // Charts alone: the candles come, nothing is left that sends orders.
        tx.send(Msg::Switches(Switches { charts: true, trading: false })).unwrap();
        wait("the candles", &mut |e| matches!(e, Event::History(..)));
        settle(2);
        tx.send(Msg::Order(2, Order::Close { ticket: 1, volume: 0.0 }, demo())).unwrap();
        wait("the refusal", &mut |e| matches!(e, Event::Traded(2, false, why) if why == TRADING_OFF));
        tx.send(Msg::Switches(off)).unwrap();
        wait("off again", &mut |e| matches!(e, Event::Status(_, false, t) if t == "Off"));
        settle(0);
        assert!(events.try_iter().all(|e| matches!(e, Event::Traded(..))), "the last words of a stopped helper are not heard");
        drop(tx);
        thread.join().unwrap();
    }

    /// The account the pretend terminal is on.
    fn demo() -> (u64, String) {
        (1, "Demo-Server".into())
    }

    #[test]
    #[cfg_attr(windows, ignore = "needs python3 and the pretend terminal")]
    fn an_order_for_another_account_is_refused() {
        let root = env!("CARGO_MANIFEST_DIR");
        let close = Order::Close { ticket: 1, volume: 0.0 };
        let lines = [(2, "Demo-Server"), (1, "Other"), (0, "")].map(|(l, s)| order_line(1, &close, &(l, s.into())));
        let code = "import json,sys,openview_mt5 as h\nprint([h.trade(q)[0] for q in json.loads(sys.argv[1])], h.trade({'cmd':'close','ticket':1})[0])";
        let out = Command::new("python3").args(["-c", code, &json!(lines).to_string()]).env("PYTHONPATH", format!("{root}/tests/fake_mt5{}{root}/mt5", if cfg!(windows) { ";" } else { ":" })).env("FAKE_CONTROL", "none").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "[False, False, False] False", "{}", String::from_utf8_lossy(&out.stderr));
    }

    /// What the helper hands to the terminal's `order_send` for a market order.
    #[test]
    #[cfg_attr(windows, ignore = "needs python3 and the pretend terminal")]
    fn the_deviation_reaches_the_broker() {
        let root = env!("CARGO_MANIFEST_DIR");
        // An account of its own: the pretend terminal keeps one per temporary folder.
        let own = std::env::temp_dir().join(format!("openview-deviation-{}", std::process::id()));
        std::fs::create_dir_all(&own).unwrap();
        let sent = |deviation: Option<u32>| {
            let line = order_line(1, &Order::Market { symbol: "XAUUSD".into(), buy: true, volume: 0.1, sl: 0.0, tp: 0.0, deviation }, &demo());
            let code = "import json,sys,MetaTrader5 as m,openview_mt5 as h\nseen=[]\nreal=m.order_send\nm.order_send=lambda r:(seen.append(r['deviation']),real(r))[1]\nh.trade(json.loads(sys.argv[1]))\nprint(seen)";
            let out = Command::new("python3").args(["-c", code, &line.to_string()]).env("PYTHONPATH", format!("{root}/tests/fake_mt5{}{root}/mt5", if cfg!(windows) { ";" } else { ":" })).env("TMPDIR", &own).output().unwrap();
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        assert_eq!(sent(Some(37)), "[37]");
        assert_eq!(sent(Some(0)), "[0]");
        assert_eq!(sent(None), "[20]");
        let _ = std::fs::remove_dir_all(own);
    }

    /// The real helper against a pretend terminal: connect, buy, close.
    #[test]
    #[cfg_attr(windows, ignore = "python -I skips the pretend terminal here, so this could reach the real MetaTrader")]
    fn trades_through_the_helper() {
        let root = env!("CARGO_MANIFEST_DIR");
        std::env::set_var("OPENVIEW_MT5_HELPER", format!("{root}/mt5/openview_mt5.py"));
        std::env::set_var("PYTHONPATH", format!("{root}/tests/fake_mt5"));
        let (tx, rx) = std::sync::mpsc::channel();
        let (etx, events) = std::sync::mpsc::channel();
        let out = Out { tx: etx, wake: Arc::new(|_| {}) };
        let thread = std::thread::spawn(move || run(rx, out, Switches::default()));
        let gold = Symbol::new(Source::Mt5, "XAUUSD");
        tx.send(Msg::Want(Want { charts: vec![(gold.clone(), 0)], watch: vec![gold], ..Want::default() })).unwrap();
        // The account and the answers come from separate helpers, in any order, so what the
        // account last held is kept while waiting for an answer.
        let held = std::cell::RefCell::new((Vec::new(), Vec::new()));
        let next = |until: Instant| {
            let e = events.recv_timeout(until.saturating_duration_since(Instant::now())).expect("helper event");
            match &e {
                Event::Positions(p) => held.borrow_mut().0 = p.clone(),
                Event::Resting(r) => held.borrow_mut().1 = r.clone(),
                _ => {}
            }
            e
        };
        let wait = |want: &dyn Fn(&Event) -> bool| {
            let until = Instant::now() + Duration::from_secs(20);
            loop {
                let e = next(until);
                if want(&e) {
                    return e;
                }
            }
        };
        let account = |want: &dyn Fn(&[Position], &[Resting]) -> bool| {
            let until = Instant::now() + Duration::from_secs(20);
            while !want(&held.borrow().0, &held.borrow().1) {
                next(until);
            }
            held.borrow().clone()
        };
        wait(&|e| matches!(e, Event::History(..)));
        tx.send(Msg::Order(1, Order::Market { symbol: "XAUUSD".into(), buy: true, volume: 0.1, sl: 1990.0, tp: 0.0, deviation: Some(37) }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(1, true, _)));
        let (p, _) = account(&|p, _| !p.is_empty());
        assert_eq!((p[0].volume, p[0].sl, p[0].buy), (0.1, 1990.0, true));
        // What the terminal says an order would take: 0.1 lots at 1:100.
        tx.send(Msg::Cost("XAUUSD".into(), true, 0.1, 0.0)).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Cost(..))), Event::Cost(c) if c.buy && c.volume == 0.1 && c.margin == Some(200.05)));
        tx.send(Msg::Order(2, Order::Modify { ticket: p[0].ticket, sl: 1995.0, tp: 2010.0 }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(2, true, _)));
        // The same stops again: MetaTrader's 10025 "No changes" is done, not failed.
        tx.send(Msg::Order(21, Order::Modify { ticket: p[0].ticket, sl: 1995.0, tp: 2010.0 }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(21, true, why) if why == UNCHANGED));
        tx.send(Msg::Order(22, Order::Modify { ticket: p[0].ticket, sl: 2100.0, tp: 0.0 }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(22, false, why) if why.starts_with("Stop loss or take profit")));
        tx.send(Msg::Order(3, Order::Close { ticket: p[0].ticket, volume: 0.0 }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(3, true, why) if why.is_empty()));
        account(&|p, _| p.is_empty());
        // Closed meanwhile, by a stop or in the terminal: nothing is left to do.
        for (id, order) in [(23, Order::Close { ticket: p[0].ticket, volume: 0.0 }), (24, Order::Modify { ticket: p[0].ticket, sl: 0.0, tp: 0.0 }), (25, Order::Cancel { ticket: 1 })] {
            tx.send(Msg::Order(id, order, demo())).unwrap();
            assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(got, true, why) if got == id && why == GONE));
        }
        tx.send(Msg::Order(4, Order::Market { symbol: "XAUUSD".into(), buy: false, volume: 99.0, sl: 0.0, tp: 0.0, deviation: None }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(4, false, _)));
        tx.send(Msg::Order(5, Order::Pending { symbol: "XAUUSD".into(), buy: true, stop: false, volume: 0.1, price: 1900.0, sl: 1890.0, tp: 1950.0 }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(5, true, _)));
        let (_, r) = account(&|_, r| !r.is_empty());
        assert_eq!((r[0].buy, r[0].stop, r[0].price, r[0].sl, r[0].magic), (true, false, 1900.0, 1890.0, MAGIC));
        // Another price keeps the order; across the market it becomes a stop order, never two.
        tx.send(Msg::Order(51, Order::Move { ticket: r[0].ticket, price: 1910.0, stop: false }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(51, true, _)));
        let (_, moved) = account(&|_, r| r.len() == 1 && r[0].price == 1910.0);
        assert_eq!((moved[0].ticket, moved[0].sl, moved[0].tp), (r[0].ticket, 1890.0, 1950.0));
        tx.send(Msg::Order(52, Order::Move { ticket: r[0].ticket, price: 2050.0, stop: true }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(52, true, _)));
        let (_, turned) = account(&|_, r| r.len() == 1 && r[0].price == 2050.0);
        assert_eq!((turned[0].buy, turned[0].stop, turned[0].volume), (true, true, 0.1));
        // A price the broker would refuse leaves the order as it was.
        tx.send(Msg::Order(53, Order::Move { ticket: turned[0].ticket, price: 2060.0, stop: false }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(53, false, _)));
        let (_, r) = account(&|_, r| r.len() == 1 && r[0].price == 2050.0);
        tx.send(Msg::Order(6, Order::Cancel { ticket: r[0].ticket }, demo())).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(6, true, _)));
        account(&|_, r| r.is_empty());
        drop(tx);
        thread.join().unwrap();
    }
}
