//! What a chart is told about its symbol: name, market, trades done and the releases of the
//! economic calendar, and the notice when one comes out.

use super::*;
use crate::canvas::{Info, Mark};
use openview::news::Event as Release;

/// Whether a release is news for a symbol, by the money and metals in its name.
fn concerns(symbol: &Symbol, e: &Release) -> bool {
    e.kind != "holiday" && e.weight() >= 2 && openview::news::market_of(&symbol.name, symbol.src == Source::Binance).lists(e)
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
        if set.notify {
            // Also with a still market, when nothing else would draw.
            ctx.request_repaint_after(std::time::Duration::from_secs(30));
        }
        let since = self.announced.max(now - 300);
        if set.notify && now > since {
            // The chart's symbol and every one with a trade open or an order waiting.
            let shown: Vec<Symbol> = self
                .state
                .layout
                .panes
                .iter()
                .map(|p| p.symbol.clone())
                .chain(self.trade.positions.iter().map(|p| &p.symbol).chain(self.trade.resting.iter().map(|o| &o.symbol)).map(|s| Symbol::new(Source::Mt5, s)))
                .collect();
            let out = self.news.with(|list| list.iter().find(|e| due(e, since, now) && shown.iter().any(|s| concerns(s, e))).map(|e| format!("{} {} in {} minutes", e.currency, e.name, (e.at() - now + 59) / 60)));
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

/// How long before a big release it is told.
const AHEAD: i64 = 15 * 60;

/// Whether the moment to tell of this release fell after `since` and by `now`.
fn due(e: &Release, since: i64, now: i64) -> bool {
    e.weight() == 3 && !e.all_day() && e.at() > now && (since + 1..=now).contains(&(e.at() - AHEAD))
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
    fn a_big_release_is_told_once_a_quarter_hour_ahead() {
        let e = Release { time: "2026-12-30T13:30:00Z".into(), currency: "USD".into(), importance: "high".into(), ..Release::default() };
        let at = e.at();
        assert!(due(&e, at - AHEAD - 1, at - AHEAD));
        assert!(!due(&e, at - AHEAD, at - AHEAD + 1), "told already");
        assert!(!due(&e, at - 2 * AHEAD, at - AHEAD - 1), "not yet");
        assert!(!due(&Release { importance: "medium".into(), ..e.clone() }, at - AHEAD - 1, at - AHEAD));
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
