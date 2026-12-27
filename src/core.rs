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
    [pick(&["XAUUSD", "GOLD"]), btc, pick(&["USOIL", "XTIUSD", "WTI", "USCRUDE"])].into_iter().flatten().collect()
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

/// Money as it is written here: dots group thousands, a comma marks decimals.
pub fn money(v: f64) -> String {
    let text = format!("{:.2}", v.abs());
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    let sign = if v < 0.0 && text != "0.00" { "-" } else { "" };
    format!("{sign}{out},{cents}")
}

/// A typed amount of money, never negative. None for anything unclear, such as "50.5":
/// a dot only ever separates groups of three digits.
pub fn parse_money(text: &str) -> Option<f64> {
    let t = text.trim();
    let (whole, cents) = t.split_once(',').unwrap_or((t, ""));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut groups = whole.split('.');
    let first = groups.next()?;
    let rest: Vec<&str> = groups.collect();
    let grouped = digits(first) && (rest.is_empty() || (first.len() <= 3 && rest.iter().all(|g| g.len() == 3 && digits(g))));
    if !grouped || (!cents.is_empty() && (!digits(cents) || cents.len() > 2)) {
        return None;
    }
    format!("{}.{cents}", whole.replace('.', "")).parse().ok().filter(|v: &f64| v.is_finite())
}

#[cfg(test)]
mod money_tests {
    use super::*;

    #[test]
    fn money_reads_and_writes_with_dots_and_commas() {
        assert_eq!(money(4_722_900.0), "4.722.900,00");
        assert_eq!(money(-1234.5), "-1.234,50");
        assert_eq!(money(-0.001), "0,00");
        assert_eq!(parse_money("4.722.900,00"), Some(4_722_900.0));
        assert_eq!(parse_money("1.000"), Some(1000.0));
        assert_eq!(parse_money("50,5"), Some(50.5));
        assert_eq!(parse_money("1000"), Some(1000.0));
        for bad in ["50.5", "1.00", "1,000.50", "-5", "abc", "", "1..000"] {
            assert_eq!(parse_money(bad), None, "{bad}");
        }
    }
}
