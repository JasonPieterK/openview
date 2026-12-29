//! The economic calendar: what is coming, what came out, and how such a number is usually read.
//! The data is biquote.io's free calendar, fetched only while the news is on screen.

use serde::Deserialize;

const FROM: &str = "https://biquote.io/api/calendar";
/// The countries whose releases move the markets this app shows.
pub const MAJOR: &str = "US,EU,GB,JP,CN";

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

/// The symbol the news list is narrowed to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Gold,
    Btc,
    Oil,
    Eur,
    Gbp,
    Jpy,
    Cny,
}

pub const TABS: [(Tab, &str); 7] = [(Tab::Gold, "Gold"), (Tab::Btc, "BTC"), (Tab::Oil, "US Oil"), (Tab::Eur, "EUR"), (Tab::Gbp, "GBP"), (Tab::Jpy, "JPY"), (Tab::Cny, "CNY")];

impl Tab {
    /// Its name on the arrows: one of `MARKETS`, or a currency.
    fn market(self) -> &'static str {
        match self {
            Tab::Gold => "Gold",
            Tab::Btc => "BTC",
            Tab::Oil => "Oil",
            Tab::Eur => "EUR",
            Tab::Gbp => "GBP",
            Tab::Jpy => "JPY",
            Tab::Cny => "CNY",
        }
    }

    fn currency(self) -> bool {
        !MARKETS.contains(&self.market())
    }

    /// Whether this release is news for the symbol.
    pub fn lists(self, e: &Event) -> bool {
        let us = e.country_code == "US";
        // A currency trades against the dollar, so the big US releases move it too.
        if self.currency() {
            return e.currency == self.market() || (us && e.weight() == 3);
        }
        let name = e.name.to_lowercase();
        if self == Tab::Oil && (name.contains("opec") || name.contains("crude")) {
            return true;
        }
        let column = MARKETS.iter().position(|m| *m == self.market()).unwrap_or(0);
        match Kind::of(&e.name) {
            Some(kind) => us && kind.above()[column] != 0,
            // A big release or speech of no known kind still shakes gold and bitcoin.
            None => us && e.weight() == 3 && self != Tab::Oil,
        }
    }
}

/// `reading`, with only the arrows that concern this symbol.
pub fn reading_for(e: &Event, tab: Tab) -> Option<(&'static str, Vec<(&str, i8)>)> {
    let (words, mut moves) = reading(e)?;
    if moves.is_empty() {
        return Some((words, moves));
    }
    moves.retain(|m| m.0 == tab.market() || (tab.currency() && m.0 == "USD"));
    (!moves.is_empty()).then_some((words, moves))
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
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(20))).tls_config(crate::feed::tls()).build().into();
    let day = |d: i64| (chrono::Utc::now() + chrono::Duration::days(d)).format("%Y-%m-%d").to_string();
    let get = |url: String| {
        let mut r = agent.get(&url).call().map_err(|e| e.to_string())?;
        r.body_mut().with_config().limit(8 << 20).read_to_vec().map_err(|e| e.to_string())
    };
    // The feed's own default range is the fallback should it refuse the dates.
    let body = get(format!("{FROM}?from={}&to={}&countries={MAJOR}", day(-7), day(8))).or_else(|_| get(FROM.into())).map_err(|e| format!("The news could not be loaded. {e}"))?;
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
        let names = |tab: Tab| v.iter().filter(|e| tab.lists(e)).map(|e| e.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(Tab::Gold), ["Initial Jobless Claims", "CPI y/y", "Non Farm Payrolls", "Fed Interest Rate Decision"]);
        assert_eq!(names(Tab::Btc), names(Tab::Gold));
        assert_eq!(names(Tab::Oil), ["EIA Crude Oil Inventories", "Initial Jobless Claims", "Non Farm Payrolls", "Fed Interest Rate Decision"]);
        // Its own releases and the big US ones; a medium US one is left out.
        assert_eq!(names(Tab::Eur), ["CPI y/y", "CPI y/y", "Non Farm Payrolls", "Fed Interest Rate Decision"]);
        assert_eq!(names(Tab::Jpy), ["CPI y/y", "Non Farm Payrolls", "Fed Interest Rate Decision"]);
        let cpi = v.iter().find(|e| e.name == "CPI y/y" && e.country_code == "US").unwrap();
        assert_eq!(reading_for(cpi, Tab::Gold).unwrap().1, vec![("Gold", -1)]);
        assert_eq!(reading_for(cpi, Tab::Eur).unwrap().1, vec![("USD", 1)]);
        assert!(reading_for(cpi, Tab::Oil).is_none());
    }
}
