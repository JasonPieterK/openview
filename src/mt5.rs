//! MetaTrader 5: runs the Python helper, turns its lines into events and sends it requests.

use crate::core::{Bar, Source, Symbol, TIMEFRAMES};
use crate::feed::{Event, Out, Want};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub login: u64,
    pub server: String,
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
}

impl Spec {
    /// The nearest volume the broker accepts.
    pub fn clamp(&self, volume: f64) -> f64 {
        let step = if self.step > 0.0 { self.step } else { 0.01 };
        let v = (volume / step).round() * step;
        // Rounding again removes the float tail of the multiplication.
        (v.clamp(self.min.max(step), if self.max > 0.0 { self.max } else { f64::MAX }) * 1e8).round() / 1e8
    }
}

/// A trading request. Sent once; never repeated.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Market { symbol: String, buy: bool, volume: f64, sl: f64, tp: f64 },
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
    Order(u64, Order),
    History(u32),
}

fn want_line(w: &Want) -> Value {
    let charts: Vec<Value> = w.charts.iter().filter(|k| k.0.src == Source::Mt5).map(|(s, tf)| json!([s.name, TIMEFRAMES[*tf].2])).collect();
    let mut watch: Vec<&str> = w.watch.iter().chain(w.charts.iter().map(|c| &c.0)).filter(|s| s.src == Source::Mt5).map(|s| s.name.as_str()).collect();
    watch.sort_unstable();
    watch.dedup();
    json!({"cmd": "want", "charts": charts, "watch": watch})
}

fn order_line(id: u64, o: &Order) -> Value {
    match o {
        Order::Market { symbol, buy, volume, sl, tp } => json!({"cmd": "order", "id": id, "symbol": symbol, "side": if *buy { "buy" } else { "sell" }, "volume": volume, "sl": sl, "tp": tp}),
        Order::Close { ticket, volume } => json!({"cmd": "close", "id": id, "ticket": ticket, "volume": volume}),
        Order::Modify { ticket, sl, tp } => json!({"cmd": "modify", "id": id, "ticket": ticket, "sl": sl, "tp": tp}),
        Order::Pending { symbol, buy, stop, volume, price, sl, tp } => json!({"cmd": "pending", "id": id, "symbol": symbol, "side": if *buy { "buy" } else { "sell" }, "stop": stop, "volume": volume, "price": price, "sl": sl, "tp": tp}),
        Order::Cancel { ticket } => json!({"cmd": "cancel", "id": id, "ticket": ticket}),
        Order::Move { ticket, price, stop } => json!({"cmd": "move", "id": id, "ticket": ticket, "price": price, "stop": stop}),
    }
}

fn bar(v: &Value) -> Option<Bar> {
    let n = |i: usize| v.get(i)?.as_f64().filter(|x| x.is_finite());
    Some(Bar { t: v.get(0)?.as_i64()?, o: n(1)?, h: n(2)?, l: n(3)?, c: n(4)?, v: n(5)? })
}

fn frame(v: &Value) -> Option<usize> {
    let secs = v["tf"].as_i64()?;
    TIMEFRAMES.iter().position(|t| t.2 == secs)
}

/// One line from the helper.
pub fn parse(line: &str) -> Vec<Event> {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return Vec::new() };
    let symbol = || v["symbol"].as_str().map(|s| Symbol::new(Source::Mt5, s));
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
        "bars" => one(symbol().zip(frame(&v)).map(|(s, tf)| Event::History((s, tf), v["bars"].as_array().into_iter().flatten().filter_map(bar).collect()))),
        "bar" => one(symbol().zip(frame(&v)).zip(bar(&v["bar"])).map(|((s, tf), b)| Event::Bar((s, tf), b))),
        "nodata" => one(symbol().zip(frame(&v)).map(|(s, tf)| Event::NoData((s, tf), v["text"].as_str().unwrap_or("").to_string()))),
        "quote" => {
            let Some((s, last)) = symbol().zip(v["last"].as_f64()) else { return Vec::new() };
            let mut out = vec![Event::Quote(s.clone(), last, v["chg"].as_f64().unwrap_or(0.0))];
            if let Some(ask) = v["ask"].as_f64() {
                out.push(Event::BidAsk(s, last, ask));
            }
            out
        }
        "value" => one(symbol().zip(v["per_unit"].as_f64()).map(|(s, p)| Event::Value(s.name, p))),
        "account" => one(serde_json::from_value(data()).ok().map(Event::Account)),
        "positions" => one(serde_json::from_value(data()).ok().map(Event::Positions)),
        "orders" => one(serde_json::from_value(data()).ok().map(Event::Resting)),
        "deals" => one(serde_json::from_value(data()).ok().map(Event::Deals)),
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

/// Extra helpers that only send orders.
const SENDERS: usize = 4;

struct Running {
    child: Child,
    stdin: ChildStdin,
}

impl Running {
    fn send(&mut self, v: &Value) -> bool {
        writeln!(self.stdin, "{v}").and_then(|_| self.stdin.flush()).is_ok()
    }
}

fn start(out: &Out, waiting: &Waiting, orders: bool, fresh: &Sender<()>) -> Option<Running> {
    let (python, script) = helper()?;
    let mut c = Command::new(python);
    // The packaged Python reads nothing from the person's own Python setup.
    if cfg!(windows) {
        c.arg("-I");
    }
    c.arg("-u").arg(script).args(orders.then_some("--orders")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    let mut child = c.spawn().ok()?;
    let stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let (out, waiting, fresh) = (out.clone(), waiting.clone(), fresh.clone());
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            for e in parse(&line) {
                if let Event::Traded(id, ..) = &e {
                    if let Ok(mut w) = waiting.lock() {
                        w.remove(id);
                    }
                    if orders {
                        let _ = fresh.send(());
                    }
                }
                out.send(e);
            }
        }
    });
    Some(Running { child, stdin })
}

/// Fails every request that will never be answered.
fn give_up(out: &Out, waiting: &Waiting, why: &str) {
    let ids: Vec<u64> = waiting.lock().map(|mut w| w.drain().collect()).unwrap_or_default();
    for id in ids {
        out.send(Event::Traded(id, false, why.to_string()));
    }
}

pub(crate) fn run(rx: Receiver<Msg>, out: Out) {
    let waiting: Waiting = Arc::default();
    let (fresh, answered) = std::sync::mpsc::channel();
    let mut running: Option<Running> = None;
    let mut want = Want::default();
    let mut days = 30u32;
    let mut retry_at = Instant::now();
    let mut senders: Vec<Running> = Vec::new();
    let mut turn = 0usize;
    let mut asked: HashMap<u64, Instant> = HashMap::new();
    loop {
        if running.as_mut().is_some_and(|r| !matches!(r.child.try_wait(), Ok(None))) {
            running = None;
            give_up(&out, &waiting, "The MetaTrader link stopped. Check MetaTrader 5 before trying again.");
            out.send(Event::Status(Source::Mt5, false, crate::errors::BRIDGE_OFF.text("the link stopped")));
            retry_at = Instant::now() + Duration::from_secs(5);
        }
        if running.is_none() && Instant::now() >= retry_at {
            running = start(&out, &waiting, false, &fresh);
            match &mut running {
                Some(r) => {
                    r.send(&want_line(&want));
                    r.send(&json!({"cmd": "history", "days": days}));
                    senders = (0..SENDERS).filter_map(|_| start(&out, &waiting, true, &fresh)).collect();
                }
                None => {
                    out.send(Event::Status(Source::Mt5, false, crate::errors::BRIDGE_OFF.text("the MetaTrader files are missing; install OpenView again")));
                    retry_at = Instant::now() + Duration::from_secs(30);
                }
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
        if answered.try_iter().count() > 0 {
            if let Some(r) = &mut running {
                r.send(&json!({"cmd": "refresh"}));
            }
        }
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(Msg::Want(w)) => {
                want = w;
                if let Some(r) = &mut running {
                    r.send(&want_line(&want));
                }
            }
            Ok(Msg::History(d)) => {
                days = d;
                if let Some(r) = &mut running {
                    r.send(&json!({"cmd": "history", "days": days}));
                }
            }
            Ok(Msg::Order(id, o)) => {
                if let Ok(mut w) = waiting.lock() {
                    w.insert(id);
                }
                asked.insert(id, Instant::now());
                // Each sender takes the next order; the reading helper is the fallback.
                senders.retain_mut(|r| matches!(r.child.try_wait(), Ok(None)));
                let line = order_line(id, &o);
                turn = turn.wrapping_add(1);
                let n = senders.len();
                let sent = running.is_some() && (n > 0 && senders[turn % n].send(&line) || running.as_mut().is_some_and(|r| r.send(&line)));
                if !sent {
                    give_up(&out, &waiting, "MetaTrader 5 is not connected.");
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    // Closing stdin ends the helpers.
    for Running { mut child, stdin } in running.into_iter().chain(senders) {
        drop(stdin);
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(matches!(parse(r#"{"ev":"status","up":false,"text":""}"#)[..], [Event::Status(Source::Mt5, false, _)]));
        let q = parse(r#"{"ev":"quote","symbol":"XAUUSD","last":2000.0,"ask":2000.5,"chg":1.0}"#);
        assert!(matches!(q[..], [Event::Quote(..), Event::BidAsk(..)]));
        assert!(matches!(&parse(r#"{"ev":"bars","symbol":"XAUUSD","tf":900,"bars":[[60,1,2,0.5,1.5,3]]}"#)[..], [Event::History((_, 3), b)] if b.len() == 1));
        assert!(matches!(parse(r#"{"ev":"result","id":7,"ok":true,"text":""}"#)[..], [Event::Traded(7, true, _)]));
        assert!(parse("nonsense").is_empty());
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
        let out = Out { tx: etx, wake: Arc::new(|| {}) };
        let thread = std::thread::spawn(move || run(rx, out));
        let gold = Symbol::new(Source::Mt5, "XAUUSD");
        tx.send(Msg::Want(Want { charts: vec![(gold.clone(), 0)], watch: vec![gold] })).unwrap();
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
        tx.send(Msg::Order(1, Order::Market { symbol: "XAUUSD".into(), buy: true, volume: 0.1, sl: 1990.0, tp: 0.0 })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(1, true, _)));
        let (p, _) = account(&|p, _| !p.is_empty());
        assert_eq!((p[0].volume, p[0].sl, p[0].buy), (0.1, 1990.0, true));
        tx.send(Msg::Order(2, Order::Modify { ticket: p[0].ticket, sl: 1995.0, tp: 2010.0 })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(2, true, _)));
        // The same stops again: MetaTrader's 10025 "No changes" is done, not failed.
        tx.send(Msg::Order(21, Order::Modify { ticket: p[0].ticket, sl: 1995.0, tp: 2010.0 })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(21, true, why) if why == UNCHANGED));
        tx.send(Msg::Order(22, Order::Modify { ticket: p[0].ticket, sl: 2100.0, tp: 0.0 })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(22, false, why) if why.starts_with("Stop loss or take profit")));
        tx.send(Msg::Order(3, Order::Close { ticket: p[0].ticket, volume: 0.0 })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(3, true, why) if why.is_empty()));
        account(&|p, _| p.is_empty());
        // Closed meanwhile, by a stop or in the terminal: nothing is left to do.
        for (id, order) in [(23, Order::Close { ticket: p[0].ticket, volume: 0.0 }), (24, Order::Modify { ticket: p[0].ticket, sl: 0.0, tp: 0.0 }), (25, Order::Cancel { ticket: 1 })] {
            tx.send(Msg::Order(id, order)).unwrap();
            assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(got, true, why) if got == id && why == GONE));
        }
        tx.send(Msg::Order(4, Order::Market { symbol: "XAUUSD".into(), buy: false, volume: 99.0, sl: 0.0, tp: 0.0 })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(4, false, _)));
        tx.send(Msg::Order(5, Order::Pending { symbol: "XAUUSD".into(), buy: true, stop: false, volume: 0.1, price: 1900.0, sl: 1890.0, tp: 1950.0 })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(5, true, _)));
        let (_, r) = account(&|_, r| !r.is_empty());
        assert_eq!((r[0].buy, r[0].stop, r[0].price, r[0].sl, r[0].magic), (true, false, 1900.0, 1890.0, MAGIC));
        // Another price keeps the order; across the market it becomes a stop order, never two.
        tx.send(Msg::Order(51, Order::Move { ticket: r[0].ticket, price: 1910.0, stop: false })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(51, true, _)));
        let (_, moved) = account(&|_, r| r.len() == 1 && r[0].price == 1910.0);
        assert_eq!((moved[0].ticket, moved[0].sl, moved[0].tp), (r[0].ticket, 1890.0, 1950.0));
        tx.send(Msg::Order(52, Order::Move { ticket: r[0].ticket, price: 2050.0, stop: true })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(52, true, _)));
        let (_, turned) = account(&|_, r| r.len() == 1 && r[0].price == 2050.0);
        assert_eq!((turned[0].buy, turned[0].stop, turned[0].volume), (true, true, 0.1));
        // A price the broker would refuse leaves the order as it was.
        tx.send(Msg::Order(53, Order::Move { ticket: turned[0].ticket, price: 2060.0, stop: false })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(53, false, _)));
        let (_, r) = account(&|_, r| r.len() == 1 && r[0].price == 2050.0);
        tx.send(Msg::Order(6, Order::Cancel { ticket: r[0].ticket })).unwrap();
        assert!(matches!(wait(&|e| matches!(e, Event::Traded(..))), Event::Traded(6, true, _)));
        account(&|_, r| r.is_empty());
        drop(tx);
        thread.join().unwrap();
    }
}
