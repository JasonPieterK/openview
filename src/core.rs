use serde::{Deserialize, Serialize};

/// One candle. `t` is the open time in Unix seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Binance,
    Mt5,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Symbol {
    pub src: Source,
    pub name: String,
}

impl Symbol {
    pub fn new(src: Source, name: &str) -> Self {
        Symbol { src, name: name.to_string() }
    }
}

/// (label, seconds). A chart's timeframe is saved as an index into this list, so new ones only
/// ever go at the end. Ticks have no length and say 0.
pub const TIMEFRAMES: [(&str, i64); 25] = [
    ("1m", 60),
    ("3m", 180),
    ("5m", 300),
    ("15m", 900),
    ("30m", 1800),
    ("1H", 3600),
    ("2H", 7200),
    ("4H", 14400),
    ("6H", 21600),
    ("12H", 43200),
    ("1D", 86400),
    ("1W", 604800),
    ("1M", MONTH),
    ("1T", 0),
    ("10T", 0),
    ("100T", 0),
    ("1000T", 0),
    ("1s", 1),
    ("5s", 5),
    ("10s", 10),
    ("15s", 15),
    ("30s", 30),
    ("3M", 3 * MONTH),
    ("6M", 6 * MONTH),
    ("12M", 12 * MONTH),
];

/// The timeframes the top bar shows side by side; the others are in its menu.
pub const COMMON: usize = 13;

/// Seconds that stand for a month where only a rough length is needed.
pub const MONTH: i64 = 2_592_000;

/// What a timeframe counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    Tick,
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
}

impl Unit {
    pub const ALL: [Unit; 7] = [Unit::Tick, Unit::Second, Unit::Minute, Unit::Hour, Unit::Day, Unit::Week, Unit::Month];
    pub fn name(self) -> &'static str {
        ["Ticks", "Seconds", "Minutes", "Hours", "Days", "Weeks", "Months"][self as usize]
    }
    /// As labels write it.
    fn letter(self) -> &'static str {
        ["T", "s", "m", "H", "D", "W", "M"][self as usize]
    }
    fn secs(self) -> i64 {
        [0, 1, 60, 3600, 86400, 604_800, MONTH][self as usize]
    }
    /// The most of it one candle may hold.
    pub fn most(self) -> i64 {
        [100_000, 86_400, 1440, 720, 365, 104, 120][self as usize]
    }
}

/// Custom timeframes carry their own unit and count, far above any index into `TIMEFRAMES`.
const CUSTOM: usize = 1 << 28;

/// The timeframe of `n` units, such as 7 minutes: the usual one if there is one, else a custom
/// one. 120 minutes is the two hours, 24 hours the day.
pub fn timeframe(unit: Unit, n: i64) -> Option<usize> {
    if n < 1 || n > unit.most() {
        return None;
    }
    let (unit, n) = match unit {
        Unit::Second | Unit::Minute | Unit::Hour => {
            let secs = n * unit.secs();
            let whole = [Unit::Day, Unit::Hour, Unit::Minute, Unit::Second].into_iter().find(|u| secs % u.secs() == 0).unwrap_or(unit);
            (whole, secs / whole.secs())
        }
        other => (other, n),
    };
    let known = (0..TIMEFRAMES.len()).find(|&k| parts(k) == (unit, n));
    Some(known.unwrap_or(CUSTOM | (unit as usize) << 24 | n as usize))
}

/// The unit and count of a timeframe. Anything unknown reads as 15 minutes.
pub fn parts(tf: usize) -> (Unit, i64) {
    if tf >= CUSTOM {
        let unit = Unit::ALL.get((tf - CUSTOM) >> 24).copied().unwrap_or(Unit::Minute);
        return (unit, ((tf & 0xff_ffff) as i64).max(1));
    }
    let (label, _) = TIMEFRAMES.get(tf).copied().unwrap_or(TIMEFRAMES[3]);
    let (n, letter) = label.split_at(label.len() - 1);
    (Unit::ALL.into_iter().find(|u| u.letter() == letter).unwrap_or(Unit::Minute), n.parse().unwrap_or(1))
}

/// Whether a saved or received timeframe means something here.
pub fn known(tf: usize) -> bool {
    tf < TIMEFRAMES.len() || (tf >= CUSTOM && (tf - CUSTOM) >> 24 < Unit::ALL.len() && { let (u, n) = parts(tf); timeframe(u, n) == Some(tf) })
}

/// A timeframe as written on the chart: "15m", "4H", "100T", "7m".
pub fn label(tf: usize) -> String {
    let (unit, n) = parts(tf);
    format!("{n}{}", unit.letter())
}

/// Seconds in one candle; 0 for ticks, about right for months.
pub fn secs(tf: usize) -> i64 {
    let (unit, n) = parts(tf);
    n * unit.secs()
}

pub fn is_ticks(tf: usize) -> bool {
    parts(tf).0 == Unit::Tick
}

/// The timeframe written as `text`: "15m", "1h", "100T", "7D". "1M" is a month and "1m" a minute.
pub fn read_timeframe(text: &str) -> Option<usize> {
    let text = text.trim();
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let n: i64 = text[..digits].parse().ok()?;
    let unit = match text[digits..].trim() {
        "" | "m" => Unit::Minute,
        "t" | "T" => Unit::Tick,
        "s" | "S" => Unit::Second,
        "h" | "H" => Unit::Hour,
        "d" | "D" => Unit::Day,
        "w" | "W" => Unit::Week,
        "M" => Unit::Month,
        _ => return None,
    };
    timeframe(unit, n)
}

const DAY: i64 = 86_400;

/// Days since 1970 of the first day of month `m`, counted from January of the year 0.
fn month_start(m: i64) -> i64 {
    use chrono::Datelike;
    let day = chrono::NaiveDate::from_ymd_opt(m.div_euclid(12) as i32, m.rem_euclid(12) as u32 + 1, 1).unwrap_or_default();
    i64::from(day.num_days_from_ce()) - 719_163
}

/// When the candle that holds time `t` opens. Candles within a day count from its midnight, weeks
/// start on Sunday as MetaTrader's do, and months follow the calendar.
pub fn opens(tf: usize, t: i64) -> i64 {
    use chrono::Datelike;
    let (unit, n) = parts(tf);
    let day = t.div_euclid(DAY);
    match unit {
        Unit::Tick => t,
        Unit::Month => {
            let d = chrono::DateTime::from_timestamp(t, 0).unwrap_or_default();
            let m = i64::from(d.year()) * 12 + i64::from(d.month0());
            month_start(m.div_euclid(n) * n) * DAY
        }
        // 4 January 1970 was a Sunday.
        Unit::Week => ((day - 3).div_euclid(7 * n) * 7 * n + 3) * DAY,
        Unit::Day => day.div_euclid(n) * n * DAY,
        _ => {
            let step = n * unit.secs();
            let from = if step < DAY { day * DAY } else { 0 };
            from + (t - from).div_euclid(step) * step
        }
    }
}

/// When the candle that opened at `t` closes.
pub fn closes(tf: usize, t: i64) -> i64 {
    match parts(tf) {
        (Unit::Month, n) => opens(tf, opens(tf, t) + n * 31 * DAY + DAY),
        (_, n) if secs(tf) < DAY => (t + n * parts(tf).0.secs()).min((t.div_euclid(DAY) + 1) * DAY),
        _ => t + secs(tf),
    }
}

/// The candle length to build `tf` from, out of those a source has: itself, or the longest one
/// that fits whole. None for ticks, and for seconds where the source has none.
pub fn built_from(tf: usize, native: &[i64]) -> Option<i64> {
    let (unit, _) = parts(tf);
    let len = secs(tf);
    match unit {
        Unit::Tick => None,
        Unit::Month => Some(MONTH),
        Unit::Week => Some(604_800),
        _ => native.iter().copied().filter(|b| *b <= DAY && len % b == 0).max(),
    }
}

/// Two candles as one; `b` is the later.
pub fn join(a: Bar, b: Bar) -> Bar {
    Bar { t: a.t, o: a.o, h: a.h.max(b.h), l: a.l.min(b.l), c: b.c, v: a.v + b.v }
}

/// Smaller candles joined into those of `tf`.
pub fn resample(tf: usize, bars: &[Bar]) -> Vec<Bar> {
    let mut out: Vec<Bar> = Vec::new();
    for b in bars {
        let t = opens(tf, b.t);
        match out.last_mut() {
            Some(last) if last.t == t => *last = join(*last, *b),
            _ => out.push(Bar { t, ..*b }),
        }
    }
    out
}

/// What a market is under any broker's name for it: "XAUUSD.sc" and "GOLD.i#" are both XAUUSD,
/// "BTCUSD#" is BTCUSD. None for shares and whatever else has no common name.
pub fn market(name: &str, path: &str) -> Option<String> {
    let path = path.to_lowercase();
    if ["stock", "share", "equit"].iter().any(|w| path.contains(w)) {
        return None;
    }
    let n: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_uppercase();
    let starts = |list: &[&str]| list.iter().any(|w| n.starts_with(w));
    for (id, names) in [
        ("XAUUSD", &["GOLD"][..]),
        ("XAGUSD", &["SILVER"]),
        ("XPTUSD", &["PLATINUM", "PLAT"]),
        ("XPDUSD", &["PALLADIUM", "PALL"]),
        ("XCUUSD", &["COPPER", "XCU"]),
        ("USOIL", &["USOIL", "OILCASH", "XTIUSD", "WTI", "USCRUDE", "CRUDEOIL", "CLOIL", "SPOTCRUDE", "USOUSD"]),
        ("UKOIL", &["UKOIL", "XBRUSD", "BRENT", "UKCRUDE", "SPOTBRENT", "UKOUSD"]),
        ("NGAS", &["XNGUSD", "NGAS", "NATGAS", "NATURALGAS"]),
    ] {
        if starts(names) {
            return Some(id.into());
        }
    }
    if let Some(pair) = n.get(..6).filter(|p| CURRENCIES.contains(&&p[3..]) && (CURRENCIES.contains(&&p[..3]) || ["XAU", "XAG", "XPT", "XPD"].contains(&&p[..3]))) {
        return Some(pair.into());
    }
    for (word, coin) in [("BITCOINCASH", "BCH"), ("BITCOIN", "BTC"), ("ETHEREUM", "ETH"), ("LITECOIN", "LTC"), ("RIPPLE", "XRP"), ("DOGECOIN", "DOGE")] {
        if n.starts_with(word) {
            return Some(format!("{coin}USD"));
        }
    }
    // A coin: whatever stands before the dollar.
    let at = n.find("USD").filter(|at| (2..=5).contains(at))?;
    let coin = &n[..at];
    (path.contains("crypto") || COINS.contains(&coin)).then(|| format!("{coin}USD"))
}

pub const CURRENCIES: [&str; 18] = ["USD", "EUR", "GBP", "JPY", "CHF", "AUD", "NZD", "CAD", "SEK", "NOK", "SGD", "HKD", "CNH", "IDR", "MXN", "ZAR", "TRY", "PLN"];
const COINS: [&str; 16] = ["BTC", "ETH", "SOL", "XRP", "BNB", "LTC", "BCH", "ADA", "DOGE", "DOT", "LINK", "AVAX", "UNI", "TRX", "XLM", "EOS"];

/// A symbol the broker offers, with what helps to choose between its variants.
#[derive(Clone, Copy, Debug, Default)]
pub struct Offer<'a> {
    pub name: &'a str,
    pub path: &'a str,
    /// Whether prices still come in, where that is known.
    pub live: Option<bool>,
    /// Quoted, but the broker takes no orders in it.
    pub quote_only: bool,
    /// In MetaTrader's Market Watch.
    pub watched: bool,
}

/// The variant of a market to use: one with live prices that can be traded, first of all.
pub fn best<'a>(market_id: &str, offers: &[Offer<'a>]) -> Option<&'a str> {
    let dated = |n: &str| market_id != "BTCUSD" && n.bytes().any(|b| b.is_ascii_digit());
    let rank = |o: &Offer| (o.live == Some(false), o.quote_only, dated(o.name), !o.watched, !o.name.to_uppercase().starts_with(market_id), o.name.len());
    offers.iter().filter(|o| market(o.name, o.path).as_deref() == Some(market_id)).min_by(|a, b| rank(a).cmp(&rank(b)).then(a.name.cmp(b.name))).map(|o| o.name)
}

/// The three markets that stay on top of the watch list: gold, bitcoin, US oil. Brokers name
/// them differently (XAUUSDm, GOLD, XTIUSD) and may keep dead variants, so they are picked from
/// what is on offer.
pub fn locked(offers: &[Offer], crypto_btc: bool) -> Vec<Symbol> {
    let pick = |id: &str| best(id, offers).map(|n| Symbol::new(Source::Mt5, n));
    let btc = pick("BTCUSD").or_else(|| crypto_btc.then(|| Symbol::new(Source::Binance, "BTCUSDT")));
    [pick("XAUUSD"), btc, pick("USOIL")].into_iter().flatten().collect()
}

/// Seconds without a new price after which a MetaTrader market counts as closed.
pub const QUIET: u64 = 300;

/// Whether forex, metals and oil are shut for the weekend. Friday 22:00 to Sunday 21:00 UTC is
/// inside the break in summer and in winter.
pub fn weekend(now: i64) -> bool {
    // Hours since Monday 00:00; 1 January 1970 was a Thursday.
    let hour = (now.div_euclid(3600) + 72).rem_euclid(168);
    (4 * 24 + 22..6 * 24 + 21).contains(&hour)
}

/// Whether a MetaTrader market looks closed: the broker sends no opening hours, so this goes by
/// the calendar and by how long the price has stood still. `changed` is the seconds since the
/// last new price, `watched` the seconds since the first one.
pub fn market_closed(weekend: bool, changed: Option<u64>, watched: u64) -> bool {
    match changed {
        Some(ago) if ago < QUIET => false,
        _ => weekend || changed.unwrap_or(watched) >= QUIET,
    }
}

/// Insert or update the newest bar, keeping the series sorted by time.
pub fn merge(bars: &mut Vec<Bar>, b: Bar) {
    match bars.last() {
        Some(last) if b.t == last.t => *bars.last_mut().unwrap() = b,
        Some(last) if b.t < last.t => {
            if let Ok(i) = bars.binary_search_by_key(&b.t, |x| x.t) {
                bars[i] = b;
            }
        }
        _ => bars.push(b),
    }
}

/// Deterministic synthetic bars for tests, screenshots and the offline demo.
pub fn synthetic(n: usize, tf: i64, end: i64, base: f64, seed: u64) -> Vec<Bar> {
    let mut s = seed.wrapping_mul(2654435761) | 1;
    let mut rnd = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s % 1_000_000) as f64 / 1_000_000.0
    };
    let mut c = base;
    let vol = base * 0.0025;
    (0..n)
        .map(|i| {
            let o = c;
            let drift = ((i as f64) / 37.0).sin() * 0.25 + ((i as f64) / 131.0).sin() * 0.15;
            c = (o + vol * (rnd() - 0.5 + drift * 0.3) * 2.0).max(base * 0.2);
            let h = o.max(c) + vol * rnd();
            let l = o.min(c) - vol * rnd();
            let v = 100.0 + 900.0 * rnd() + (c - o).abs() / vol * 400.0;
            Bar { t: end - (n - 1 - i) as i64 * tf, o, h, l, c, v }
        })
        .collect()
}

/// Money as it is written here: commas group thousands, a dot marks decimals.
pub fn money(v: f64) -> String {
    let text = format!("{:.2}", v.abs());
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    let sign = if v < 0.0 && text != "0.00" { "-" } else { "" };
    format!("{sign}{out}.{cents}")
}

/// A typed amount of money, never negative: "10,312.90", "1000", "50.5". None for anything
/// unclear: a comma only ever separates groups of three digits, and a dot takes one or two
/// decimals. So "1.000", the old way to type a thousand, is refused and never read as 1.
pub fn parse_money(text: &str) -> Option<f64> {
    let t = text.trim();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (whole, cents) = match t.split_once('.') {
        Some((w, c)) if c.len() <= 2 && digits(c) => (w, c),
        Some(_) => return None,
        None => (t, ""),
    };
    if !grouped(whole) {
        return None;
    }
    format!("{}.{cents}", whole.replace(',', "")).parse().ok().filter(|v: &f64| v.is_finite())
}

/// Digits, with commas only between groups of three. "0,500" is a decimal comma, not five hundred.
fn grouped(whole: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or("");
    let rest: Vec<&str> = groups.collect();
    digits(first) && (rest.is_empty() || (first.len() <= 3 && !first.starts_with('0') && rest.iter().all(|g| g.len() == 3 && digits(g))))
}

/// A typed price: "1.07", "65,467.29". None for a decimal comma, so "1,07" is never read as 107.
pub fn parse_price(text: &str) -> Option<f64> {
    let t = text.trim();
    let (whole, part) = t.split_once('.').unwrap_or((t, ""));
    let whole_ok = grouped(whole) || (whole.is_empty() && !part.is_empty());
    if !whole_ok || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.replace(',', "").parse().ok().filter(|v: &f64| v.is_finite())
}

/// What to say when `parse_price` refuses.
pub const PRICE_HELP: &str = "Not a usable price. Use a dot for decimals, like 1.07 or 65,467.29.";

#[cfg(test)]
mod timeframe_tests {
    use super::*;

    #[test]
    fn saved_timeframes_keep_their_place() {
        let old = ["1m", "3m", "5m", "15m", "30m", "1H", "2H", "4H", "6H", "12H", "1D", "1W", "1M"];
        assert_eq!(TIMEFRAMES[..COMMON].iter().map(|t| t.0).collect::<Vec<_>>(), old);
        for (k, t) in TIMEFRAMES.iter().enumerate() {
            assert_eq!((label(k).as_str(), secs(k)), *t);
            assert!(known(k));
            assert_eq!(read_timeframe(t.0), Some(k));
        }
        assert!(!known(TIMEFRAMES.len()) && !known(CUSTOM) && !known(usize::MAX));
        assert_eq!(label(9_999), "15m", "an unknown one never breaks the app");
    }

    #[test]
    fn custom_ones_describe_themselves() {
        let seven = read_timeframe("7").unwrap();
        assert_eq!((label(seven).as_str(), secs(seven), known(seven)), ("7m", 420, true));
        // The same length is the same timeframe.
        assert_eq!(read_timeframe("120"), Some(6));
        assert_eq!(read_timeframe("60s"), Some(0));
        assert_eq!(read_timeframe("24h"), Some(10));
        assert_eq!(read_timeframe("12M"), Some(24));
        for (text, back) in [("90s", "90s"), ("250t", "250T"), ("3h", "3H"), ("2d", "2D"), ("2w", "2W"), ("5M", "5M")] {
            let k = read_timeframe(text).unwrap();
            assert!(known(k) && k < 1 << 31);
            assert_eq!(label(k), back);
        }
        for bad in ["0", "", "x", "5y", "-3", "9999999T"] {
            assert_eq!(read_timeframe(bad), None, "{bad}");
        }
    }

    #[test]
    fn candles_open_where_they_should() {
        let at = |s: &str| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap().and_utc().timestamp();
        for (tf, t, open, close) in [
            ("7m", "2026-05-13 00:15:10", "2026-05-13 00:14:00", "2026-05-13 00:21:00"),
            // The day ends before the last seven minutes do.
            ("7m", "2026-05-13 23:59:30", "2026-05-13 23:55:00", "2026-05-14 00:00:00"),
            ("15s", "2026-05-13 10:00:44", "2026-05-13 10:00:30", "2026-05-13 10:00:45"),
            ("1W", "2026-05-13 10:00:00", "2026-05-10 00:00:00", "2026-05-17 00:00:00"),
            ("3M", "2026-05-13 10:00:00", "2026-04-01 00:00:00", "2026-07-01 00:00:00"),
            ("6M", "2026-12-31 23:59:59", "2026-07-01 00:00:00", "2027-01-01 00:00:00"),
            ("12M", "2024-02-29 01:00:00", "2024-01-01 00:00:00", "2025-01-01 00:00:00"),
        ] {
            let k = read_timeframe(tf).unwrap();
            assert_eq!(opens(k, at(t)), at(open), "{tf} at {t}");
            assert_eq!(closes(k, at(open)), at(close), "{tf} from {open}");
        }
    }

    #[test]
    fn builds_from_the_closest_smaller_candles() {
        let native = [60, 180, 300, 900, 1800, 3600, 86400];
        let from = |t: &str| built_from(read_timeframe(t).unwrap(), &native);
        assert_eq!([from("7m"), from("45m"), from("3H"), from("2D"), from("12M"), from("2W")], [Some(60), Some(900), Some(3600), Some(86400), Some(MONTH), Some(604_800)]);
        assert_eq!([from("10T"), from("30s"), from("90s")], [None; 3]);
        let b = |t: i64, o: f64, h: f64, l: f64, c: f64| Bar { t, o, h, l, c, v: 1.0 };
        let got = resample(read_timeframe("2m").unwrap(), &[b(60, 1.0, 2.0, 0.5, 1.5), b(120, 2.0, 5.0, 2.0, 4.0), b(180, 4.0, 4.5, 1.0, 3.0)]);
        assert_eq!(got, [b(0, 1.0, 2.0, 0.5, 1.5), Bar { v: 2.0, ..b(120, 2.0, 5.0, 1.0, 3.0) }]);
    }
}

#[cfg(test)]
mod market_tests {
    use super::*;

    #[test]
    fn gold_bitcoin_and_oil_stay_on_top() {
        let names = |v: &[&str]| locked(&v.iter().map(|n| Offer { name: n, ..Offer::default() }).collect::<Vec<_>>(), true).into_iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names(&["EURUSD", "OILCash#", "BTCUSD#", "GOLD.i#", "BRENTCash#"]), ["GOLD.i#", "BTCUSD#", "OILCash#"]);
        assert_eq!(names(&["XAUUSD", "USOIL"]), ["XAUUSD", "BTCUSDT", "USOIL"]);
    }

    #[test]
    fn a_dead_variant_is_never_picked_over_a_live_one() {
        let o = |name, live| Offer { name, live, ..Offer::default() };
        let gold = |list: &[Offer]| locked(list, false)[0].name.clone();
        assert_eq!(gold(&[o("XAUUSD.sc", Some(false)), o("GOLD.i#", Some(true))]), "GOLD.i#");
        assert_eq!(gold(&[o("XAUUSD.sc", Some(false))]), "XAUUSD.sc", "the only one there is");
        assert_eq!(gold(&[Offer { quote_only: true, ..o("XAUUSD", Some(true)) }, o("GOLDm", Some(true))]), "GOLDm", "one that can be traded");
        assert_eq!(gold(&[o("XAUUSDm", Some(true)), Offer { watched: true, ..o("XAUUSD.raw", Some(true)) }]), "XAUUSD.raw", "the one in Market Watch");
        assert_eq!(gold(&[Offer { path: "Stocks\\US", ..o("GOLD", Some(true)) }, o("GOLDspot", Some(true))]), "GOLDspot", "not the mining share");
    }

    #[test]
    fn one_market_under_any_name() {
        for (id, names) in [("XAUUSD", &["XAUUSD", "XAUUSD.sc", "GOLD.i#", "GOLDm", "#Gold"][..]), ("XAGUSD", &["SILVER", "XAGUSDm"]), ("USOIL", &["USOIL", "XTIUSD.r", "OILCash#", "WTI"]), ("BTCUSD", &["BTCUSD#", "BTCUSDT", "Bitcoin"]), ("EURUSD", &["EURUSD", "EURUSDm", "EURUSD.i#"]), ("ETHUSD", &["ETHUSD.x"])] {
            for n in names {
                assert_eq!(market(n, "").as_deref(), Some(id), "{n}");
            }
        }
        assert_eq!(market("AAPL", ""), None);
        assert_eq!(market("GOLD", r"Stocks\US\GOLD"), None);
        assert_eq!(market("PEPEUSD", r"Crypto\PEPEUSD").as_deref(), Some("PEPEUSD"));
    }

    #[test]
    fn knows_when_a_market_stands_still() {
        // Friday 2 January 1970, 22:00 UTC, and Sunday 4 January 21:00.
        let (shut, open) = (86_400 + 22 * 3600, 3 * 86_400 + 21 * 3600);
        assert!(!weekend(shut - 1));
        assert!(weekend(shut) && weekend(open - 1));
        assert!(!weekend(open));
        assert!(market_closed(true, None, 1));
        assert!(!market_closed(true, Some(2), 900), "a price that moves is open");
        assert!(!market_closed(false, None, QUIET - 1));
        assert!(market_closed(false, None, QUIET));
        assert!(market_closed(false, Some(QUIET), 9_000));
    }
}

#[cfg(test)]
mod money_tests {
    use super::*;

    #[test]
    fn a_price_never_takes_a_decimal_comma() {
        for (text, v) in [("1.07", 1.07), ("65,467.29", 65_467.29), ("65467.29", 65_467.29), (" 1.08345 ", 1.08345), (".5", 0.5), ("1,234,567", 1_234_567.0), ("0", 0.0)] {
            assert_eq!(parse_price(text), Some(v), "{text}");
        }
        for bad in ["1,07", "1,08345", "0,500", "152,72", "65.467,29", "65,46.7", "1.07,5", "", ".", ",", "-5", "1e5", "abc", "inf", "NaN"] {
            assert_eq!(parse_price(bad), None, "{bad}");
        }
    }

    #[test]
    fn money_reads_and_writes_with_commas_and_dots() {
        assert_eq!(money(4_722_900.0), "4,722,900.00");
        assert_eq!(money(-1234.5), "-1,234.50");
        assert_eq!(money(-0.001), "0.00");
        for (text, v) in [("4,722,900.00", 4_722_900.0), ("10,312.90", 10_312.9), ("1000", 1000.0), ("50.5", 50.5), ("50.50", 50.5), ("1,000", 1000.0)] {
            assert_eq!(parse_money(text), Some(v), "{text}");
        }
        for bad in ["1.000", "0.125", "50,5", "1.000,50", "1,00", "0,500", "1.000.000", "1..5", "50.", ".5", "-5", "abc", ""] {
            assert_eq!(parse_money(bad), None, "{bad}");
        }
    }
}
