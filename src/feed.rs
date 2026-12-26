//! Live data. One thread per source; the UI sends what it wants to see.

use crate::core::{merge, synthetic, Bar, Source, Symbol, TIMEFRAMES};
use crate::mt5::{Account, Deal, Msg, Order, Position, Spec};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tungstenite::{stream::MaybeTlsStream, Message, WebSocket};

pub type Key = (Symbol, usize);

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Want {
    pub charts: Vec<Key>,
    pub watch: Vec<Symbol>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Event {
    History(Key, Vec<Bar>),
    /// How much of a chart's history has arrived, 0 to 1.
    Loading(Key, f32),
    /// The source has no candles for this chart, and why.
    NoData(Key, String),
    Bar(Key, Bar),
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
    /// Answer to a trading request: its id, whether it was done, and why not.
    Traded(u64, bool, String),
}

#[derive(Clone)]
pub(crate) struct Out {
    pub(crate) tx: Sender<Event>,
    pub(crate) wake: std::sync::Arc<dyn Fn() + Send + Sync>,
}
impl Out {
    pub(crate) fn send(&self, e: Event) -> bool {
        let ok = self.tx.send(e).is_ok();
        (self.wake)();
        ok
    }
}

pub struct Feeds {
    wants: Vec<Sender<Want>>,
    pub events: Receiver<Event>,
    last: Want,
    /// Absent where there is no MetaTrader: the demo and the phone.
    mt5: Option<Sender<Msg>>,
    next_id: u64,
}

impl Feeds {
    pub fn start(demo: bool, wake: impl Fn() + Send + Sync + 'static) -> Feeds {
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
                std::thread::spawn(move || crate::mt5::run(rx, o));
                mt5 = Some(tx);
            }
            #[cfg(target_os = "android")]
            spawn(|rx, out: Out| crate::cloud::phone(rx, move |e| out.send(e)));
        }
        Feeds { wants, events, last: Want::default(), mt5, next_id: 0 }
    }

    /// Send a trading request once; its id comes back in `Event::Traded`.
    pub fn order(&mut self, o: Order) -> Option<u64> {
        self.next_id += 1;
        self.mt5.as_ref()?.send(Msg::Order(self.next_id, o)).ok()?;
        Some(self.next_id)
    }

    /// How far back the trade history should go.
    pub fn history(&self, days: u32) {
        if let Some(tx) = &self.mt5 {
            let _ = tx.send(Msg::History(days));
        }
    }

    pub fn want(&mut self, w: Want) {
        if w != self.last {
            if let Some(tx) = &self.mt5 {
                let _ = tx.send(Msg::Want(w.clone()));
            }
            for s in &self.wants {
                let _ = s.send(w.clone());
            }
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
/// The address that answered last, tried first from then on.
static GOOD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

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
    Kline(String, String, Bar),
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
            Some(Tick::Kline(symbol, k.get("i")?.as_str()?.to_string(), bar))
        }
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
fn get_json(agent: &ureq::Agent, path: &str, rows: &mut dyn FnMut(usize)) -> Result<Value, String> {
    use std::sync::atomic::Ordering;
    let mut err = String::new();
    let test = std::env::var("OPENVIEW_TEST_REST").ok();
    let bases: Vec<&str> = test.as_deref().map_or_else(|| REST.to_vec(), |t| t.split(',').collect());
    let first = GOOD.load(Ordering::Relaxed);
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
                GOOD.store(at, Ordering::Relaxed);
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
        match get_json(&agent, "/api/v3/exchangeInfo?permissions=SPOT", &mut |_| ()) {
            Ok(v) => {
                out.send(Event::Symbols(Source::Binance, trading_pairs(&v)));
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

fn connect() -> Option<Ws> {
    for url in WS {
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

fn streams(w: &Want) -> BTreeSet<String> {
    let mut s = BTreeSet::new();
    for (sym, tf) in &w.charts {
        if sym.src == Source::Binance {
            s.insert(format!("{}@kline_{}", sym.name.to_lowercase(), TIMEFRAMES[*tf].1));
            s.insert(format!("{}@bookTicker", sym.name.to_lowercase()));
        }
    }
    for sym in w.watch.iter().chain(w.charts.iter().map(|c| &c.0)) {
        if sym.src == Source::Binance {
            s.insert(format!("{}@miniTicker", sym.name.to_lowercase()));
        }
    }
    s
}

fn binance_loop(rx: Receiver<Want>, out: Out) {
    let agent = agent();
    {
        let (agent, out) = (agent.clone(), out.clone());
        std::thread::spawn(move || list_symbols(agent, out));
    }
    let mut want = Want::default();
    let mut ws: Option<Ws> = None;
    let mut subscribed: BTreeSet<String> = BTreeSet::new();
    let mut loaded: HashMap<Key, Instant> = HashMap::new();
    let mut retry_at = Instant::now();
    let mut heard = Instant::now();
    let mut id = 0u64;
    let mut booked: HashMap<String, Instant> = HashMap::new();
    loop {
        let wait = if ws.is_some() { Duration::ZERO } else { Duration::from_millis(250) };
        if !latest(&rx, &mut want, wait) {
            return;
        }
        let need = streams(&want);
        // History for charts that are new, or that were loaded before a disconnect.
        loaded.retain(|k, _| want.charts.contains(k));
        if Instant::now() >= retry_at {
            for key in want.charts.iter().filter(|k| k.0.src == Source::Binance) {
                if loaded.contains_key(key) {
                    continue;
                }
                let path = format!("/api/v3/klines?symbol={}&interval={}&limit={BARS}", key.0.name, TIMEFRAMES[key.1].1);
                out.send(Event::Loading(key.clone(), 0.0));
                let mut told = 0;
                let mut progress = |rows: usize| {
                    // Every 5% is enough to draw.
                    let step = (rows * 20 / BARS).min(20);
                    if step > told {
                        told = step;
                        out.send(Event::Loading(key.clone(), step as f32 / 20.0));
                    }
                };
                match get_json(&agent, &path, &mut progress) {
                    Ok(v) => {
                        let bars = v.as_array().into_iter().flatten().filter_map(parse_kline).collect();
                        loaded.insert(key.clone(), Instant::now());
                        out.send(Event::History(key.clone(), bars));
                    }
                    Err(e) => {
                        out.send(Event::Status(Source::Binance, false, crate::errors::HISTORY.report(&e)));
                        retry_at = Instant::now() + Duration::from_secs(5);
                        break;
                    }
                }
            }
        }
        if ws.is_none() && !need.is_empty() && Instant::now() >= retry_at {
            ws = connect();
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
                id += 1;
                let msg = serde_json::json!({"method": method, "params": set, "id": id}).to_string();
                dead |= sock.send(Message::text(msg)).is_err();
            }
        }
        subscribed = need;
        match sock.read() {
            Ok(Message::Text(t)) => {
                heard = Instant::now();
                match parse_stream(&t) {
                    Some(Tick::Kline(s, i, bar)) => {
                        if let Some(tf) = TIMEFRAMES.iter().position(|x| x.1 == i) {
                            out.send(Event::Bar((Symbol::new(Source::Binance, &s), tf), bar));
                            out.send(Event::Status(Source::Binance, true, "Live".into()));
                        }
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
            loaded.clear();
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

/// Synthetic data for screenshots and UI testing (`OPENVIEW_DEMO=1`).
fn demo_loop(rx: Receiver<Want>, out: Out) {
    let mut want = Want::default();
    let mut series: HashMap<Key, Vec<Bar>> = HashMap::new();
    let mut tick = 0u64;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    loop {
        if !latest(&rx, &mut want, Duration::from_secs(1)) {
            return;
        }
        tick += 1;
        series.retain(|k, _| want.charts.contains(k));
        for key in &want.charts {
            let seed = key.0.name.bytes().map(u64::from).sum::<u64>() + key.1 as u64;
            if let Some(bars) = series.get_mut(key) {
                let mut b = *bars.last().unwrap();
                b.c *= 1.0 + ((tick * 7 + seed) % 11) as f64 * 0.00004 - 0.0002;
                b.h = b.h.max(b.c);
                b.l = b.l.min(b.c);
                merge(bars, b);
                out.send(Event::Bar(key.clone(), b));
            } else {
                let tf = TIMEFRAMES[key.1].2;
                let bars = synthetic(1000, tf, now / tf * tf, demo_base(&key.0.name), seed);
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
        assert!(matches!(parse_stream(k), Some(Tick::Kline(s, i, b)) if s == "BTCUSDT" && i == "1m" && b.t == 60 && b.h == 3.0));
        let m = r#"{"e":"24hrMiniTicker","E":1,"s":"ETHUSDT","c":"110","o":"100","h":"1","l":"1","v":"1","q":"1"}"#;
        assert_eq!(parse_stream(m), Some(Tick::Mini("ETHUSDT".into(), 110.0, 10.0)));
        assert_eq!(parse_stream(r#"{"result":null,"id":1}"#), None);
        let t = r#"{"u":1,"s":"BNBUSDT","b":"25.35","B":"31","a":"25.36","A":"40"}"#;
        assert_eq!(parse_stream(t), Some(Tick::Book("BNBUSDT".into(), 25.35, 25.36)));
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
        let out = Out { tx, wake: std::sync::Arc::new(|| ()) };
        let start = Instant::now();
        std::thread::spawn(move || binance_loop(wrx, out));
        wtx.send(Want { charts: vec![(Symbol::new(Source::Binance, "ETHUSDT"), 0)], watch: Vec::new() }).unwrap();
        for e in rx.iter() {
            if matches!(e, Event::History(..)) {
                println!("candles after {} ms", start.elapsed().as_millis());
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(90), "no candles");
        }
    }
}
