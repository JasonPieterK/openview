//! Open trades of one symbol and one side taken as one: total lots, average price, what a
//! stop or target is worth. And the sums behind the order ticket: pips, money, percent of
//! the balance, and the lots for a set risk. Nothing here draws or sends.

use crate::core::{money, parse_money, parse_price};
use crate::mt5::{Position, Spec};
use serde::{Deserialize, Serialize};

/// The stop losses, or the take profits, of a group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    /// No trade has one.
    None,
    /// All have this one.
    One(f64),
    /// They differ, or only some have one.
    Mixed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub symbol: String,
    pub buy: bool,
    pub tickets: Vec<u64>,
    pub lots: f64,
    /// The average open price, by volume.
    pub open: f64,
    pub now: f64,
    pub sl: Level,
    pub tp: Level,
    /// Without swap, which has a column of its own.
    pub profit: f64,
    pub swap: f64,
    /// When the first of them was opened.
    pub time: i64,
}

fn level(all: &[&Position], of: impl Fn(&Position) -> f64) -> Level {
    let first = all.first().map_or(0.0, |p| of(p));
    match all.iter().all(|p| of(p) == first) {
        true if first > 0.0 => Level::One(first),
        true => Level::None,
        false => Level::Mixed,
    }
}

/// `all` as one. They must be of one symbol and side, and not none.
pub fn joined(all: &[&Position]) -> Group {
    let lots: f64 = all.iter().map(|p| p.volume).sum();
    let open = if lots > 0.0 { all.iter().map(|p| p.open * p.volume).sum::<f64>() / lots } else { 0.0 };
    let sum = |of: fn(&Position) -> f64| all.iter().map(|p| of(p)).sum::<f64>();
    Group {
        symbol: all.first().map_or_else(String::new, |p| p.symbol.clone()),
        buy: all.first().is_some_and(|p| p.buy),
        tickets: all.iter().map(|p| p.ticket).collect(),
        lots: (lots * 1e8).round() / 1e8,
        open,
        now: all.last().map_or(0.0, |p| p.now),
        sl: level(all, |p| p.sl),
        tp: level(all, |p| p.tp),
        profit: sum(|p| p.profit),
        swap: sum(|p| p.swap),
        time: all.iter().map(|p| p.time).min().unwrap_or(0),
    }
}

/// One group for each symbol and side, in the order they first appear.
pub fn groups(all: &[Position]) -> Vec<Group> {
    let mut sets: Vec<Vec<&Position>> = Vec::new();
    for p in all {
        match sets.iter_mut().find(|s| s[0].symbol == p.symbol && s[0].buy == p.buy) {
            Some(s) => s.push(p),
            None => sets.push(vec![p]),
        }
    }
    sets.iter().map(|s| joined(s)).collect()
}

/// A count for a small badge.
pub fn badge(n: usize) -> String {
    if n > 99 { "99+".into() } else { n.to_string() }
}

/// The price move called one pip: ten points where the broker quotes a fraction of a pip
/// (3 or 5 decimals), else one point.
pub fn pip(digits: u8) -> f64 {
    let point = 10f64.powi(-i32::from(digits));
    if digits == 3 || digits == 5 { point * 10.0 } else { point }
}

/// Pips as the points MetaTrader counts a deviation in.
pub fn points(pips: f64, digits: u8) -> u32 {
    (pips * if digits == 3 || digits == 5 { 10.0 } else { 1.0 }).round().clamp(0.0, 1e6) as u32
}

/// `money` as a percentage of `balance`; None without a balance.
pub fn percent(money: f64, balance: f64) -> Option<f64> {
    (balance > 0.0).then(|| money / balance * 100.0)
}

/// Lots that lose at most `money` over `distance`. Rounds down, never up; None when even the
/// smallest volume would lose more, or something needed is not known.
pub fn risk_lots(money: f64, distance: f64, per_unit: f64, spec: &Spec) -> Option<f64> {
    let loss = distance.abs() * per_unit;
    if !(money > 0.0 && loss > 0.0 && loss.is_finite()) {
        return None;
    }
    let step = if spec.step > 0.0 { spec.step } else { 0.01 };
    let v = ((money / loss / step + 1e-9).floor() * step * 1e8).round() / 1e8;
    (v >= spec.min.max(step)).then(|| if spec.max > 0.0 { v.min(spec.max) } else { v })
}

/// What a stop or target is typed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[default]
    Price,
    Pips,
    Money,
    Percent,
}

impl Unit {
    pub const ALL: [Unit; 4] = [Unit::Price, Unit::Pips, Unit::Money, Unit::Percent];
    /// Its name in a menu, and short in a box.
    pub fn name(self, currency: &str) -> String {
        match self {
            Unit::Price => "Price".into(),
            Unit::Pips => "Pips".into(),
            Unit::Money if currency.is_empty() => "Money".into(),
            Unit::Money => currency.into(),
            Unit::Percent => "%".into(),
        }
    }
}

/// What a stop is measured from.
#[derive(Clone, Copy, Debug)]
pub struct Basis {
    pub entry: f64,
    pub buy: bool,
    pub lots: f64,
    /// Money per lot per 1.0 move; 0 while the terminal has not said.
    pub per_unit: f64,
    pub digits: u8,
    pub balance: f64,
}

impl Basis {
    /// What is won at `at`; negative is a loss.
    pub fn gain(&self, at: f64) -> f64 {
        (at - self.entry) * if self.buy { 1.0 } else { -1.0 } * self.lots * self.per_unit
    }

    fn round(&self, at: f64) -> f64 {
        let scale = 10f64.powi(i32::from(self.digits));
        (at * scale).round() / scale
    }

    /// A typed stop (or target) as a price: 0 for an empty box, None when it cannot be used.
    /// An amount without a sign is a loss for a stop and a profit for a target.
    pub fn price(&self, text: &str, unit: Unit, stop: bool) -> Option<f64> {
        let t = text.trim();
        if t.is_empty() {
            return Some(0.0);
        }
        if unit == Unit::Price {
            return parse_price(t);
        }
        let bare = t.trim_start_matches(['+', '-']);
        let amount = if unit == Unit::Money { parse_money(bare)? } else { parse_price(bare)? };
        let loss = if stop { !t.starts_with('+') } else { t.starts_with('-') };
        let value = self.lots * self.per_unit;
        let far = match unit {
            Unit::Pips => amount * pip(self.digits),
            _ if value <= 0.0 => return None,
            Unit::Money => amount / value,
            _ if self.balance <= 0.0 => return None,
            _ => amount * self.balance / 100.0 / value,
        };
        if self.entry <= 0.0 {
            return None;
        }
        let at = self.round(self.entry + if self.buy != loss { far } else { -far });
        (at > 0.0).then_some(at)
    }

    /// The other way round: how a price is written in `unit`. Empty when it cannot be.
    pub fn text(&self, at: f64, unit: Unit, stop: bool) -> String {
        if at <= 0.0 {
            return String::new();
        }
        let won = (at - self.entry) * if self.buy { 1.0 } else { -1.0 };
        let value = match unit {
            Unit::Price => return format!("{at:.*}", usize::from(self.digits)),
            Unit::Pips => won / pip(self.digits),
            _ if self.per_unit <= 0.0 => return String::new(),
            Unit::Money => self.gain(at),
            Unit::Percent => match percent(self.gain(at), self.balance) {
                Some(v) => v,
                None => return String::new(),
            },
        };
        let text = match unit {
            Unit::Pips => format!("{:.1}", value.abs()).trim_end_matches(".0").to_string(),
            _ => money(value.abs()),
        };
        match (stop, value > 0.0) {
            _ if text == "0" || text == "0.00" => text,
            (true, true) => format!("+{text}"),
            (false, false) => format!("-{text}"),
            _ => text,
        }
    }
}

/// Whether a stop loss or take profit lies on the side of `now` where a broker takes it.
pub fn beyond(buy: bool, stop: bool, now: f64, at: f64) -> bool {
    at <= 0.0 || now <= 0.0 || if buy == stop { at < now } else { at > now }
}

/// A price in three sizes, as on a dealing ticket: 3,532.|20|0. The last part is the
/// fraction of a pip, where the broker quotes one.
pub fn pipette(at: f64, digits: u8) -> [String; 3] {
    let text = format!("{at:.*}", usize::from(digits));
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut grouped = money(whole.parse().unwrap_or(0.0));
    grouped.truncate(grouped.len() - 3);
    let all = if part.is_empty() { grouped } else { format!("{grouped}.{part}") };
    let sup = usize::from(digits == 3 || digits == 5);
    let end = all.len() - sup;
    let mut from = end.saturating_sub(2);
    // Two figures, never the point itself.
    while from > 0 && all[from..end].bytes().filter(u8::is_ascii_digit).count() < 2 {
        from -= 1;
    }
    [all[..from].into(), all[from..end].into(), all[end..].into()]
}

/// The currency a symbol is quoted in, when its name says so: USD for XAUUSD and EURUSDm.
pub fn quoted_in(symbol: &str) -> Option<&str> {
    const KNOWN: [&str; 14] = ["USD", "EUR", "GBP", "JPY", "CHF", "AUD", "NZD", "CAD", "SGD", "HKD", "CNH", "ZAR", "MXN", "TRY"];
    symbol.get(3..6).filter(|q| KNOWN.contains(q))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(ticket: u64, symbol: &str, buy: bool, volume: f64, open: f64, tp: f64) -> Position {
        Position { ticket, symbol: symbol.into(), buy, volume, open, tp, now: 3537.5, profit: 10.0, swap: -1.0, time: 100 - ticket as i64, ..Position::default() }
    }

    #[test]
    fn trades_join_by_symbol_and_side() {
        let all = [p(1, "XAUUSD", false, 0.2, 3536.0, 3530.0), p(2, "XAUUSD", true, 0.1, 3500.0, 0.0), p(3, "XAUUSD", false, 0.1, 3539.0, 3530.0), p(4, "EURUSD", false, 1.0, 1.1, 0.0)];
        let got = groups(&all);
        assert_eq!(got.iter().map(|g| (g.symbol.as_str(), g.buy, g.tickets.clone())).collect::<Vec<_>>(), [("XAUUSD", false, vec![1, 3]), ("XAUUSD", true, vec![2]), ("EURUSD", false, vec![4])]);
        // By volume, not by count.
        assert!((got[0].open - 3537.0).abs() < 1e-9);
        assert_eq!((got[0].lots, got[0].profit, got[0].swap, got[0].time), (0.3, 20.0, -2.0, 97));
        assert_eq!((got[0].tp, got[0].sl, got[1].tp), (Level::One(3530.0), Level::None, Level::None));
        assert!(groups(&[]).is_empty());
    }

    #[test]
    fn different_or_missing_stops_are_mixed() {
        let all = [p(1, "G", true, 0.1, 1.0, 2.0), p(2, "G", true, 0.1, 1.0, 3.0)];
        assert_eq!(groups(&all)[0].tp, Level::Mixed);
        let all = [p(1, "G", true, 0.1, 1.0, 2.0), p(2, "G", true, 0.1, 1.0, 0.0)];
        assert_eq!(groups(&all)[0].tp, Level::Mixed);
        assert_eq!((badge(99), badge(100)), ("99".to_string(), "99+".to_string()));
    }

    /// The person's own figures: 25.74 lots sold at 3536.794, target 3530.
    fn sold() -> Basis {
        Basis { entry: 3536.794, buy: false, lots: 25.74, per_unit: 100.0, digits: 3, balance: 165_760.0 }
    }

    #[test]
    fn a_group_is_worth_what_its_trades_are() {
        let b = sold();
        assert!((b.gain(3530.0) - 17_487.756).abs() < 0.01);
        assert_eq!(format!("{:+.2} %", percent(b.gain(3530.0), b.balance).unwrap()), "+10.55 %");
        assert_eq!(percent(5.0, 0.0), None);
        // The average price gives the same sum as each trade by itself.
        let all: Vec<Position> = (1..30).map(|k| p(k, "G", false, 0.01 * k as f64, 3500.0 + k as f64 * 1.37, 0.0)).collect();
        let g = &groups(&all)[0];
        let each: f64 = all.iter().map(|p| (p.open - 3480.0) * p.volume * 100.0).sum();
        assert!((Basis { entry: g.open, lots: g.lots, ..b }.gain(3480.0) - each).abs() < 1e-6);
    }

    #[test]
    fn stops_are_typed_as_price_pips_money_or_percent() {
        let b = Basis { entry: 2000.0, buy: true, lots: 0.5, per_unit: 100.0, digits: 3, balance: 10_000.0 };
        assert_eq!(b.price("1998.5", Unit::Price, true), Some(1998.5));
        assert_eq!(b.price("150", Unit::Pips, true), Some(1998.5));
        assert_eq!(b.price("+150", Unit::Pips, true), Some(2001.5));
        assert_eq!(b.price("75", Unit::Money, true), Some(1998.5));
        assert_eq!(b.price("0.75", Unit::Percent, true), Some(1998.5));
        assert_eq!(b.price("75", Unit::Money, false), Some(2001.5));
        assert_eq!(Basis { buy: false, ..b }.price("75", Unit::Money, false), Some(1998.5));
        assert_eq!(b.price("", Unit::Money, true), Some(0.0));
        assert_eq!(b.price("abc", Unit::Pips, true), None);
        assert_eq!(b.price("1.000", Unit::Money, true), None, "a dot for thousands is not one");
        for unit in Unit::ALL {
            for (at, stop) in [(1998.5, true), (2001.5, true), (2003.0, false), (1997.0, false)] {
                let text = b.text(at, unit, stop);
                assert_eq!(b.price(&text, unit, stop), Some(at), "{unit:?} {text}");
            }
        }
        // Without the symbol's value money says nothing, and pips still do.
        let blind = Basis { per_unit: 0.0, ..b };
        assert_eq!((blind.price("75", Unit::Money, true), blind.price("150", Unit::Pips, true)), (None, Some(1998.5)));
        assert_eq!(blind.text(1998.5, Unit::Money, true), "");
    }

    #[test]
    fn risk_gives_lots_that_never_lose_more() {
        let spec = Spec { min: 0.01, max: 50.0, step: 0.01, ..Spec::default() };
        // 100 of money, 3.0 away, 100 a lot for each 1.0: a third of a lot.
        assert_eq!(risk_lots(100.0, 3.0, 100.0, &spec), Some(0.33));
        assert_eq!(risk_lots(100.0, -3.0, 100.0, &spec), Some(0.33));
        assert_eq!(risk_lots(2.0, 3.0, 100.0, &spec), None, "the smallest volume loses 3");
        assert_eq!(risk_lots(1e9, 3.0, 100.0, &spec), Some(50.0));
        assert_eq!(risk_lots(100.0, 0.0, 100.0, &spec), None);
        assert_eq!(risk_lots(100.0, 3.0, 0.0, &spec), None);
        for k in 1..400 {
            let far = f64::from(k) * 0.037;
            if let Some(v) = risk_lots(250.0, far, 100.0, &spec) {
                assert!(v * far * 100.0 <= 250.0 + 1e-6);
            }
        }
    }

    #[test]
    fn pips_follow_the_decimals() {
        assert!((pip(3) - 0.01).abs() < 1e-12 && (pip(2) - 0.01).abs() < 1e-12 && (pip(5) - 0.0001).abs() < 1e-12);
        assert_eq!((points(10.0, 3), points(10.0, 2), points(2.5, 5), points(-4.0, 5)), (100, 10, 25, 0));
    }

    #[test]
    fn stops_lie_on_their_side_of_the_price() {
        assert!(beyond(true, true, 100.0, 90.0) && !beyond(true, true, 100.0, 110.0));
        assert!(beyond(false, false, 100.0, 90.0) && !beyond(false, true, 100.0, 90.0));
        assert!(beyond(false, true, 100.0, 0.0));
    }

    #[test]
    fn prices_split_for_the_ticket() {
        let say = |v, d| pipette(v, d).join("|");
        assert_eq!(say(3532.200, 3), "3,532.|20|0");
        assert_eq!(say(1.10345, 5), "1.10|34|5");
        assert_eq!(say(2000.5, 2), "2,000.|50|");
        assert_eq!(say(39512.0, 0), "39,5|12|");
        assert_eq!(say(39512.4, 1), "39,51|2.4|");
        assert_eq!((quoted_in("XAUUSD"), quoted_in("EURUSDm"), quoted_in("GOLD.i#"), quoted_in("US30")), (Some("USD"), Some("USD"), None, None));
    }
}
