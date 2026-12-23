//! Gold and forex for the phone: the PC with MetaTrader passes its prices over the
//! home network. A phone must present the pairing token from the QR code.

use crate::core::{Bar, Source, Symbol};
use crate::feed::{Event, Key, Want};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::time::{Duration, Instant};

const PORT: u16 = 47800;

/// Where the PC is, as carried by the QR code.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub host: String,
    pub port: u16,
    pub token: String,
}

impl Link {
    pub fn url(&self) -> String {
        format!("openview://pair?h={}&p={}&t={}", self.host, self.port, self.token)
    }
    pub fn parse(url: &str) -> Option<Link> {
        let q = url.trim().strip_prefix("openview://pair?")?;
        let get = |k: &str| q.split('&').find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
        let host = get("h")?;
        // Only a plain address on a private network.
        let ip: IpAddr = host.parse().ok()?;
        let private = match ip {
            IpAddr::V4(a) => a.is_private() || a.is_link_local(),
            IpAddr::V6(_) => false,
        };
        let token = get("t")?;
        (private && token.len() >= 10 && token.bytes().all(|b| b.is_ascii_digit()))
            .then(|| Link { host: host.to_string(), port: get("p").and_then(|p| p.parse().ok()).unwrap_or(PORT), token: token.to_string() })
    }
}

/// Where the phone keeps its pairing.
pub fn link_path() -> PathBuf {
    std::env::var_os("OPENVIEW_STATE").map(PathBuf::from).unwrap_or_else(crate::state::State::path).with_file_name("link.json")
}

pub fn load_link(path: &Path) -> Option<Link> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

pub fn save_link(path: &Path, link: Option<&Link>) {
    match link {
        Some(l) => {
            if let Some(d) = path.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(path, serde_json::to_string(l).unwrap_or_default());
        }
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Sixteen random digits: short enough to type, far too long to guess.
pub fn new_token() -> Option<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).ok()?;
    Some(b.iter().map(|x| char::from(b'0' + x % 10)).collect())
}

/// This computer's address on the home network. No packet is sent.
pub fn local_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("10.255.255.255:9").ok()?;
    Some(s.local_addr().ok()?.ip())
}

struct Phone {
    wants: Receiver<Want>,
    out: SyncSender<String>,
    want: Want,
    /// Newest bar sent per chart.
    sent: HashMap<Key, Bar>,
    quoted: HashMap<Symbol, (f64, f64)>,
    listed: bool,
    told: Option<Instant>,
    gone: bool,
}

impl Phone {
    fn send(&mut self, e: Event) {
        let line = serde_json::to_string(&e).unwrap_or_default();
        // A phone that stops reading is dropped, never waited for.
        if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) = self.out.try_send(line) {
            self.gone = true;
        }
    }
}

/// What the PC knows about its MetaTrader data.
pub struct Source5<'a> {
    pub bars: &'a HashMap<Key, Vec<Bar>>,
    pub quotes: &'a HashMap<Symbol, (f64, f64)>,
    pub books: &'a HashMap<Symbol, (f64, f64)>,
    pub symbols: &'a [String],
    pub status: Option<(bool, &'a str)>,
}

/// The PC side. Dropping it stops listening.
pub struct Hub {
    pub port: u16,
    joined: Receiver<(Receiver<Want>, SyncSender<String>)>,
    phones: Vec<Phone>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for Hub {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        // Wake the accept loop so it can end.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

impl Hub {
    pub fn start(address: &str, token: String, wake: impl Fn() + Send + Clone + 'static) -> std::io::Result<Hub> {
        let listener = TcpListener::bind((address, PORT)).or_else(|_| TcpListener::bind((address, 0)))?;
        let port = listener.local_addr()?.port();
        let (tx, joined) = mpsc::channel();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if stopped.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let (tx, token, wake) = (tx.clone(), token.clone(), wake.clone());
                std::thread::spawn(move || {
                    let _ = serve_phone(stream, &token, tx, wake);
                });
            }
        });
        Ok(Hub { port, joined, phones: Vec::new(), stop })
    }

    pub fn phones(&self) -> usize {
        self.phones.len()
    }

    /// MetaTrader charts and symbols the phones are looking at.
    pub fn wishes(&mut self) -> Want {
        for (wants, out) in self.joined.try_iter() {
            self.phones.push(Phone { wants, out, want: Want::default(), sent: HashMap::new(), quoted: HashMap::new(), listed: false, told: None, gone: false });
        }
        let mut all = Want::default();
        for p in &mut self.phones {
            loop {
                match p.wants.try_recv() {
                    Ok(w) => {
                        // A chart asked for again is sent again from the start.
                        p.sent.retain(|k, _| w.charts.contains(k));
                        p.want = w;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        p.gone = true;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
            all.charts.extend(p.want.charts.iter().filter(|k| k.0.src == Source::Mt5).cloned());
            all.watch.extend(p.want.watch.iter().filter(|s| s.src == Source::Mt5).cloned());
        }
        self.phones.retain(|p| !p.gone);
        all
    }

    /// Send each phone what changed.
    pub fn push(&mut self, pc: Source5) {
        for p in &mut self.phones {
            if p.told.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                if let Some((ok, text)) = pc.status {
                    p.send(Event::Status(Source::Mt5, ok, format!("{text} (from PC)")));
                    p.told = Some(Instant::now());
                }
            }
            if !p.listed && !pc.symbols.is_empty() {
                p.send(Event::Symbols(Source::Mt5, pc.symbols.to_vec()));
                p.listed = true;
            }
            for key in p.want.charts.clone() {
                let Some(bars) = pc.bars.get(&key).filter(|_| key.0.src == Source::Mt5) else { continue };
                let Some(&last) = bars.last() else { continue };
                match p.sent.get(&key).copied() {
                    None => p.send(Event::History(key.clone(), bars[bars.len().saturating_sub(1000)..].to_vec())),
                    Some(old) if old != last => {
                        for b in &bars[bars.iter().rposition(|b| b.t < old.t).map_or(0, |i| i + 1)..] {
                            p.send(Event::Bar(key.clone(), *b));
                        }
                    }
                    Some(_) => continue,
                }
                p.sent.insert(key, last);
            }
            for s in p.want.watch.clone() {
                let Some(&q) = pc.quotes.get(&s).filter(|_| s.src == Source::Mt5) else { continue };
                if p.quoted.insert(s.clone(), q) != Some(q) {
                    p.send(Event::Quote(s.clone(), q.0, q.1));
                    if let Some(&(bid, ask)) = pc.books.get(&s) {
                        p.send(Event::BidAsk(s, bid, ask));
                    }
                }
            }
        }
    }
}

fn line(reader: &mut BufReader<TcpStream>, limit: u64) -> Option<String> {
    let mut s = String::new();
    let n = reader.by_ref().take(limit).read_line(&mut s).ok()?;
    (n > 0 && s.ends_with('\n')).then_some(s)
}

fn serve_phone(stream: TcpStream, token: &str, joined: mpsc::Sender<(Receiver<Want>, SyncSender<String>)>, wake: impl Fn()) -> Option<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    if line(&mut reader, 200)?.trim() != token {
        // Slow down guessing.
        std::thread::sleep(Duration::from_secs(2));
        return None;
    }
    let (want_tx, want_rx) = mpsc::channel();
    let (out_tx, out_rx) = mpsc::sync_channel::<String>(5000);
    joined.send((want_rx, out_tx)).ok()?;
    let mut writer = stream.try_clone().ok()?;
    writeln!(writer, "ok").ok()?;
    std::thread::spawn(move || {
        for msg in out_rx {
            if writeln!(writer, "{msg}").is_err() {
                break;
            }
        }
        let _ = writer.shutdown(std::net::Shutdown::Both);
    });
    // The phone repeats its wish every few seconds, so silence means it left.
    stream.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
    while let Some(text) = line(&mut reader, 1 << 16) {
        let mut want: Want = serde_json::from_str(&text).ok()?;
        want.charts.truncate(8);
        want.watch.truncate(100);
        if want_tx.send(want).is_err() {
            break;
        }
        wake();
    }
    Some(())
}

/// The phone side: runs until the app drops its sender.
pub fn client(path: PathBuf, rx: Receiver<Want>, emit: impl Fn(Event) -> bool) {
    let mut want = Want::default();
    let status = |ok: bool, text: &str| Event::Status(Source::Mt5, ok, text.to_string());
    loop {
        let link = load_link(&path);
        let conn = link.as_ref().and_then(|l| {
            let addr = (l.host.as_str(), l.port).to_socket_addrs().ok()?.next()?;
            let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(4)).ok()?;
            s.set_read_timeout(Some(Duration::from_secs(4))).ok()?;
            writeln!(s, "{}", l.token).ok()?;
            let mut r = BufReader::new(s.try_clone().ok()?);
            (line(&mut r, 10)?.trim() == "ok").then_some((s, r))
        });
        let Some((mut stream, mut reader)) = conn else {
            if !emit(status(false, if link.is_some() { "PC not reached" } else { "Pair with your PC for gold and forex" })) {
                return;
            }
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(w) => want = w,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            continue;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let mut told: Option<Instant> = None;
        let mut heard = Instant::now();
        let mut buf = String::new();
        loop {
            let mut changed = false;
            loop {
                match rx.try_recv() {
                    Ok(w) => {
                        want = w;
                        changed = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return,
                }
            }
            if changed || told.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                if writeln!(stream, "{}", serde_json::to_string(&want).unwrap_or_default()).is_err() {
                    break;
                }
                told = Some(Instant::now());
                // Unpaired or paired anew while connected.
                if load_link(&path) != link {
                    break;
                }
            }
            match reader.by_ref().take(1 << 22).read_line(&mut buf) {
                Ok(0) => break,
                Ok(_) if buf.ends_with('\n') => {
                    heard = Instant::now();
                    if let Ok(e) = serde_json::from_str::<Event>(&buf) {
                        if !emit(e) {
                            return;
                        }
                    }
                    buf.clear();
                }
                Ok(_) => {}
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => break,
            }
            if heard.elapsed() > Duration::from_secs(20) {
                break;
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_only_point_at_the_home_network() {
        let l = Link { host: "192.168.1.5".into(), port: 47800, token: "0123456789012345".into() };
        assert_eq!(Link::parse(&l.url()), Some(l));
        assert!(Link::parse("openview://pair?h=8.8.8.8&p=1&t=0123456789012345").is_none());
        assert!(Link::parse("openview://pair?h=192.168.1.5&t=abc").is_none());
    }

    #[test]
    fn a_paired_phone_receives_prices() {
        let mut hub = Hub::start("127.0.0.1", "1234567890".into(), || {}).unwrap();
        let path = std::env::temp_dir().join(format!("openview-link-{}.json", std::process::id()));
        save_link(&path, Some(&Link { host: "127.0.0.1".into(), port: hub.port, token: "1234567890".into() }));
        let (want_tx, want_rx) = mpsc::channel();
        let (tx, got) = mpsc::channel();
        let p = path.clone();
        std::thread::spawn(move || client(p, want_rx, move |e| tx.send(e).is_ok()));
        let gold = Symbol::new(Source::Mt5, "XAUUSD");
        let key: Key = (gold.clone(), 5);
        want_tx.send(Want { charts: vec![key.clone()], watch: vec![gold.clone()] }).unwrap();
        let bar = Bar { t: 3600, o: 1.0, h: 2.0, l: 0.5, c: 1.5, v: 1.0 };
        let bars = HashMap::from([(key.clone(), vec![bar])]);
        let quotes = HashMap::from([(gold.clone(), (1.5, 0.1))]);
        let (mut history, mut quote) = (false, false);
        let until = Instant::now() + Duration::from_secs(10);
        while !(history && quote) && Instant::now() < until {
            hub.wishes();
            hub.push(Source5 { bars: &bars, quotes: &quotes, books: &HashMap::new(), symbols: &[], status: None });
            while let Ok(e) = got.recv_timeout(Duration::from_millis(100)) {
                history |= matches!(&e, Event::History(k, b) if *k == key && b == &vec![bar]);
                quote |= matches!(e, Event::Quote(_, last, _) if last == 1.5);
            }
        }
        let _ = std::fs::remove_file(path);
        assert!(history && quote);
    }
}
