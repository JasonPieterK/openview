//! The account's money shown in a second currency the person picks, beside the broker's own.
//! Orders, stops and limits stay in the broker's currency: this is only for reading.

use std::cell::RefCell;

/// Every currency the rate server has, with its name. Metals and crypto are left out.
pub const CURRENCIES: [(&str, &str); 158] = [
    ("AED", "United Arab Emirates dirham"),
    ("AFN", "Afghan afghani"),
    ("ALL", "Albanian lek"),
    ("AMD", "Armenian dram"),
    ("AOA", "Angolan kwanza"),
    ("ARS", "Argentine peso"),
    ("AUD", "Australian dollar"),
    ("AWG", "Aruban florin"),
    ("AZN", "Azerbaijani manat"),
    ("BAM", "Bosnia-Herzegovina mark"),
    ("BBD", "Barbadian dollar"),
    ("BDT", "Bangladeshi taka"),
    ("BHD", "Bahraini dinar"),
    ("BIF", "Burundian franc"),
    ("BMD", "Bermudian dollar"),
    ("BND", "Brunei dollar"),
    ("BOB", "Bolivian boliviano"),
    ("BRL", "Brazilian real"),
    ("BSD", "Bahamian dollar"),
    ("BTN", "Bhutanese ngultrum"),
    ("BWP", "Botswana pula"),
    ("BYN", "Belarusian ruble"),
    ("BZD", "Belize dollar"),
    ("CAD", "Canadian dollar"),
    ("CDF", "Congolese franc"),
    ("CHF", "Swiss franc"),
    ("CLP", "Chilean peso"),
    ("CNH", "Chinese yuan (offshore)"),
    ("CNY", "Chinese yuan"),
    ("COP", "Colombian peso"),
    ("CRC", "Costa Rican colon"),
    ("CUP", "Cuban peso"),
    ("CVE", "Cape Verdean escudo"),
    ("CZK", "Czech koruna"),
    ("DJF", "Djiboutian franc"),
    ("DKK", "Danish krone"),
    ("DOP", "Dominican peso"),
    ("DZD", "Algerian dinar"),
    ("EGP", "Egyptian pound"),
    ("ERN", "Eritrean nakfa"),
    ("ETB", "Ethiopian birr"),
    ("EUR", "Euro"),
    ("FJD", "Fijian dollar"),
    ("FKP", "Falkland pound"),
    ("GBP", "British pound"),
    ("GEL", "Georgian lari"),
    ("GGP", "Guernsey pound"),
    ("GHS", "Ghanaian cedi"),
    ("GIP", "Gibraltar pound"),
    ("GMD", "Gambian dalasi"),
    ("GNF", "Guinean franc"),
    ("GTQ", "Guatemalan quetzal"),
    ("GYD", "Guyanese dollar"),
    ("HKD", "Hong Kong dollar"),
    ("HNL", "Honduran lempira"),
    ("HTG", "Haitian gourde"),
    ("HUF", "Hungarian forint"),
    ("IDR", "Indonesian rupiah"),
    ("ILS", "Israeli shekel"),
    ("IMP", "Isle of Man pound"),
    ("INR", "Indian rupee"),
    ("IQD", "Iraqi dinar"),
    ("IRR", "Iranian rial"),
    ("ISK", "Icelandic krona"),
    ("JEP", "Jersey pound"),
    ("JMD", "Jamaican dollar"),
    ("JOD", "Jordanian dinar"),
    ("JPY", "Japanese yen"),
    ("KES", "Kenyan shilling"),
    ("KGS", "Kyrgyzstani som"),
    ("KHR", "Cambodian riel"),
    ("KMF", "Comorian franc"),
    ("KPW", "North Korean won"),
    ("KRW", "South Korean won"),
    ("KWD", "Kuwaiti dinar"),
    ("KYD", "Cayman Islands dollar"),
    ("KZT", "Kazakhstani tenge"),
    ("LAK", "Lao kip"),
    ("LBP", "Lebanese pound"),
    ("LKR", "Sri Lankan rupee"),
    ("LRD", "Liberian dollar"),
    ("LSL", "Lesotho loti"),
    ("LYD", "Libyan dinar"),
    ("MAD", "Moroccan dirham"),
    ("MDL", "Moldovan leu"),
    ("MGA", "Malagasy ariary"),
    ("MKD", "Macedonian denar"),
    ("MMK", "Myanmar kyat"),
    ("MNT", "Mongolian togrog"),
    ("MOP", "Macanese pataca"),
    ("MRU", "Mauritanian ouguiya"),
    ("MUR", "Mauritian rupee"),
    ("MVR", "Maldivian rufiyaa"),
    ("MWK", "Malawian kwacha"),
    ("MXN", "Mexican peso"),
    ("MYR", "Malaysian ringgit"),
    ("MZN", "Mozambican metical"),
    ("NAD", "Namibian dollar"),
    ("NGN", "Nigerian naira"),
    ("NIO", "Nicaraguan cordoba"),
    ("NOK", "Norwegian krone"),
    ("NPR", "Nepalese rupee"),
    ("NZD", "New Zealand dollar"),
    ("OMR", "Omani rial"),
    ("PAB", "Panamanian balboa"),
    ("PEN", "Peruvian sol"),
    ("PGK", "Papua New Guinean kina"),
    ("PHP", "Philippine peso"),
    ("PKR", "Pakistani rupee"),
    ("PLN", "Polish zloty"),
    ("PYG", "Paraguayan guarani"),
    ("QAR", "Qatari riyal"),
    ("RON", "Romanian leu"),
    ("RSD", "Serbian dinar"),
    ("RUB", "Russian ruble"),
    ("RWF", "Rwandan franc"),
    ("SAR", "Saudi riyal"),
    ("SBD", "Solomon Islands dollar"),
    ("SCR", "Seychellois rupee"),
    ("SDG", "Sudanese pound"),
    ("SEK", "Swedish krona"),
    ("SGD", "Singapore dollar"),
    ("SHP", "Saint Helena pound"),
    ("SLE", "Sierra Leonean leone"),
    ("SOS", "Somali shilling"),
    ("SRD", "Surinamese dollar"),
    ("SSP", "South Sudanese pound"),
    ("STN", "Sao Tome dobra"),
    ("SVC", "Salvadoran colon"),
    ("SYP", "Syrian pound"),
    ("SZL", "Swazi lilangeni"),
    ("THB", "Thai baht"),
    ("TJS", "Tajikistani somoni"),
    ("TMT", "Turkmenistani manat"),
    ("TND", "Tunisian dinar"),
    ("TOP", "Tongan paanga"),
    ("TRY", "Turkish lira"),
    ("TTD", "Trinidad and Tobago dollar"),
    ("TWD", "New Taiwan dollar"),
    ("TZS", "Tanzanian shilling"),
    ("UAH", "Ukrainian hryvnia"),
    ("UGX", "Ugandan shilling"),
    ("USD", "US dollar"),
    ("UYU", "Uruguayan peso"),
    ("UZS", "Uzbekistani som"),
    ("VES", "Venezuelan bolivar"),
    ("VND", "Vietnamese dong"),
    ("VUV", "Vanuatu vatu"),
    ("WST", "Samoan tala"),
    ("XAF", "Central African CFA franc"),
    ("XCD", "East Caribbean dollar"),
    ("XCG", "Caribbean guilder"),
    ("XOF", "West African CFA franc"),
    ("XPF", "CFP franc"),
    ("YER", "Yemeni rial"),
    ("ZAR", "South African rand"),
    ("ZMW", "Zambian kwacha"),
    ("ZWG", "Zimbabwe gold"),
];

/// The sign written before an amount; the code where the currency has no short sign here.
fn sign(code: &str) -> &str {
    const SIGNS: [(&str, &str); 19] = [
        ("IDR", "Rp"), ("USD", "$"), ("EUR", "€"), ("GBP", "£"), ("JPY", "¥"), ("SGD", "S$"), ("MYR", "RM"), ("AUD", "A$"), ("CNY", "CN¥"), ("THB", "฿"),
        ("INR", "₹"), ("HKD", "HK$"), ("PHP", "₱"), ("VND", "₫"), ("KRW", "₩"), ("CHF", "CHF"), ("CAD", "C$"), ("AED", "AED"), ("SAR", "SAR"),
    ];
    SIGNS.iter().find(|s| s.0 == code).map_or(code, |s| s.1)
}

/// How many decimals an amount of this currency is counted in (ISO 4217; the rupiah as it is
/// used, without).
pub fn decimals(code: &str) -> usize {
    match code {
        "BIF" | "CLP" | "DJF" | "GNF" | "IDR" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        _ => 2,
    }
}

/// The country whose flag stands for a currency; shared currencies of Africa and the
/// Caribbean have none.
pub fn country(code: &str) -> Option<&str> {
    match code {
        "CNH" => Some("CN"),
        _ if code.starts_with('X') => None,
        _ => code.get(..2),
    }
}

/// The currency of a country, by its two letters.
pub fn of_country(country_code: &str) -> Option<&'static str> {
    const EURO: [&str; 20] = ["AT", "BE", "CY", "DE", "EE", "ES", "FI", "FR", "GR", "HR", "IE", "IT", "LT", "LU", "LV", "MT", "NL", "PT", "SI", "SK"];
    let cc = country_code.to_ascii_uppercase();
    if EURO.contains(&cc.as_str()) {
        return Some("EUR");
    }
    CURRENCIES.iter().map(|c| c.0).find(|c| country(c) == Some(cc.as_str()))
}

/// This computer's currency, from the region it is set to. Nothing is asked of any server
/// and no location is read.
pub fn local() -> Option<&'static str> {
    static FOUND: std::sync::OnceLock<Option<&str>> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| region().as_deref().and_then(of_country))
}

#[cfg(windows)]
fn region() -> Option<String> {
    extern "system" {
        fn GetUserDefaultGeoName(name: *mut u16, len: i32) -> i32;
    }
    let mut name = [0u16; 8];
    // SAFETY: Windows writes at most `len` characters into the buffer.
    let n = unsafe { GetUserDefaultGeoName(name.as_mut_ptr(), name.len() as i32) };
    (n > 1).then(|| String::from_utf16_lossy(&name[..n as usize - 1]))
}

/// From a name like `id_ID.UTF-8`.
#[cfg(not(windows))]
fn region() -> Option<String> {
    let lang = std::env::var("LC_MONETARY").or_else(|_| std::env::var("LANG")).ok()?;
    lang.split(['.', '@']).next()?.split('_').nth(1).map(String::from)
}

/// A rate as a person reads it: four decimals, or four figures when it is very small.
pub fn rate_text(rate: f64) -> String {
    let places = if rate >= 1.0 || rate <= 0.0 { 4 } else { (3 - rate.log10().floor() as i32).clamp(4, 12) as usize };
    format!("{rate:.places$}")
}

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
        "GBC" | "GBX" | "GBp" => ("GBP", 100.0),
        other => (other, 1.0),
    }
}

/// Set once a frame on the drawing thread. `rate`: one unit of `from` in `to`.
pub fn set(now: Option<(&str, &str, f64)>) {
    let now = now.filter(|(from, to, rate)| from != to && *rate > 0.0 && rate.is_finite());
    NOW.with(|n| *n.borrow_mut() = now.map(|(f, t, r)| (f.to_string(), t.to_string(), r)));
}

/// An amount of `to`, with as many decimals as the currency is counted in.
fn written(v: f64, to: &str) -> String {
    let places = decimals(to);
    let number = format!("{:.places$}", v.abs());
    let (whole, part) = number.split_once('.').unwrap_or((&number, ""));
    let mut text = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(c);
    }
    if !part.is_empty() {
        text.push('.');
        text.push_str(part);
    }
    let minus = if v < 0.0 && text.bytes().any(|b| b.is_ascii_digit() && b != b'0') { "-" } else { "" };
    format!("{minus}{} {text}", sign(to))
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
        // 100 US cents are 1 US dollar, with nothing asked of the network.
        let (rate, _) = fetch("USC", "USD").unwrap();
        assert_eq!(100.0 * rate, 1.0);
        set(Some(("USC", "USD", rate)));
        assert_eq!(also(250.0, "USC").as_deref(), Some("≈ $ 2.50"));
    }

    #[test]
    fn writes_each_currency_with_its_own_decimals() {
        assert_eq!(written(1234567.4, "VND"), "₫ 1,234,567");
        assert_eq!(written(-0.4, "CLP"), "CLP 0");
        assert_eq!(written(12.3456, "KWD"), "KWD 12.346");
        assert_eq!(written(1234.5, "NGN"), "NGN 1,234.50");
        assert_eq!(rate_text(16000.0), "16000.0000");
        assert_eq!(rate_text(0.0000612345), "0.00006123");
        assert_eq!((of_country("ID"), of_country("de"), of_country("US"), of_country("ZZ")), (Some("IDR"), Some("EUR"), Some("USD"), None));
        assert!(CURRENCIES.windows(2).all(|w| w[0].0 < w[1].0), "in order, none twice");
    }
}
