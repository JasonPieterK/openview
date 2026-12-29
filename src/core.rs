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

/// (label, Binance interval, seconds)
pub const TIMEFRAMES: [(&str, &str, i64); 13] = [
    ("1m", "1m", 60),
    ("3m", "3m", 180),
    ("5m", "5m", 300),
    ("15m", "15m", 900),
    ("30m", "30m", 1800),
    ("1H", "1h", 3600),
    ("2H", "2h", 7200),
    ("4H", "4h", 14400),
    ("6H", "6h", 21600),
    ("12H", "12h", 43200),
    ("1D", "1d", 86400),
    ("1W", "1w", 604800),
    ("1M", "1M", 2592000),
];

/// The three markets that stay on top of the watch list: gold, bitcoin, US oil. Brokers name
/// them differently (XAUUSDm, GOLD, XTIUSD), so they are picked from what is on offer.
pub fn locked(mt5: &[&str], crypto_btc: bool) -> Vec<Symbol> {
    // The first family that is offered, and its plainest name.
    let pick = |families: &[&str]| {
        families.iter().find_map(|f| mt5.iter().filter(|n| n.to_uppercase().starts_with(f)).min_by_key(|n| (n.len(), **n)).map(|n| Symbol::new(Source::Mt5, n)))
    };
    let btc = pick(&["BTCUSD"]).or_else(|| crypto_btc.then(|| Symbol::new(Source::Binance, "BTCUSDT")));
    [pick(&["XAUUSD", "GOLD"]), btc, pick(&["USOIL", "XTIUSD", "WTI", "USCRUDE", "OILCASH"])].into_iter().flatten().collect()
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
mod market_tests {
    use super::*;

    #[test]
    fn gold_bitcoin_and_oil_stay_on_top() {
        let names = |v: &[&str]| locked(v, true).into_iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names(&["EURUSD", "OILCash#", "BTCUSD#", "GOLD.i#", "BRENTCash#"]), ["GOLD.i#", "BTCUSD#", "OILCash#"]);
        assert_eq!(names(&["XAUUSD", "USOIL"]), ["XAUUSD", "BTCUSDT", "USOIL"]);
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
