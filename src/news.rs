//! The economic calendar: what is coming, what came out, and how such a number is usually read.
//! The data is biquote.io's free calendar, fetched only while the news is on screen.

use serde::Deserialize;

const FROM: &str = "https://biquote.io/api/calendar";
/// The countries whose releases move the markets this app shows.
pub const MAJOR: &str = "US,EU,GB,JP,CN";
/// The other big currencies' countries, for a symbol such as AUDUSD.
const MORE: &str = "AU,NZ,CA,CH";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Event {
    /// RFC 3339.
    pub time: String,
    pub country_code: String,
    pub currency: String,
    pub name: String,
    pub importance: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub unit: Option<String>,
    pub multiplier: Option<String>,
    pub actual: Option<f64>,
    pub forecast: Option<f64>,
    pub previous: Option<f64>,
    pub time_mode: Option<String>,
}

impl Event {
    pub fn at(&self) -> i64 {
        chrono::DateTime::parse_from_rfc3339(&self.time).map(|t| t.timestamp()).unwrap_or(0)
    }

    /// Whether only the day is known.
    pub fn all_day(&self) -> bool {
        self.time_mode.as_deref().is_some_and(|m| m != "exact")
    }

    /// 1 to 3.
    pub fn weight(&self) -> u8 {
        match self.importance.as_str() {
            "high" => 3,
            "medium" => 2,
            _ => 1,
        }
    }

    /// A figure the way the source means it: 2.8%, 221K, -3.1M.
    pub fn figure(&self, v: Option<f64>) -> String {
        let Some(v) = v else { return "-".into() };
        let n = format!("{v:.3}");
        let n = n.trim_end_matches('0').trim_end_matches('.');
        let size = match self.multiplier.as_deref() {
            Some("thousands") => "K",
            Some("millions") => "M",
            Some("billions") => "B",
            Some("trillions") => "T",
            _ => "",
        };
        let percent = if self.unit.as_deref() == Some("percent") { "%" } else { "" };
        format!("{n}{size}{percent}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Inflation,
    Jobs,
    /// Unemployment and jobless claims: higher is worse.
    Jobless,
    Rate,
    Growth,
    OilStocks,
}

impl Kind {
    pub fn of(name: &str) -> Option<Kind> {
        let n = name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
        Some(if n.contains("crude") && has(&["inventor", "stock"]) {
            Kind::OilStocks
        } else if has(&["unemployment", "jobless", "claimant"]) {
            Kind::Jobless
        } else if has(&["interest rate decision", "rate decision", "fed funds"]) {
            Kind::Rate
        } else if has(&["cpi", "ppi", "pce price", "inflation", "consumer price", "producer price"]) {
            Kind::Inflation
        } else if has(&["non farm", "nonfarm", "non-farm", "payroll", "employment change"]) {
            Kind::Jobs
        } else if has(&["gdp", "retail sales", "pmi", "ism ", "industrial production", "durable goods"]) {
            Kind::Growth
        } else {
            return None;
        })
    }

    /// What a result above forecast has usually done to USD, gold, oil and BTC:
    /// 1 up, -1 down, 0 no clear pattern.
    pub fn above(self) -> [i8; 4] {
        match self {
            Kind::Inflation => [1, -1, 0, -1],
            Kind::Jobs => [1, -1, 1, -1],
            Kind::Jobless => [-1, 1, -1, 1],
            Kind::Rate => [1, -1, -1, -1],
            Kind::Growth => [1, -1, 1, 0],
            Kind::OilStocks => [0, 0, -1, 0],
        }
    }
}

pub const MARKETS: [&str; 4] = ["USD", "Gold", "Oil", "BTC"];

/// What this event usually means: the words above the arrows, and each market's direction.
/// Before the figure is out it says what a higher one would mean.
pub fn reading(e: &Event) -> Option<(&'static str, Vec<(&str, i8)>)> {
    let kind = Kind::of(&e.name)?;
    let (words, sign) = match (e.actual, e.forecast) {
        (Some(a), Some(f)) if a > f => ("Above forecast. Usually:", 1),
        (Some(a), Some(f)) if a < f => ("Below forecast. Usually:", -1),
        (Some(_), Some(_)) => return Some(("As forecast. Usually little reaction.", Vec::new())),
        (None, _) => ("If it comes above forecast, usually:", 1),
        (Some(_), None) => return None,
    };
    // Only US releases move gold, oil and BTC in a way worth naming.
    let moves: Vec<(&str, i8)> = if e.country_code == "US" {
        MARKETS.iter().copied().zip(kind.above()).filter(|m| m.1 != 0).map(|(m, d)| (m, d * sign)).collect()
    } else {
        let own = kind.above()[0];
        if own == 0 {
            return None;
        }
        vec![(e.currency.as_str(), own * sign)]
    };
    Some((words, moves))
}

/// A market the news list is narrowed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Market {
    Gold,
    Btc,
    Oil,
    /// A currency on its own.
    Money(String),
    /// Two currencies, the first priced in the second.
    Pair(String, String),
    /// A share, an index or anything else priced in this currency.
    Shares(String),
}

/// The quick picks above the list.
pub fn quick() -> [(Market, &'static str); 7] {
    let money = |c: &str| Market::Money(c.into());
    [(Market::Gold, "Gold"), (Market::Btc, "BTC"), (Market::Oil, "US Oil"), (money("EUR"), "EUR"), (money("GBP"), "GBP"), (money("JPY"), "JPY"), (money("CNY"), "CNY")]
}

/// Currencies a pair may be made of. The feed lists those of `MAJOR` and `MORE`.
const CURRENCIES: [&str; 20] = ["USD", "EUR", "GBP", "JPY", "CNY", "CNH", "AUD", "NZD", "CAD", "CHF", "SEK", "NOK", "DKK", "SGD", "HKD", "IDR", "MXN", "ZAR", "TRY", "PLN"];

fn currency(text: &str) -> Option<String> {
    let c = CURRENCIES.iter().find(|c| text.eq_ignore_ascii_case(c))?;
    // The yuan traded abroad moves on the same releases.
    Some(if *c == "CNH" { "CNY" } else { c }.into())
}

/// An index by the name brokers give it, and the currency it is priced in.
const INDICES: [(&str, &str); 17] = [
    ("GER", "EUR"), ("DE30", "EUR"), ("DE40", "EUR"), ("DAX", "EUR"), ("FRA", "EUR"), ("CAC", "EUR"), ("EU50", "EUR"), ("EUSTX", "EUR"), ("STOXX", "EUR"), ("ESP35", "EUR"),
    ("UK100", "GBP"), ("FTSE", "GBP"), ("JP225", "JPY"), ("JPN", "JPY"), ("NIKKEI", "JPY"), ("CHINA", "CNY"), ("CN50", "CNY"),
];

/// What a symbol's news is, from its name. Brokers add their own suffixes.
pub fn market_of(name: &str, crypto: bool) -> Market {
    let n: String = name.to_uppercase().trim_start_matches(['#', '.']).into();
    let starts = |words: &[&str]| words.iter().any(|w| n.starts_with(w));
    // Silver, platinum and tokens of gold follow the same releases as gold.
    if starts(&["XAU", "GOLD", "XAG", "SILVER", "XPT", "XPD", "PAXG", "XAUT"]) {
        return Market::Gold;
    }
    if starts(&["USOIL", "UKOIL", "XTI", "XBR", "WTI", "BRENT", "OILCASH", "USCRUDE", "UKCRUDE", "CRUDE"]) {
        return Market::Oil;
    }
    if crypto || starts(&["BTC", "XBT", "ETH", "SOL", "XRP", "LTC", "BNB", "DOGE", "ADA"]) {
        return Market::Btc;
    }
    if let Some((base, quote)) = n.get(..3).and_then(currency).zip(n.get(3..6).and_then(currency)) {
        return Market::Pair(base, quote);
    }
    if let Some(c) = currency(&n) {
        return Market::Money(c);
    }
    Market::Shares(INDICES.iter().find(|i| n.starts_with(i.0)).map_or("USD", |i| i.1).into())
}

impl Market {
    /// Its column in `MARKETS`.
    fn column(&self) -> Option<usize> {
        match self {
            Market::Gold => Some(1),
            Market::Oil => Some(2),
            Market::Btc => Some(3),
            _ => None,
        }
    }

    /// Whether this release is news for the market.
    pub fn lists(&self, e: &Event) -> bool {
        let us = e.country_code == "US";
        // Everything else is priced against the dollar, so the big US releases move it too.
        let big = us && e.weight() == 3;
        let column = match self {
            Market::Money(c) | Market::Shares(c) => return e.currency == *c || big,
            Market::Pair(a, b) => return e.currency == *a || e.currency == *b || big,
            Market::Gold => 1,
            Market::Oil => 2,
            Market::Btc => 3,
        };
        let name = e.name.to_lowercase();
        if *self == Market::Oil && (name.contains("opec") || name.contains("crude")) {
            return true;
        }
        match Kind::of(&e.name) {
            Some(kind) => us && kind.above()[column] != 0,
            // A big release or speech of no known kind still shakes gold and bitcoin.
            None => big && *self != Market::Oil,
        }
    }
}

/// `reading`, with only the arrows that concern this market. A pair gets an arrow of its
/// own: up with its first currency, down with its second.
pub fn reading_for(e: &Event, market: &Market) -> Option<(&'static str, Vec<(String, i8)>)> {
    let (words, moves) = reading(e)?;
    if moves.is_empty() {
        return Some((words, Vec::new()));
    }
    let of = |name: &str| moves.iter().find(|m| m.0 == name).map(|m| m.1);
    let own = match market {
        Market::Money(c) => of(c).map(|way| (c.clone(), way)).or_else(|| of("USD").map(|way| ("USD".into(), way))),
        Market::Pair(a, b) => of(a).or_else(|| of(b).map(|way| -way)).map(|way| (format!("{a}{b}"), way)),
        // What a release does to one share or index has no clear pattern: only its currency.
        Market::Shares(c) => of(c).map(|way| (c.clone(), way)),
        _ => market.column().and_then(|k| of(MARKETS[k]).map(|way| (MARKETS[k].to_string(), way))),
    };
    own.map(|m| (words, vec![m]))
}

/// Symbols whose name fits what was typed: the ones that start with it first.
pub fn search<'a>(names: impl Iterator<Item = &'a String>, typed: &str, most: usize) -> Vec<&'a String> {
    let q = typed.trim().to_uppercase();
    let mut found: Vec<&String> = names.filter(|n| n.to_uppercase().contains(&q)).collect();
    found.sort_by_key(|n| (!n.to_uppercase().starts_with(&q), n.len()));
    found.truncate(most);
    found
}

pub fn parse(json: &[u8]) -> Result<Vec<Event>, String> {
    let mut v: Vec<Event> = serde_json::from_slice(json).map_err(|_| "The news feed sent something this app cannot read.".to_string())?;
    v.retain(|e| e.at() > 0 && !e.name.is_empty());
    v.sort_by_key(Event::at);
    Ok(v)
}

/// A week back and a week ahead.
pub fn fetch() -> Result<Vec<Event>, String> {
    if std::env::var_os("OPENVIEW_DEMO").is_some() {
        return Ok(sample(chrono::Utc::now()));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(15))).tls_config(crate::feed::tls()).build().into();
    let day = |d: i64| (chrono::Utc::now() + chrono::Duration::days(d)).format("%Y-%m-%d").to_string();
    let get = |url: String| {
        let mut r = agent.get(&url).call().map_err(|e| e.to_string())?;
        r.body_mut().with_config().limit(8 << 20).read_to_vec().map_err(|e| e.to_string())
    };
    let (from, to) = (day(-7), day(8));
    // Should the feed refuse the smaller countries or the dates, ask for less. One that
    // does not answer at all is not asked three times: the whole wait stays under half a minute.
    let since = std::time::Instant::now();
    let again = |e: String, url: String| if since.elapsed().as_secs() < 8 { get(url) } else { Err(e) };
    let body = get(format!("{FROM}?from={from}&to={to}&countries={MAJOR},{MORE}"))
        .or_else(|e| again(e, format!("{FROM}?from={from}&to={to}&countries={MAJOR}")))
        .or_else(|e| again(e, FROM.into()))
        .map_err(|e| format!("The news could not be loaded. {e}"))?;
    parse(&body)
}

/// Made-up releases around `now`, for demo mode.
fn sample(now: chrono::DateTime<chrono::Utc>) -> Vec<Event> {
    let e = |hours: i64, country: &str, name: &str, importance: &str, unit: &str, multiplier: &str, [actual, forecast, previous]: [Option<f64>; 3]| Event {
        time: (now + chrono::Duration::hours(hours)).to_rfc3339(),
        country_code: country.into(),
        currency: match country {
            "US" => "USD",
            "EU" => "EUR",
            "GB" => "GBP",
            "JP" => "JPY",
            _ => "CNY",
        }
        .into(),
        name: name.into(),
        importance: importance.into(),
        unit: Some(unit.into()),
        multiplier: (!multiplier.is_empty()).then(|| multiplier.into()),
        actual,
        forecast,
        previous,
        ..Event::default()
    };
    vec![
        e(-50, "US", "EIA Crude Oil Inventories", "medium", "", "millions", [Some(-3.1), Some(-0.8), Some(1.2)]),
        e(-26, "US", "Initial Jobless Claims", "medium", "", "thousands", [Some(240.0), Some(225.0), Some(221.0)]),
        e(-20, "EU", "CPI y/y", "high", "percent", "", [Some(2.1), Some(2.1), Some(2.2)]),
        e(2, "US", "CPI y/y", "high", "percent", "", [None, Some(2.8), Some(2.7)]),
        e(26, "US", "Non Farm Payrolls", "high", "", "thousands", [None, Some(150.0), Some(139.0)]),
        e(50, "US", "Fed Interest Rate Decision", "high", "percent", "", [None, Some(4.25), Some(4.5)]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_feed_and_knows_when_higher_is_worse() {
        // The example on the feed's own guide page, shortened, plus a jobless figure.
        let json = br#"[{"eventId":"a","time":"2026-08-17T20:00:00Z","countryCode":"US","currency":"USD","name":"Initial Jobless Claims","importance":"medium","type":"indicator","unit":"number","multiplier":"thousands","actual":240,"forecast":225,"previous":221,"revisedPrevious":222,"timeMode":"exact"},
                       {"time":"2026-08-16T12:30:00Z","countryCode":"US","currency":"USD","name":"CPI y/y","importance":"high","unit":"percent","multiplier":null,"actual":null,"forecast":2.8,"previous":2.7}]"#;
        let v = parse(json).unwrap();
        assert_eq!(v[0].name, "CPI y/y");
        assert_eq!(v[0].figure(v[0].forecast), "2.8%");
        assert_eq!(v[1].figure(v[1].actual), "240K");
        assert_eq!(reading(&v[1]).unwrap().1, vec![("USD", -1), ("Gold", 1), ("Oil", -1), ("BTC", 1)]);
        assert!(reading(&v[0]).unwrap().0.starts_with("If"));
        assert!(parse(b"<html>").is_err());
    }

    #[test]
    fn each_symbol_gets_its_own_news() {
        let v = sample(chrono::Utc::now());
        let names = |m: Market| v.iter().filter(|e| m.lists(e)).map(|e| e.name.as_str()).collect::<Vec<_>>();
        let money = |c: &str| Market::Money(c.into());
        assert_eq!(names(Market::Gold), ["Initial Jobless Claims", "CPI y/y", "Non Farm Payrolls", "Fed Interest Rate Decision"]);
        assert_eq!(names(Market::Btc), names(Market::Gold));
        assert_eq!(names(Market::Oil), ["EIA Crude Oil Inventories", "Initial Jobless Claims", "Non Farm Payrolls", "Fed Interest Rate Decision"]);
        // Its own releases and the big US ones; a medium US one is left out.
        assert_eq!(names(money("EUR")), ["CPI y/y", "CPI y/y", "Non Farm Payrolls", "Fed Interest Rate Decision"]);
        assert_eq!(names(money("JPY")), ["CPI y/y", "Non Farm Payrolls", "Fed Interest Rate Decision"]);
        assert_eq!(names(market_of("EURJPY", false)), names(money("EUR")));
        let cpi = v.iter().find(|e| e.name == "CPI y/y" && e.country_code == "US").unwrap();
        let arrows = |m: Market| reading_for(cpi, &m).map(|r| r.1);
        assert_eq!(arrows(Market::Gold), Some(vec![("Gold".into(), -1)]));
        assert_eq!(arrows(money("EUR")), Some(vec![("USD".into(), 1)]));
        // The dollar up is EURUSD down and USDJPY up.
        assert_eq!(arrows(market_of("EURUSDm", false)), Some(vec![("EURUSD".into(), -1)]));
        assert_eq!(arrows(market_of("USDJPY", false)), Some(vec![("USDJPY".into(), 1)]));
        assert_eq!(arrows(market_of("US500", false)), Some(vec![("USD".into(), 1)]));
        assert!(arrows(Market::Oil).is_none());
    }

    #[test]
    fn any_symbol_has_a_market() {
        for name in ["XAUUSD.sc", "GOLD.i#", "XAGUSD", "PAXGUSDT"] {
            assert_eq!(market_of(name, name.ends_with('T')), Market::Gold, "{name}");
        }
        assert_eq!(market_of("USOIL.i", false), Market::Oil);
        assert_eq!(market_of("DOTUSDT", true), Market::Btc);
        assert_eq!(market_of("audcad.r", false), Market::Pair("AUD".into(), "CAD".into()));
        assert_eq!(market_of("USDCNH", false), Market::Pair("USD".into(), "CNY".into()));
        assert_eq!(market_of("gbp", false), Market::Money("GBP".into()));
        assert_eq!(market_of("GER40.cash", false), Market::Shares("EUR".into()));
        assert_eq!(market_of("#AAPL", false), Market::Shares("USD".into()));
        // Not on a letter's edge: no panic.
        assert_eq!(market_of("¥€$é", false), Market::Shares("USD".into()));
    }

    #[test]
    fn search_puts_names_that_start_with_it_first() {
        let names: Vec<String> = ["CHFUSD", "USDJPY.i", "USDJPY", "AUDUSD", "GOLD"].map(String::from).to_vec();
        assert_eq!(search(names.iter(), " usd ", 3), ["USDJPY", "USDJPY.i", "CHFUSD"]);
        assert!(search(names.iter(), "zzz", 3).is_empty());
    }
}
