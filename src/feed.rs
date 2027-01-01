//! Live data. One thread per source; the UI sends what it wants to see.

use crate::core::{built_from, is_ticks, merge, opens, resample, secs, synthetic, Bar, Source, Symbol, MONTH};
use crate::mt5::{Account, By, Deal, Gate, Msg, Order, Position, Resting, Spec, Switches};
use crate::ticks::{Book, Tick as Change};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tungstenite::{stream::MaybeTlsStream, Message, WebSocket};

pub type Key = (Symbol, usize);

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Want {
    pub charts: Vec<Key>,
    pub watch: Vec<Symbol>,
    /// Charts that were scrolled back past their first candle: how many candles they want now.
    #[serde(default)]
    pub depth: Vec<(Key, usize)>,
    /// A phone asks its PC to change the MetaTrader account: the request's number and the account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switch: Option<(u64, u64)>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Event {
    History(Key, Vec<Bar>),
    /// How much of a chart's history has arrived, 0 to 1.
    Loading(Key, f32),
    /// The source has no candles for this chart, and why.
    NoData(Key, String),
    Bar(Key, Bar),
    /// Older candles for the front of a chart. The number says how many of its first candles
    /// they replace.
    Older(Key, usize, Vec<Bar>),
    /// The last candle brought up to date, and those after it. Tick candles may share a second,
    /// so they cannot be told apart by time as `Bar` does.
    Extend(Key, Vec<Bar>),
    /// Answer to a change of account: whether the terminal logged in, and why not.
    Login(bool, String),
    /// What the PC told this phone about its account; None when it told nothing.
    Pc(Option<Box<crate::cloud::PcAccount>>),
    /// Accounts the terminal has logged in to, the newest first, and those deleted from it.
    Seen(Vec<(u64, String)>, Vec<(u64, String)>),
    /// The terminal has another account: nothing known from before is true of it.
    Switched(Source),
    /// Last price and change since the day (or 24 h) open, in percent.
    Quote(Symbol, f64, f64),
    /// Best bid and ask.
    BidAsk(Symbol, f64, f64),
    Symbols(Source, Vec<String>),
    Status(Source, bool, String),
    Specs(Vec<Spec>),
    /// Money lost per lot when this symbol moves 1.0 against a position.
    Value(String, f64),
    Account(Account),
    Positions(Vec<Position>),
    Deals(Vec<Deal>),
    Resting(Vec<Resting>),
    /// Answer to a trading request: its id, whether it was done, and why not.
    Traded(u64, bool, String),
    /// What an order would take.
    Cost(crate::mt5::Cost),
}

impl Event {
    /// News that comes many times a second and may share a frame; the rest is shown at once.
    fn is_price(&self) -> bool {
        matches!(self, Event::Bar(..) | Event::Extend(..) | Event::Quote(..) | Event::BidAsk(..) | Event::Value(..) | Event::Account(_) | Event::Positions(_) | Event::Status(_, true, _))
    }
}

#[derive(Clone)]
pub(crate) struct Out {
    pub(crate) tx: Sender<Event>,
    /// Asks for a frame: at once, or when the next price is due.
    pub(crate) wake: std::sync::Arc<dyn Fn(bool) + Send + Sync>,
}
impl Out {
    pub(crate) fn send(&self, e: Event) -> bool {
        let now = !e.is_price();
        let ok = self.tx.send(e).is_ok();
        (self.wake)(now);
        ok
    }
}

pub struct Feeds {
    wants: Vec<Sender<Want>>,
    pub events: Receiver<Event>,
    last: Want,
    /// Absent where there is no MetaTrader: the demo and the phone.
    mt5: Option<Sender<Msg>>,
    hands: usize,
    next_id: u64,
    gate: Gate,
}

impl Feeds {
    pub fn start(demo: bool, may: Switches, wake: impl Fn(bool) + Send + Sync + 'static) -> Feeds {
        let (tx, events) = channel();
        let out = Out { tx, wake: std::sync::Arc::new(wake) };
        let mut wants = Vec::new();
        let mut spawn = |f: fn(Receiver<Want>, Out)| {
            let (wtx, wrx) = channel();
            wants.push(wtx);
            let o = out.clone();
            std::thread::spawn(move || f(wrx, o));
        };
        #[allow(unused_mut)]
        let mut mt5 = None;
        if demo {
            spawn(demo_loop);
        } else {
            spawn(binance_loop);
            // A phone has no MetaTrader: those prices come from your PC, through the account.
            #[cfg(not(target_os = "android"))]
            {
                let (tx, rx) = channel();
                let o = out.clone();
                std::thread::spawn(move || crate::mt5::run(rx, o, may));
                mt5 = Some(tx);
            }
            #[cfg(target_os = "android")]
            spawn(|rx, out: Out| crate::cloud::phone(rx, move |e| out.send(e)));
        }
        Feeds { wants, events, last: Want::default(), mt5, hands: 1, next_id: 0, gate: Gate { mt5: may, locked: false } }
    }

    /// No sources, and what would go to MetaTrader: for tests.
    #[doc(hidden)]
    pub fn probe() -> (Feeds, Receiver<Msg>) {
        let (tx, rx) = channel();
        let mt5 = Some(tx);
        (Feeds { wants: Vec::new(), events: channel().1, last: Want::default(), mt5, hands: 1, next_id: 0, gate: Gate::default() }, rx)
    }

    /// What may pass from now on. True when the charts' switch changed.
    pub fn guard(&mut self, gate: Gate) -> bool {
        let was = std::mem::replace(&mut self.gate, gate).mt5;
        if was != gate.mt5 {
            if let Some(tx) = &self.mt5 {
                let _ = tx.send(Msg::Switches(gate.mt5));
            }
        }
        if was.charts != gate.mt5.charts {
            let last = self.last.clone();
            self.tell(&last);
        }
        was.charts != gate.mt5.charts
    }

    /// Send a trading request once; its id comes back in `Event::Traded`. Every order leaves
    /// the app through here, so here is where the switch and the lock hold it back.
    pub fn order(&mut self, o: Order, by: By, of: (u64, String)) -> Result<u64, &'static str> {
        if let Some(why) = self.gate.refuses(by) {
            return Err(why);
        }
        self.next_id += 1;
        let sent = self.mt5.as_ref().is_some_and(|tx| tx.send(Msg::Order(self.next_id, o, of)).is_ok());
        sent.then_some(self.next_id).ok_or("MetaTrader 5 is not available here")
    }

    /// Change the terminal's account. The PIN lock holds it back like an order.
    pub fn login(&mut self, login: u64, server: &str, password: &str) -> Result<(), &'static str> {
        if self.gate.locked {
            return Err(crate::mt5::LOCKED);
        }
        let msg = Msg::Login { login, server: server.into(), password: password.into() };
        let sent = self.mt5.as_ref().is_some_and(|tx| tx.send(msg).is_ok());
        sent.then_some(()).ok_or("MetaTrader 5 is not available here")
    }

    /// The sources that are no terminal: the demo, the exchange, and the PC behind a phone.
    fn tell(&self, w: &Want) {
        let mut w = w.clone();
        if !self.gate.mt5.charts {
            w.charts.retain(|k| k.0.src != Source::Mt5);
            w.depth.retain(|d| d.0 .0.src != Source::Mt5);
            w.watch.retain(|s| s.src != Source::Mt5);
        }
        for s in &self.wants {
            let _ = s.send(w.clone());
        }
    }

    /// Ask the terminal what an order would take; answered with `Event::Cost`.
    pub fn cost(&self, symbol: &str, buy: bool, volume: f64, price: f64) {
        if let Some(tx) = &self.mt5 {
            let _ = tx.send(Msg::Cost(symbol.into(), buy, volume, price));
        }
    }

    /// How many orders may soon go out at once, so that as many helpers are ready.
    pub fn hands(&mut self, n: usize) {
        if n != std::mem::replace(&mut self.hands, n) {
            if let Some(tx) = &self.mt5 {
                let _ = tx.send(Msg::Hands(n));
            }
        }
    }

    /// How far back the trade history should go.
    pub fn history(&self, days: u32) {
        if let Some(tx) = &self.mt5 {
            let _ = tx.send(Msg::History(days));
        }
    }

    /// Show a symbol in MetaTrader's Market Watch, or take it out.
    pub fn select(&self, name: &str, on: bool) {
        if let Some(tx) = &self.mt5 {
            let _ = tx.send(Msg::Select(name.into(), on));
        }
    }

    /// Read the broker's symbols again soon.
    pub fn read_symbols(&self) {
        if let Some(tx) = &self.mt5 {
            let _ = tx.send(Msg::Symbols);
        }
    }

    /// Whether this chart is being kept up to date.
    pub fn wants_chart(&self, key: &Key) -> bool {
        self.last.charts.contains(key)
    }

    pub fn want(&mut self, w: Want) {
        if w != self.last {
            if let Some(tx) = &self.mt5 {
                let _ = tx.send(Msg::Want(w.clone()));
            }
            self.tell(&w);
            self.last = w;
        }
    }
}

/// Block until the first wish arrives, then keep taking the newest one.
fn latest(rx: &Receiver<Want>, want: &mut Want, wait: Duration) -> bool {
    match rx.recv_timeout(wait) {
        Ok(w) => *want = w,
        Err(RecvTimeoutError::Timeout) => {}
        Err(RecvTimeoutError::Disconnected) => return false,
    }
    while let Ok(w) = rx.try_recv() {
        *want = w;
    }
    true
}

// ---------------------------------------------------------------- Binance

/// Public market data only: no key, no account.
// Binance's market-data-only addresses first: some networks never answer the others.
const REST: [&str; 2] = ["https://data-api.binance.vision", "https://api.binance.com"];
const WS: [&str; 2] = ["wss://data-stream.binance.vision/ws", "wss://stream.binance.com:9443/ws"];
/// Candles asked for per chart.
const BARS: usize = 1000;
/// Where crypto prices come from when Binance does not answer.
const BYBIT: &[&str] = &["https://api.bybit.com"];
const BYBIT_WS: &str = "wss://stream.bybit.com/v5/public/spot";
/// The Binance address that answered last, tried first from then on.
static GOOD: AtomicUsize = AtomicUsize::new(0);
// shortcut: once on Bybit it stays there until Bybit fails or a restart; probe Binance again if that annoys.
static BACKUP: AtomicBool = AtomicBool::new(false);

/// Whether crypto prices are coming from Bybit instead of Binance.
pub fn on_backup() -> bool {
    BACKUP.load(Ordering::Relaxed)
}

fn bases(bybit: bool) -> Vec<String> {
    let (test, real) = if bybit { ("OPENVIEW_TEST_BYBIT", BYBIT) } else { ("OPENVIEW_TEST_REST", &REST[..]) };
    std::env::var(test).map_or_else(|_| real.iter().map(|s| s.to_string()).collect(), |t| t.split(',').map(String::from).collect())
}

/// The candles each exchange has, by length and name.
const BINANCE_BARS: [(i64, &str); 15] = [
    (1, "1s"), (60, "1m"), (180, "3m"), (300, "5m"), (900, "15m"), (1800, "30m"), (3600, "1h"), (7200, "2h"), (14400, "4h"),
    (21600, "6h"), (28800, "8h"), (43200, "12h"), (86400, "1d"), (604_800, "1w"), (MONTH, "1M"),
];
const BYBIT_BARS: [(i64, &str); 13] = [
    (60, "1"), (180, "3"), (300, "5"), (900, "15"), (1800, "30"), (3600, "60"), (7200, "120"), (14400, "240"), (21600, "360"),
    (43200, "720"), (86400, "D"), (604_800, "W"), (MONTH, "M"),
];

fn table(bybit: bool) -> &'static [(i64, &'static str)] {
    if bybit { &BYBIT_BARS } else { &BINANCE_BARS }
}

/// The exchange's own candles that `tf` is made of; None when it takes single trades.
fn base(tf: usize, bybit: bool) -> Option<i64> {
    let lengths: Vec<i64> = table(bybit).iter().map(|t| t.0).collect();
    built_from(tf, &lengths)
}

fn interval(base: i64, bybit: bool) -> Option<&'static str> {
    table(bybit).iter().find(|t| t.0 == base).map(|t| t.1)
}

/// Bybit lists candles newest first: [start ms, open, high, low, close, volume, turnover].
pub fn parse_bybit_klines(v: &Value) -> Vec<Bar> {
    let row = |r: &Value| Some(Bar { t: r.get(0)?.as_str()?.parse::<i64>().ok()? / 1000, o: num(r.get(1)?)?, h: num(r.get(2)?)?, l: num(r.get(3)?)?, c: num(r.get(4)?)?, v: num(r.get(5)?)? });
    let mut bars: Vec<Bar> = v["result"]["list"].as_array().into_iter().flatten().filter_map(row).collect();
    bars.reverse();
    bars
}

/// One Bybit websocket message.
pub fn parse_bybit_stream(text: &str) -> Option<Tick> {
    let v: Value = serde_json::from_str(text).ok()?;
    let topic = v.get("topic")?.as_str()?;
    let (kind, rest) = topic.split_once('.')?;
    let (mid, symbol) = rest.rsplit_once('.').unwrap_or(("", rest));
    let d = &v["data"];
    match kind {
        "kline" => {
            let k = d.get(0)?;
            let bar = Bar { t: k["start"].as_i64()? / 1000, o: num(&k["open"])?, h: num(&k["high"])?, l: num(&k["low"])?, c: num(&k["close"])?, v: num(&k["volume"])? };
            Some(Tick::Kline(symbol.into(), table(true).iter().find(|t| t.1 == mid)?.0, bar))
        }
        "tickers" => Some(Tick::Mini(symbol.into(), num(&d["lastPrice"])?, num(&d["price24hPcnt"])? * 100.0)),
        "publicTrade" => {
            let one = |x: &Value| Some(Change { ms: x["T"].as_i64()?, p: num(&x["p"])?, v: num(&x["v"])? });
            Some(Tick::Trades(symbol.into(), d.as_array()?.iter().filter_map(one).collect()))
        }
        // A later message may carry one side only; wait for one with both.
        "orderbook" => Some(Tick::Book(symbol.into(), num(d["b"].get(0)?.get(0)?)?, num(d["a"].get(0)?.get(0)?)?)),
        _ => None,
    }
}

/// Up to `BARS` candles, the newest or those before `before`, from whichever exchange answers:
/// the one in use first, then the other.
fn history(agent: &ureq::Agent, symbol: &str, base: i64, before: Option<i64>, progress: &mut dyn FnMut(usize)) -> Result<Vec<Bar>, String> {
    let mut err = String::new();
    let now = on_backup();
    for bybit in [now, !now] {
        let Some(name) = interval(base, bybit) else { continue };
        let until = |key: &str| before.map_or(String::new(), |t| format!("&{key}={}", t * 1000 - 1));
        let path = if bybit {
            format!("/v5/market/kline?category=spot&symbol={symbol}&interval={name}&limit={BARS}{}", until("end"))
        } else {
            format!("/api/v3/klines?symbol={symbol}&interval={name}&limit={BARS}{}", until("endTime"))
        };
        match get_json(agent, bybit, &path, progress) {
            Ok(v) => {
                let mut bars: Vec<Bar> = if bybit { parse_bybit_klines(&v) } else { v.as_array().into_iter().flatten().filter_map(parse_kline).collect() };
                bars.retain(|b| before.is_none_or(|t| b.t < t));
                if !bars.is_empty() {
                    if before.is_none() {
                        BACKUP.store(bybit, Ordering::Relaxed);
                    }
                    return Ok(bars);
                }
                if before.is_some() {
                    return Ok(bars);
                }
                if err.is_empty() {
                    err = format!("no candles for {symbol}");
                }
            }
            Err(e) => err = e,
        }
    }
    Err(err)
}

/// One Binance trade, from a list or a stream, with its number.
fn parse_trade(v: &Value) -> Option<(u64, Change)> {
    Some((v.get("a")?.as_u64()?, Change { ms: v.get("T")?.as_i64()?, p: num(v.get("p")?)?, v: num(v.get("q")?)? }))
}

/// Trades before the one numbered `before`, a few thousand at a time, and the number of the
/// first. Bybit gives out only the last few, so there OpenView keeps its own.
fn trades(agent: &ureq::Agent, symbol: &str, bybit: bool, mut before: Option<u64>) -> Result<(Vec<Change>, Option<u64>), String> {
    let mut out: Vec<Change> = Vec::new();
    if bybit {
        return Ok((out, None));
    }
    for _ in 0..4 {
        let (from, limit) = match before {
            Some(0) => break,
            Some(id) => (format!("&fromId={}", id.saturating_sub(1000)), id.min(1000)),
            None => (String::new(), 1000),
        };
        let v = get_json(agent, false, &format!("/api/v3/aggTrades?symbol={symbol}&limit={limit}{from}"), &mut |_| ())?;
        let page: Vec<_> = v.as_array().into_iter().flatten().filter_map(parse_trade).filter(|t| before.is_none_or(|id| t.0 < id)).collect();
        let Some(first) = page.first() else { break };
        before = Some(first.0);
        out.splice(..0, page.into_iter().map(|t| t.1));
    }
    Ok((out, before))
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok()).filter(|x: &f64| x.is_finite())
}

/// One REST kline row: [openTime, open, high, low, close, volume, ...].
pub fn parse_kline(row: &Value) -> Option<Bar> {
    Some(Bar {
        t: row.get(0)?.as_i64()? / 1000,
        o: num(row.get(1)?)?,
        h: num(row.get(2)?)?,
        l: num(row.get(3)?)?,
        c: num(row.get(4)?)?,
        v: num(row.get(5)?)?,
    })
}

#[derive(Debug, PartialEq)]
pub enum Tick {
    /// Symbol, candle length in seconds, candle.
    Kline(String, i64, Bar),
    Trades(String, Vec<Change>),
    Mini(String, f64, f64),
    /// Best bid and ask (`bookTicker`, the one stream without an event name).
    Book(String, f64, f64),
}

/// One websocket message.
pub fn parse_stream(text: &str) -> Option<Tick> {
    let v: Value = serde_json::from_str(text).ok()?;
    let symbol = v.get("s")?.as_str()?.to_string();
    if v.get("e").is_none() {
        return Some(Tick::Book(symbol, num(v.get("b")?)?, num(v.get("a")?)?));
    }
    match v.get("e")?.as_str()? {
        "kline" => {
            let k = v.get("k")?;
            let bar = Bar {
                t: k.get("t")?.as_i64()? / 1000,
                o: num(k.get("o")?)?,
                h: num(k.get("h")?)?,
                l: num(k.get("l")?)?,
                c: num(k.get("c")?)?,
                v: num(k.get("v")?)?,
            };
            let name = k.get("i")?.as_str()?;
            Some(Tick::Kline(symbol, table(false).iter().find(|t| t.1 == name)?.0, bar))
        }
        "aggTrade" => Some(Tick::Trades(symbol, vec![parse_trade(&v)?.1])),
        "24hrMiniTicker" => {
            let (c, o) = (num(v.get("c")?)?, num(v.get("o")?)?);
            Some(Tick::Mini(symbol, c, if o == 0.0 { 0.0 } else { (c - o) / o * 100.0 }))
        }
        _ => None,
    }
}

/// Only pairs that trade now: delisted and paused ones have no live data.
pub fn trading_pairs(info: &Value) -> Vec<String> {
    let live = |x: &&Value| x["status"] == "TRADING";
    info["symbols"].as_array().into_iter().flatten().filter(live).filter_map(|x| x["symbol"].as_str().map(String::from)).collect()
}

/// `rows` hears how many rows of a list of lists have arrived, as they arrive.
fn get_json(agent: &ureq::Agent, bybit: bool, path: &str, rows: &mut dyn FnMut(usize)) -> Result<Value, String> {
    let mut err = String::new();
    let bases = bases(bybit);
    let first = if bybit { 0 } else { GOOD.load(Ordering::Relaxed) };
    for at in (first..first + bases.len()).map(|i| i % bases.len()) {
        match agent.get(&format!("{}{path}", bases[at])).call() {
            Ok(mut r) => {
                let mut body = r.body_mut().with_config().limit(32 << 20).reader();
                let (mut text, mut chunk, mut ends) = (Vec::new(), [0u8; 8192], 0);
                loop {
                    let n = std::io::Read::read(&mut body, &mut chunk).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    text.extend_from_slice(&chunk[..n]);
                    ends += chunk[..n].iter().filter(|c| **c == b']').count();
                    rows(ends);
                }
                if !bybit {
                    GOOD.store(at, Ordering::Relaxed);
                }
                return serde_json::from_slice(&text).map_err(|e| e.to_string());
            }
            Err(e) => err = e.to_string(),
        }
    }
    Err(err)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        // An address that will not answer is given up on quickly.
        .timeout_connect(Some(Duration::from_secs(4)))
        .timeout_recv_response(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(20)))
        .tls_config(tls())
        .build()
        .into()
}

/// The list of symbols for the search box. It is large, so it never holds up a chart.
fn list_symbols(agent: ureq::Agent, out: Out) {
    loop {
        let pairs = get_json(&agent, false, "/api/v3/exchangeInfo?permissions=SPOT", &mut |_| ()).map(|v| trading_pairs(&v)).or_else(|e| {
            let v = get_json(&agent, true, "/v5/market/instruments-info?category=spot", &mut |_| ()).map_err(|_| e)?;
            let live = |x: &&Value| x["status"] == "Trading";
            Ok::<_, String>(v["result"]["list"].as_array().into_iter().flatten().filter(live).filter_map(|x| x["symbol"].as_str().map(String::from)).collect())
        });
        match pairs {
            Ok(pairs) => {
                out.send(Event::Symbols(Source::Binance, pairs));
                return;
            }
            Err(e) => {
                if !out.send(Event::Status(Source::Binance, false, crate::errors::BINANCE_DOWN.report(&e))) {
                    return;
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    }
}

/// Desktop uses the operating system's certificates; Android the bundled Mozilla list.
pub(crate) fn tls() -> ureq::tls::TlsConfig {
    #[cfg(not(target_os = "android"))]
    let c = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier);
    #[cfg(target_os = "android")]
    let c = ureq::tls::TlsConfig::builder();
    c.build()
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

fn connect(bybit: bool) -> Option<Ws> {
    let urls: &[&str] = if bybit { &[BYBIT_WS] } else { &WS };
    for &url in urls {
        if let Ok((ws, _)) = tungstenite::connect(url) {
            let tcp = match ws.get_ref() {
                MaybeTlsStream::Plain(s) => Some(s),
                #[cfg(not(target_os = "android"))]
                MaybeTlsStream::NativeTls(s) => Some(s.get_ref()),
                #[cfg(target_os = "android")]
                MaybeTlsStream::Rustls(s) => Some(s.get_ref()),
                _ => None,
            };
            if let Some(t) = tcp {
                let _ = t.set_read_timeout(Some(Duration::from_millis(250)));
            }
            return Some(ws);
        }
    }
    None
}

fn streams(w: &Want, bybit: bool) -> BTreeSet<String> {
    let mut s = BTreeSet::new();
    for (sym, tf) in &w.charts {
        if sym.src == Source::Binance {
            let low = sym.name.to_lowercase();
            let bars = base(*tf, bybit).and_then(|b| interval(b, bybit));
            s.insert(match (bars, bybit) {
                (Some(i), true) => format!("kline.{i}.{}", sym.name),
                (Some(i), false) => format!("{low}@kline_{i}"),
                (None, true) => format!("publicTrade.{}", sym.name),
                (None, false) => format!("{low}@aggTrade"),
            });
            s.insert(if bybit { format!("orderbook.1.{}", sym.name) } else { format!("{low}@bookTicker") });
        }
    }
    for sym in w.watch.iter().chain(w.charts.iter().map(|c| &c.0)) {
        if sym.src == Source::Binance {
            s.insert(if bybit { format!("tickers.{}", sym.name) } else { format!("{}@miniTicker", sym.name.to_lowercase()) });
        }
    }
    s
}

/// Pages of candles read for one chart before it has to be scrolled further.
const PAGES: usize = 12;
/// Trades read for each 1000 tick candles asked for.
const TRADES: usize = 40_000;

/// One chart made of the exchange's candles.
struct Loaded {
    base: i64,
    /// The candles it is made of, kept only where the exchange has none of this length.
    parts: Vec<Bar>,
    /// Its own candles so far, and when the first piece of it opens.
    count: usize,
    oldest: i64,
    pages: usize,
    /// The exchange has nothing older.
    whole: bool,
    busy: bool,
}

/// What a loading thread brings back.
enum Got {
    Bars(Key, Option<i64>, Result<Vec<Bar>, String>),
    Trades(String, Option<i64>, Result<(Vec<Change>, Option<u64>), String>),
}

/// Everything loaded from the exchange, and the threads that load more. History never holds up
/// the live prices, and charts load side by side.
struct Loader {
    agent: ureq::Agent,
    out: Out,
    charts: HashMap<Key, Loaded>,
    waiting: HashMap<Key, Instant>,
    books: BTreeMap<String, Book>,
    /// Trade number before which each book reads on.
    first: HashMap<String, Option<u64>>,
    trades: Vec<(String, Vec<Change>)>,
    flushed: Instant,
    tx: Sender<Got>,
    rx: Receiver<Got>,
    retry_at: Instant,
    bybit: bool,
}

impl Loader {
    fn new(agent: ureq::Agent, out: Out) -> Loader {
        let (tx, rx) = channel();
        Loader { agent, out, charts: HashMap::new(), waiting: HashMap::new(), books: BTreeMap::new(), first: HashMap::new(), trades: Vec::new(), flushed: Instant::now(), tx, rx, retry_at: Instant::now(), bybit: on_backup() }
    }

    /// After a break: everything is read again, so that the gap is filled.
    fn clear(&mut self) {
        self.charts.clear();
        self.waiting.clear();
        self.books.clear();
        self.first.clear();
        self.trades.clear();
    }

    fn read(&self, key: &Key, base: i64, before: Option<i64>) {
        let (agent, out, tx, key) = (self.agent.clone(), self.out.clone(), self.tx.clone(), key.clone());
        std::thread::spawn(move || {
            let mut told = 0;
            let mut progress = |rows: usize| {
                // Every 5% is enough to draw.
                let step = (rows * 20 / BARS).min(20);
                if before.is_none() && step > told {
                    told = step;
                    out.send(Event::Loading(key.clone(), step as f32 / 20.0));
                }
            };
            let bars = history(&agent, &key.0.name, base, before, &mut progress);
            let _ = tx.send(Got::Bars(key, before, bars));
        });
    }

    fn step(&mut self, want: &Want) {
        if self.bybit != on_backup() {
            // The other exchange has other candles and other prices.
            self.bybit = on_backup();
            self.books.clear();
            self.first.clear();
            let bybit = self.bybit;
            self.charts.retain(|k, c| base(k.1, bybit) == Some(c.base));
        }
        while let Ok(got) = self.rx.try_recv() {
            self.take(got, want);
        }
        self.charts.retain(|k, _| want.charts.contains(k));
        self.waiting.retain(|k, _| want.charts.contains(k));
        let mut ticked: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
        let may = Instant::now() >= self.retry_at;
        for key in want.charts.iter().filter(|k| k.0.src == Source::Binance) {
            let depth = want.depth.iter().find(|d| d.0 == *key).map_or(BARS, |d| d.1.max(BARS));
            let Some(base) = base(key.1, self.bybit) else {
                ticked.entry(key.0.name.clone()).or_default().push((key.1, depth));
                continue;
            };
            match self.charts.get_mut(key) {
                // Scrolled back, or made of so many small candles that one page was too few.
                Some(c) if may && !c.busy && !c.whole && c.count < depth && c.pages < PAGES * depth.div_ceil(BARS) => {
                    c.busy = true;
                    let before = Some(c.oldest);
                    self.read(key, base, before);
                }
                Some(_) => {}
                None if may && self.waiting.len() < 6 && !self.waiting.contains_key(key) => {
                    self.waiting.insert(key.clone(), Instant::now());
                    self.out.send(Event::Loading(key.clone(), 0.0));
                    self.read(key, base, None);
                }
                None => {}
            }
        }
        self.books.retain(|n, _| ticked.contains_key(n));
        for (name, charts) in ticked {
            let (budget, bybit) = (TRADES, self.bybit);
            let book = self.books.entry(name.clone()).or_insert_with(|| Book::new(Symbol::new(Source::Binance, &name), bybit.then(|| crate::ticks::exchange_file(&name)), budget));
            for e in book.want(&charts) {
                self.out.send(e);
            }
            if let Some(ask) = may.then(|| book.ask()).flatten() {
                let (agent, tx, before) = (self.agent.clone(), self.tx.clone(), self.first.get(&name).copied().flatten());
                std::thread::spawn(move || {
                    let got = trades(&agent, &name, bybit, before);
                    let _ = tx.send(Got::Trades(name, ask.before, got));
                });
            }
        }
        // Trades come by the hundred each second; ten looks a second are plenty.
        if self.flushed.elapsed() > Duration::from_millis(100) && !self.trades.is_empty() {
            self.flushed = Instant::now();
            for (name, new) in std::mem::take(&mut self.trades) {
                for e in self.books.get_mut(&name).map(|b| b.live(&new)).unwrap_or_default() {
                    self.out.send(e);
                }
            }
        }
    }

    fn fail(&mut self, e: &str) {
        self.out.send(Event::Status(Source::Binance, false, crate::errors::HISTORY.report(e)));
        self.retry_at = Instant::now() + Duration::from_secs(5);
    }

    fn take(&mut self, got: Got, want: &Want) {
        match got {
            Got::Bars(key, before, bars) => {
                self.waiting.remove(&key);
                if !want.charts.contains(&key) {
                    return;
                }
                let bars = match bars {
                    Ok(b) => b,
                    Err(e) => {
                        if let Some(c) = self.charts.get_mut(&key) {
                            c.busy = false;
                        }
                        return self.fail(&e);
                    }
                };
                let Some(from) = base(key.1, on_backup()) else { return };
                let own = from == secs(key.1);
                let few = bars.len() < BARS / 2;
                if before.is_none() {
                    let made = if own { bars.clone() } else { resample(key.1, &bars) };
                    let c = Loaded { base: from, count: made.len(), oldest: bars[0].t, parts: if own { Vec::new() } else { bars }, pages: 1, whole: few, busy: false };
                    self.charts.insert(key.clone(), c);
                    self.out.send(Event::History(key, made));
                    return;
                }
                // A break in between started this chart over: the page belongs to nothing.
                let Some(c) = self.charts.get_mut(&key).filter(|c| Some(c.oldest) == before) else { return };
                c.busy = false;
                c.pages += 1;
                c.whole = few;
                let Some(first) = bars.first() else { return };
                c.oldest = first.t;
                let event = if own {
                    c.count += bars.len();
                    Event::Older(key, 0, bars)
                } else {
                    c.parts.splice(..0, bars);
                    let made = resample(key.1, &c.parts);
                    c.count = made.len();
                    Event::History(key, made)
                };
                self.out.send(event);
            }
            Got::Trades(name, before, got) => {
                let Some(book) = self.books.get_mut(&name) else { return };
                match got {
                    Ok((new, first)) => {
                        let from = new.first().map_or(before.unwrap_or(0), |k| k.ms);
                        let events = book.older(before, from, &new, new.is_empty() || first == Some(0));
                        self.first.insert(name, first);
                        for e in events {
                            self.out.send(e);
                        }
                    }
                    Err(e) => {
                        book.failed();
                        self.fail(&e);
                    }
                }
            }
        }
    }

    /// A live candle of the exchange, for every chart made of it.
    fn bar(&mut self, name: &str, len: i64, b: Bar) {
        for (key, c) in self.charts.iter_mut().filter(|(k, c)| k.0.name == name && c.base == len) {
            let b = if c.parts.is_empty() {
                b
            } else {
                merge(&mut c.parts, b);
                let t = opens(key.1, b.t);
                let from = c.parts.partition_point(|x| x.t < t);
                match resample(key.1, &c.parts[from..]).first() {
                    Some(b) => *b,
                    None => continue,
                }
            };
            self.out.send(Event::Bar(key.clone(), b));
        }
    }

    fn trade(&mut self, name: String, new: Vec<Change>) {
        match self.trades.iter_mut().find(|t| t.0 == name) {
            Some(t) => t.1.extend(new),
            None => self.trades.push((name, new)),
        }
    }
}

fn binance_loop(rx: Receiver<Want>, out: Out) {
    let agent = agent();
    {
        let (agent, out) = (agent.clone(), out.clone());
        std::thread::spawn(move || list_symbols(agent, out));
    }
    let mut load = Loader::new(agent, out.clone());
    let mut want = Want::default();
    let mut ws: Option<Ws> = None;
    let mut bybit = false;
    let mut pinged = Instant::now();
    let mut subscribed: BTreeSet<String> = BTreeSet::new();
    let mut retry_at = Instant::now();
    let mut heard = Instant::now();
    let mut id = 0u64;
    let mut booked: HashMap<String, Instant> = HashMap::new();
    loop {
        let wait = if ws.is_some() { Duration::ZERO } else if load.waiting.is_empty() { Duration::from_millis(250) } else { Duration::from_millis(20) };
        if !latest(&rx, &mut want, wait) {
            return;
        }
        load.step(&want);
        if ws.is_some() && bybit != on_backup() {
            ws = None;
        }
        let mut need = streams(&want, on_backup());
        if ws.is_none() && !need.is_empty() && Instant::now() >= retry_at {
            bybit = on_backup();
            ws = connect(bybit);
            if ws.is_none() {
                ws = connect(!bybit);
                if ws.is_some() {
                    bybit = !bybit;
                    BACKUP.store(bybit, Ordering::Relaxed);
                    need = streams(&want, bybit);
                }
            }
            subscribed.clear();
            heard = Instant::now();
            if ws.is_none() {
                out.send(Event::Status(Source::Binance, false, crate::errors::BINANCE_DOWN.report("")));
                retry_at = Instant::now() + Duration::from_secs(5);
            }
        }
        let Some(sock) = ws.as_mut() else { continue };
        let mut dead = false;
        for (method, set) in [
            ("UNSUBSCRIBE", subscribed.difference(&need).cloned().collect::<Vec<_>>()),
            ("SUBSCRIBE", need.difference(&subscribed).cloned().collect::<Vec<_>>()),
        ] {
            if !set.is_empty() {
                if bybit {
                    // One each: Bybit refuses a whole request for one symbol it does not list.
                    let op = method.to_lowercase();
                    for topic in set {
                        dead |= sock.send(Message::text(serde_json::json!({"op": op, "args": [topic]}).to_string())).is_err();
                    }
                } else {
                    id += 1;
                    let msg = serde_json::json!({"method": method, "params": set, "id": id}).to_string();
                    dead |= sock.send(Message::text(msg)).is_err();
                }
            }
        }
        subscribed = need;
        if bybit && pinged.elapsed() > Duration::from_secs(20) {
            pinged = Instant::now();
            dead |= sock.send(Message::text(r#"{"op":"ping"}"#)).is_err();
        }
        match sock.read() {
            Ok(Message::Text(t)) => {
                heard = Instant::now();
                match if bybit { parse_bybit_stream(&t) } else { parse_stream(&t) } {
                    Some(Tick::Kline(s, len, bar)) => {
                        load.bar(&s, len, bar);
                        out.send(Event::Status(Source::Binance, true, if bybit { "Live from Bybit".into() } else { "Live".into() }));
                    }
                    Some(Tick::Trades(s, new)) => {
                        load.trade(s, new);
                        out.send(Event::Status(Source::Binance, true, if bybit { "Live from Bybit".into() } else { "Live".into() }));
                    }
                    // Books change hundreds of times a second; four a second is plenty.
                    Some(Tick::Book(s, bid, ask)) if booked.get(&s).is_none_or(|t: &Instant| t.elapsed() > Duration::from_millis(250)) => {
                        booked.insert(s.clone(), Instant::now());
                        out.send(Event::BidAsk(Symbol::new(Source::Binance, &s), bid, ask));
                    }
                    Some(Tick::Mini(s, last, chg)) => {
                        out.send(Event::Quote(Symbol::new(Source::Binance, &s), last, chg));
                    }
                    Some(Tick::Book(..)) | None => {}
                }
            }
            Ok(Message::Close(_)) => dead = true,
            Ok(_) => {
                let _ = sock.flush();
            }
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => dead = true,
        }
        if dead || (!subscribed.is_empty() && heard.elapsed() > Duration::from_secs(30)) {
            ws = None;
            // Reload history so the gap is filled.
            load.clear();
            out.send(Event::Status(Source::Binance, false, "Reconnecting".into()));
            retry_at = Instant::now() + Duration::from_secs(2);
        }
    }
}

// ---------------------------------------------------------------- offline demo

fn demo_base(name: &str) -> f64 {
    match name {
        "BTCUSDT" => 97_000.0,
        "ETHUSDT" => 3_400.0,
        "XAUUSD" | "PAXGUSDT" => 2_650.0,
        "EURUSD" => 1.04,
        "GBPUSD" => 1.25,
        "USDJPY" => 156.0,
        _ => 100.0 + name.bytes().map(|b| b as f64).sum::<f64>() % 300.0,
    }
}

/// Made-up candles of any timeframe, the last one holding `end`.
fn demo_bars(n: usize, tf: usize, end: i64, base: f64, seed: u64) -> Vec<Bar> {
    let mut bars = synthetic(n, secs(tf).max(1), opens(tf, end), base, seed);
    let mut t = opens(tf, end);
    for b in bars.iter_mut().rev() {
        b.t = t;
        // Ticks come a few to the second.
        t = if is_ticks(tf) { t - i64::from(b.v > 900.0) * ((crate::core::parts(tf).1 + 2) / 3) } else { opens(tf, t - 1) };
    }
    bars
}

/// Synthetic data for screenshots and UI testing (`OPENVIEW_DEMO=1`).
fn demo_loop(rx: Receiver<Want>, out: Out) {
    let mut want = Want::default();
    let mut series: HashMap<Key, Vec<Bar>> = HashMap::new();
    let mut tick = 0u64;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    out.send(Event::Symbols(Source::Mt5, ["XAUUSD", "XAGUSD", "EURUSD", "GBPUSD", "USDJPY", "USOIL"].map(String::from).to_vec()));
    loop {
        if !latest(&rx, &mut want, Duration::from_secs(1)) {
            return;
        }
        tick += 1;
        series.retain(|k, _| want.charts.contains(k));
        for key in &want.charts {
            let depth = want.depth.iter().find(|d| d.0 == *key).map_or(1000, |d| d.1);
            let seed = key.0.name.bytes().map(u64::from).sum::<u64>() + key.1 as u64;
            if let Some(bars) = series.get_mut(key) {
                if bars.len() < depth {
                    let mut more = demo_bars(depth - bars.len() + 1, key.1, bars[0].t, demo_base(&key.0.name), seed + 1);
                    more.pop();
                    // Its last price meets the first one here.
                    let k = bars[0].o / more.last().map_or(bars[0].o, |b| b.c);
                    more.iter_mut().for_each(|b| *b = Bar { t: b.t, o: b.o * k, h: b.h * k, l: b.l * k, c: b.c * k, v: b.v });
                    bars.splice(..0, more.iter().copied());
                    out.send(Event::Older(key.clone(), 0, more));
                }
                let mut b = *bars.last().unwrap();
                b.c *= 1.0 + ((tick * 7 + seed) % 11) as f64 * 0.00004 - 0.0002;
                b.h = b.h.max(b.c);
                b.l = b.l.min(b.c);
                if is_ticks(key.1) {
                    *bars.last_mut().unwrap() = b;
                    let next = Bar { t: now + tick as i64, o: b.c, h: b.c, l: b.c, c: b.c, v: 1.0 };
                    bars.push(next);
                    out.send(Event::Extend(key.clone(), vec![b, next]));
                    continue;
                }
                let t = opens(key.1, now + tick as i64);
                if t > b.t {
                    b = Bar { t, o: b.c, h: b.c, l: b.c, c: b.c, v: 1.0 };
                }
                merge(bars, b);
                out.send(Event::Bar(key.clone(), b));
            } else {
                let bars = demo_bars(depth, key.1, now, demo_base(&key.0.name), seed);
                series.insert(key.clone(), bars.clone());
                out.send(Event::History(key.clone(), bars));
            }
        }
        for (i, s) in want.watch.iter().enumerate() {
            let chg = ((i as f64 * 1.7 + tick as f64 / 9.0).sin()) * 2.1;
            let last = series.iter().find(|(k, _)| k.0 == *s).and_then(|(_, v)| v.last()).map(|b| b.c);
            let last = last.unwrap_or(demo_base(&s.name) * (1.0 + chg / 100.0));
            out.send(Event::BidAsk(s.clone(), last * 0.99999, last * 1.00003));
            out.send(Event::Quote(s.clone(), last, chg));
        }
        for src in [Source::Binance, Source::Mt5] {
            out.send(Event::Status(src, true, "Demo data".into()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_pairs_that_trade() {
        let v = serde_json::json!({"symbols": [{"symbol": "BTCUSDT", "status": "TRADING"}, {"symbol": "EOSETH", "status": "BREAK"}]});
        assert_eq!(trading_pairs(&v), ["BTCUSDT"]);
    }

    #[test]
    fn parses_binance_messages() {
        let row: Value = serde_json::from_str(r#"[1700000000000,"1.5","2.0","1.0","1.8","10.5",1700000059999]"#).unwrap();
        assert_eq!(parse_kline(&row), Some(Bar { t: 1_700_000_000, o: 1.5, h: 2.0, l: 1.0, c: 1.8, v: 10.5 }));
        let k = r#"{"e":"kline","E":1,"s":"BTCUSDT","k":{"t":60000,"T":119999,"s":"BTCUSDT","i":"1m","o":"1","c":"2","h":"3","l":"0.5","v":"4","x":false}}"#;
        assert!(matches!(parse_stream(k), Some(Tick::Kline(s, 60, b)) if s == "BTCUSDT" && b.t == 60 && b.h == 3.0));
        let m = r#"{"e":"24hrMiniTicker","E":1,"s":"ETHUSDT","c":"110","o":"100","h":"1","l":"1","v":"1","q":"1"}"#;
        assert_eq!(parse_stream(m), Some(Tick::Mini("ETHUSDT".into(), 110.0, 10.0)));
        let a = r#"{"e":"aggTrade","E":2,"s":"BTCUSDT","a":12,"p":"9","q":"0.1","T":5}"#;
        assert_eq!(parse_stream(a), Some(Tick::Trades("BTCUSDT".into(), vec![Change { ms: 5, p: 9.0, v: 0.1 }])));
        assert_eq!(parse_stream(r#"{"result":null,"id":1}"#), None);
        let t = r#"{"u":1,"s":"BNBUSDT","b":"25.35","B":"31","a":"25.36","A":"40"}"#;
        assert_eq!(parse_stream(t), Some(Tick::Book("BNBUSDT".into(), 25.35, 25.36)));
    }

    #[test]
    fn parses_bybit_messages() {
        let v = serde_json::json!({"retCode": 0, "result": {"list": [["120000","2","3","1","2.5","7","0"], ["60000","1","2","0.5","2","5","0"]]}});
        let bars = parse_bybit_klines(&v);
        assert_eq!((bars[0].t, bars[1].t, bars[1].h), (60, 120, 3.0));
        let k = r#"{"topic":"kline.60.BTCUSDT","data":[{"start":60000,"open":"1","close":"2","high":"3","low":"0.5","volume":"4"}]}"#;
        assert!(matches!(parse_bybit_stream(k), Some(Tick::Kline(s, 3600, b)) if s == "BTCUSDT" && b.c == 2.0));
        let m = r#"{"topic":"tickers.ETHUSDT","data":{"lastPrice":"110","price24hPcnt":"0.1"}}"#;
        assert_eq!(parse_bybit_stream(m), Some(Tick::Mini("ETHUSDT".into(), 110.0, 10.0)));
        let o = r#"{"topic":"orderbook.1.BNBUSDT","data":{"s":"BNBUSDT","b":[["25","1"]],"a":[["26","1"]]}}"#;
        assert_eq!(parse_bybit_stream(o), Some(Tick::Book("BNBUSDT".into(), 25.0, 26.0)));
        let t = r#"{"topic":"publicTrade.BTCUSDT","data":[{"T":5,"s":"BTCUSDT","S":"Buy","v":"0.1","p":"9"}]}"#;
        assert_eq!(parse_bybit_stream(t), Some(Tick::Trades("BTCUSDT".into(), vec![Change { ms: 5, p: 9.0, v: 0.1 }])));
        assert_eq!(parse_bybit_stream(r#"{"success":true,"op":"ping"}"#), None);
    }

}

#[cfg(test)]
mod loader_tests {
    use super::*;
    use crate::core::read_timeframe;
    use std::io::{BufRead, BufReader, Write};

    /// The last moment of the pretend exchange, in seconds.
    const NOW: i64 = 1_700_000_000;

    /// A stand-in exchange: one-second and one-minute candles, and four trades a second.
    fn exchange() -> String {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in server.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut r = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    while r.read_line(&mut line).unwrap_or(0) > 0 {
                        let mut skip = String::new();
                        while r.read_line(&mut skip).unwrap_or(0) > 2 {
                            skip.clear();
                        }
                        let get = |k: &str| line.split([' ', '?', '&']).find_map(|p| p.strip_prefix(&format!("{k}=")).map(String::from));
                        let limit: i64 = get("limit").unwrap().parse().unwrap();
                        let body = if line.contains("aggTrades") {
                            let last = 60_000;
                            let from = get("fromId").map_or(last - limit + 1, |f| f.parse().unwrap());
                            Value::from((from..from + limit).map(|a| serde_json::json!({"a": a, "p": (100 + a % 7).to_string(), "q": "1", "T": NOW * 1000 - (last - a) * 250})).collect::<Vec<_>>())
                        } else {
                            let step = if get("interval").as_deref() == Some("1s") { 1 } else { 60 };
                            let end = get("endTime").map_or(NOW, |e| e.parse::<i64>().unwrap().div_euclid(1000)).div_euclid(step) * step;
                            Value::from((0..limit).rev().map(|k| serde_json::json!([(end - k * step) * 1000, "1", "3", "0.5", "2", "1"])).collect::<Vec<_>>())
                        }
                        .to_string();
                        if write!(&stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).is_err() {
                            break;
                        }
                        line.clear();
                    }
                });
            }
        });
        base
    }

    #[test]
    fn loads_pages_until_a_chart_is_full_and_further_when_scrolled() {
        std::env::set_var("OPENVIEW_TEST_REST", exchange());
        let (tx, rx) = channel();
        let mut load = Loader::new(agent(), Out { tx, wake: std::sync::Arc::new(|_| ()) });
        let key = |t: &str| (Symbol::new(Source::Binance, "BTCUSDT"), read_timeframe(t).unwrap());
        let mut want = Want { charts: ["1m", "7m", "10s", "10T"].map(key).to_vec(), ..Want::default() };
        let mut bars: HashMap<usize, Vec<Bar>> = HashMap::new();
        let mut run = |want: &Want, bars: &mut HashMap<usize, Vec<Bar>>, done: &dyn Fn(&HashMap<usize, Vec<Bar>>) -> bool| {
            let start = Instant::now();
            while !done(bars) {
                assert!(start.elapsed() < Duration::from_secs(30), "stuck at {:?}", bars.iter().map(|b| (crate::core::label(*b.0), b.1.len())).collect::<Vec<_>>());
                load.step(want);
                for e in rx.try_iter() {
                    match e {
                        Event::History(k, b) => drop(bars.insert(k.1, b)),
                        Event::Older(k, n, b) => drop(bars.get_mut(&k.1).unwrap().splice(..n, b)),
                        Event::Status(_, false, why) => panic!("{why}"),
                        _ => {}
                    }
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        run(&want, &mut bars, &|b| b.len() == 4 && b.values().all(|b| b.len() >= 1000));
        for (tf, b) in &bars {
            assert!(b.windows(2).all(|w| w[0].t < w[1].t || is_ticks(*tf) && w[0].t == w[1].t), "{}", crate::core::label(*tf));
        }
        let ten = &bars[&key("10s").1];
        assert!(ten[1..ten.len() - 1].iter().all(|b| b.v == 10.0), "ten whole seconds in each");
        let ticks = &bars[&key("10T").1];
        assert!(ticks[1..ticks.len() - 1].iter().all(|b| b.v == 10.0), "ten trades in each");
        want.depth = vec![(key("1m"), 2500), (key("10T"), 1800)];
        run(&want, &mut bars, &|b| b[&key("1m").1].len() >= 2500 && b[&key("10T").1].len() >= 1800);
    }
}

#[cfg(test)]
mod load_time {
    use super::*;

    /// `cargo test --release load_time -- --ignored --nocapture` with tests' stand-in server.
    #[test]
    #[ignore]
    fn first_candles() {
        let (wtx, wrx) = channel();
        let (tx, rx) = channel();
        let out = Out { tx, wake: std::sync::Arc::new(|_| ()) };
        let start = Instant::now();
        std::thread::spawn(move || binance_loop(wrx, out));
        wtx.send(Want { charts: vec![(Symbol::new(Source::Binance, "ETHUSDT"), 0)], ..Want::default() }).unwrap();
        for e in rx.iter() {
            if matches!(e, Event::History(..)) {
                println!("candles after {} ms", start.elapsed().as_millis());
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(90), "no candles");
        }
    }
}
