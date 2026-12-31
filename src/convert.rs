//! The account's money shown in a second currency the person picks, beside the broker's own.
//! Orders, stops and limits stay in the broker's currency: this is only for reading.

use std::cell::RefCell;

/// What can be picked, with the sign written before the amount.
pub const CHOICES: [(&str, &str); 19] = [
    ("IDR", "Rp"), ("USD", "$"), ("EUR", "€"), ("GBP", "£"), ("JPY", "¥"), ("SGD", "S$"), ("MYR", "RM "), ("AUD", "A$"), ("CNY", "CN¥"), ("THB", "฿"),
    ("INR", "₹"), ("HKD", "HK$"), ("PHP", "₱"), ("VND", "₫"), ("KRW", "₩"), ("CHF", "CHF "), ("CAD", "C$"), ("AED", "AED "), ("SAR", "SAR "),
];

/// Daily central bank rates, free and without a key. See https://frankfurter.dev.
const SOURCE: &str = "https://api.frankfurter.dev/v2/rate";

thread_local! {
    /// What the frame being drawn converts from and to, and at what rate.
    static NOW: RefCell<Option<(String, String, f64)>> = const { RefCell::new(None) };
}

/// Cent accounts count in hundredths: the currency behind them and how many make one.
pub fn unit_of(currency: &str) -> (&str, f64) {
    match currency {
        "USC" => ("USD", 100.0),
        "EUC" => ("EUR", 100.0),
        other => (other, 1.0),
    }
}

/// Set once a frame on the drawing thread. `rate`: one unit of `from` in `to`.
pub fn set(now: Option<(&str, &str, f64)>) {
    let now = now.filter(|(from, to, rate)| from != to && *rate > 0.0 && rate.is_finite());
    NOW.with(|n| *n.borrow_mut() = now.map(|(f, t, r)| (f.to_string(), t.to_string(), r)));
}

/// An amount of `to`, without decimals where the currency is not counted in them.
fn written(v: f64, to: &str) -> String {
    let whole = matches!(to, "IDR" | "JPY" | "KRW" | "VND");
    let text = crate::core::money(if whole { v.abs().round() } else { v.abs() });
    let text = if whole { text.trim_end_matches(".00") } else { &text };
    let mark = CHOICES.iter().find(|c| c.0 == to).map_or("", |c| c.1);
    let sign = if v < 0.0 && text.bytes().any(|b| b.is_ascii_digit() && b != b'0') { "-" } else { "" };
    format!("{sign}{} {text}", mark.trim_end())
}

/// "≈ Rp 1,625,000" for `v` in `currency`; None when no second currency applies to it.
pub fn also(v: f64, currency: &str) -> Option<String> {
    NOW.with(|n| n.borrow().as_ref().filter(|(from, ..)| from == currency && v.is_finite()).map(|(_, to, rate)| format!("≈ {}", written(v * rate, to))))
}

/// `text`, with the second currency after it where one applies.
pub fn both(text: String, v: f64, currency: &str) -> String {
    match also(v, currency) {
        Some(more) => format!("{text}  {more}"),
        None => text,
    }
}

/// The rate in an answer of the rate server.
fn read(v: &serde_json::Value, to: &str) -> Option<f64> {
    v["rate"].as_f64().or_else(|| v["rates"][to].as_f64()).filter(|r| *r > 0.0 && r.is_finite())
}

/// Today's rate for one `from` in `to`, and the day it is of. Blocks: call off the drawing thread.
pub fn fetch(from: &str, to: &str) -> Result<(f64, String), String> {
    let (base, per) = unit_of(from);
    if base == to {
        return Ok((1.0 / per, String::new()));
    }
    if !base.bytes().chain(to.bytes()).all(|b| b.is_ascii_uppercase()) {
        return Err("unknown currency".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(15))).tls_config(crate::feed::tls()).build().into();
    let mut answer = agent.get(format!("{SOURCE}/{base}/{to}")).call().map_err(|e| e.to_string())?;
    let text = answer.body_mut().with_config().limit(1 << 16).read_to_string().map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let rate = read(&v, to).ok_or_else(|| "no rate in the answer".to_string())?;
    Ok((rate / per, v["date"].as_str().unwrap_or("").to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_second_currency_only_for_the_account_it_was_set_for() {
        set(Some(("USD", "IDR", 16_000.0)));
        assert_eq!(also(101.5, "USD").as_deref(), Some("≈ Rp 1,624,000"));
        assert_eq!(also(-2.0, "USD").as_deref(), Some("≈ -Rp 32,000"));
        assert_eq!(also(1.0, "EUR"), None);
        assert_eq!(both("+$1.00".into(), 1.0, "USD"), "+$1.00  ≈ Rp 16,000");
        set(Some(("USD", "USD", 1.0)));
        assert_eq!(also(1.0, "USD"), None);
        set(None);
        assert_eq!(both("$1.00".into(), 1.0, "USD"), "$1.00");
    }

    #[test]
    fn reads_a_rate_and_knows_cent_accounts() {
        assert_eq!(read(&serde_json::json!({"rate": 16000.5}), "IDR"), Some(16000.5));
        assert_eq!(read(&serde_json::json!({"rates": {"IDR": 2.0}}), "IDR"), Some(2.0));
        assert_eq!(read(&serde_json::json!({"rate": -1}), "IDR"), None);
        assert_eq!(unit_of("USC"), ("USD", 100.0));
    }
}
