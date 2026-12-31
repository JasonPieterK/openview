//! What a chart is told about its symbol: name, market, trades done and the releases of the
//! economic calendar, and the notice when one comes out.

use super::*;
use crate::canvas::{Info, Mark};
use openview::news::Event as Release;

/// Whether a release is news for a symbol, by the money and metals in its name.
fn concerns(symbol: &Symbol, e: &Release) -> bool {
    use openview::news::Tab;
    if e.kind == "holiday" || e.weight() < 2 {
        return false;
    }
    let n = symbol.name.to_uppercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["XAU", "XAG", "GOLD", "SILVER"]) {
        return Tab::Gold.lists(e);
    }
    if has(&["OIL", "WTI", "XTI", "XBR", "BRENT"]) {
        return Tab::Oil.lists(e);
    }
    if symbol.src == Source::Binance || has(&["BTC", "ETH"]) {
        return Tab::Btc.lists(e);
    }
    e.weight() == 3 && e.country_code == "US" || e.currency.len() == 3 && n.contains(&e.currency)
}

fn mark(e: &Release, past: bool) -> Mark {
    let when = crate::canvas::local(e.at()).map(|d| d.format(if e.all_day() { "%a %d %b" } else { "%a %d %b  %H:%M" }).to_string()).unwrap_or_default();
    let figures = if past && e.actual.is_some() { format!("actual {}, forecast {}, before {}", e.figure(e.actual), e.figure(e.forecast), e.figure(e.previous)) } else { format!("forecast {}, before {}", e.figure(e.forecast), e.figure(e.previous)) };
    Mark { at: e.at(), weight: e.weight(), currency: e.currency.clone(), text: format!("{when}   {} {}\n{figures}", e.currency, e.name) }
}

/// Learn how far a broker's clock is ahead of UTC from a candle that is forming: brokers write
/// their own time. An old candle, such as Friday's on a Sunday, would put it behind, and is no witness.
pub(super) fn broker_clock(key: &Key, t: i64) {
    let frame = openview::core::secs(key.1);
    if key.0.src == Source::Mt5 && frame <= 3600 {
        if let Some(ahead) = hours_ahead(t - chrono::Utc::now().timestamp()) {
            chart::BROKER.store(ahead, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// `late`: seconds from now to the start of the forming candle, by the broker's clock.
fn hours_ahead(late: i64) -> Option<i64> {
    // A minute of slack for clocks that are not exact.
    let hours = -(60 - late).div_euclid(3600);
    (0..=4).contains(&hours).then_some(hours * 3600)
}

impl App {
    pub(super) fn chart_info(&self, key: &Key) -> Info {
        let s = &key.0;
        let set = &self.state.chart;
        let spec = self.trade.specs.get(&s.name).filter(|x| s.src == Source::Mt5 && !x.desc.is_empty());
        let name = spec.map_or_else(|| symbols::describe(s), |x| x.desc.clone());
        let live = self.status.get(&src_id(s.src)).is_some_and(|x| x.0);
        let mut info = Info { name, open: live.then(|| !self.market_closed(s, self.path_of(s))), ..Info::default() };
        if set.trading.marks {
            info.deals = self.trade.deals.iter().filter(|d| s.src == Source::Mt5 && d.symbol == s.name).cloned().collect();
        }
        if set.events.economic || set.events.latest {
            let now = chrono::Utc::now().timestamp();
            self.news.with(|list| {
                let mine = || list.iter().filter(|e| concerns(s, e));
                if set.events.economic {
                    info.events = mine().filter(|e| e.at() >= now || !set.events.only_future).map(|e| mark(e, e.at() < now)).collect();
                }
                if set.events.latest {
                    // The newest one that is out, for a day.
                    info.latest = mine().filter(|e| e.at() < now && now - e.at() < 86_400).max_by_key(|e| e.at()).map(|e| mark(e, true));
                }
            });
        }
        info
    }

    /// Keeps the calendar fresh while a setting uses it, and announces what comes out.
    pub(super) fn news_tick(&mut self, ctx: &egui::Context) {
        let set = self.state.chart.events;
        let now = chrono::Utc::now().timestamp();
        if !set.wants_news() {
            self.announced = now;
            return;
        }
        self.refresh_news(ctx);
        let since = self.announced.max(now - 300);
        if set.notify && now > since {
            let shown: Vec<Symbol> = self.state.layout.panes.iter().take(self.state.layout.count).map(|p| p.symbol.clone()).collect();
            let out = self.news.with(|list| list.iter().find(|e| !e.all_day() && (since + 1..=now).contains(&e.at()) && shown.iter().any(|s| concerns(s, e))).map(|e| format!("{} {} is out (forecast {})", e.currency, e.name, e.figure(e.forecast))));
            if let Some(text) = out.flatten() {
                let at = Instant::now();
                self.toast = Some((text, at));
                self.sticky = (!self.state.chart.alerts.hide).then_some(at);
                let set = &self.state.chart.alerts;
                cue::play(Cue::Alert, set.tone, if self.state.sound && set.sound { set.volume } else { 0.0 }, self.state.vibrate);
            }
        }
        self.announced = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brokers_clock_is_read_from_a_forming_candle() {
        // A 15 minute candle that began 7 minutes ago, at brokers on UTC and on UTC+3.
        assert_eq!(hours_ahead(-420), Some(0));
        assert_eq!(hours_ahead(3 * 3600 - 420), Some(3 * 3600));
        assert_eq!(hours_ahead(0), Some(0));
        assert_eq!(hours_ahead(20), Some(0));
        // Friday's last candle on Sunday says nothing.
        assert_eq!(hours_ahead(-40 * 3600), None);
    }

    #[test]
    fn releases_go_to_the_symbols_they_move() {
        let e = |cc: &str, cur: &str, name: &str, weight: &str| Release { time: "2026-12-30T13:30:00Z".into(), country_code: cc.into(), currency: cur.into(), name: name.into(), importance: weight.into(), ..Release::default() };
        let m = |n: &str| Symbol::new(Source::Mt5, n);
        let ecb = e("EU", "EUR", "ECB Interest Rate Decision", "high");
        assert!(concerns(&m("EURUSD.x"), &ecb) && !concerns(&m("XAUUSD"), &ecb) && !concerns(&m("USDJPY"), &ecb));
        let cpi = e("US", "USD", "CPI y/y", "high");
        assert!(concerns(&m("GOLD.i#"), &cpi) && concerns(&m("USDJPY"), &cpi) && concerns(&Symbol::new(Source::Binance, "BTCUSDT"), &cpi));
        assert!(!concerns(&m("USDJPY"), &e("US", "USD", "Crude stocks", "low")));
    }
}
