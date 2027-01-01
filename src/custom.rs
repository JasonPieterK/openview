//! User-made indicators written as formulas over price series. The language only
//! computes numbers: no loops, files or code.

use crate::core::Bar;
use crate::indicators::math::{self, S};
use crate::indicators::{Output, Plot, Style};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub name: String,
    pub formula: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Custom {
    pub name: String,
    /// Drawn on the price chart, or in its own pane.
    pub overlay: bool,
    #[serde(default)]
    pub lines: Vec<Line>,
    /// A TradingView Pine Script instead of formulas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pine: Option<String>,
}

pub const HELP: &str = "Series: open high low close volume hl2 hlc3. Numbers. + - * / and > < >= <= (give 1 or 0). \
Functions: sma(x,n) ema(x,n) rma(x,n) wma(x,n) stdev(x,n) sum(x,n) highest(x,n) lowest(x,n) shift(x,n) change(x,n) rsi(x,n) abs(x) sqrt(x) log(x) min(a,b) max(a,b). \
Example: ema(close,9) - ema(close,21)";

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
    bars: &'a [Bar],
    depth: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.space();
        let hit = self.text.get(self.at) == Some(&c);
        self.at += usize::from(hit);
        hit
    }
    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(format!("expected '{}' at position {}", c as char, self.at))
        }
    }
    fn compare(&mut self) -> Result<S, String> {
        let a = self.add()?;
        let (less, more) = (self.eat(b'<'), self.eat(b'>'));
        if !less && !more {
            return Ok(a);
        }
        let or_equal = self.eat(b'=');
        let b = self.add()?;
        Ok(math::zip(&a, &b, move |x, y| {
            if !x.is_finite() || !y.is_finite() {
                f64::NAN
            } else {
                f64::from(u8::from(if less { x < y || (or_equal && x == y) } else { x > y || (or_equal && x == y) }))
            }
        }))
    }
    fn add(&mut self) -> Result<S, String> {
        let mut a = self.mul()?;
        loop {
            if self.eat(b'+') {
                a = math::add(&a, &self.mul()?);
            } else if self.eat(b'-') {
                a = math::sub(&a, &self.mul()?);
            } else {
                return Ok(a);
            }
        }
    }
    fn mul(&mut self) -> Result<S, String> {
        let mut a = self.atom()?;
        loop {
            if self.eat(b'*') {
                a = math::zip(&a, &self.atom()?, |x, y| x * y);
            } else if self.eat(b'/') {
                a = math::div(&a, &self.atom()?);
            } else {
                return Ok(a);
            }
        }
    }
    fn atom(&mut self) -> Result<S, String> {
        self.depth += 1;
        if self.depth > 40 {
            return Err("formula is nested too deeply".into());
        }
        let out = self.atom_inner();
        self.depth -= 1;
        out
    }
    fn atom_inner(&mut self) -> Result<S, String> {
        let n = self.bars.len();
        if self.eat(b'-') {
            return Ok(math::map(&self.atom()?, |v| -v));
        }
        if self.eat(b'(') {
            let v = self.compare()?;
            self.expect(b')')?;
            return Ok(v);
        }
        self.space();
        let start = self.at;
        while self.text.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'.' || *c == b'_') {
            self.at += 1;
        }
        let word = std::str::from_utf8(&self.text[start..self.at]).unwrap_or("").to_ascii_lowercase();
        if word.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
            return word.parse::<f64>().map(|v| vec![v; n]).map_err(|_| format!("bad number '{word}'"));
        }
        let series: Option<fn(&Bar) -> f64> = match word.as_str() {
            "open" => Some(|b| b.o),
            "high" => Some(|b| b.h),
            "low" => Some(|b| b.l),
            "close" => Some(|b| b.c),
            "volume" => Some(|b| b.v),
            "hl2" => Some(|b| (b.h + b.l) / 2.0),
            "hlc3" => Some(|b| (b.h + b.l + b.c) / 3.0),
            _ => None,
        };
        if let Some(f) = series {
            return Ok(self.bars.iter().map(f).collect());
        }
        self.expect(b'(').map_err(|_| format!("unknown name '{word}'"))?;
        let x = self.compare()?;
        let out = match word.as_str() {
            "abs" => math::map(&x, f64::abs),
            "sqrt" => math::map(&x, f64::sqrt),
            "log" => math::map(&x, f64::ln),
            "min" | "max" => {
                self.expect(b',')?;
                let y = self.compare()?;
                let small = word == "min";
                math::zip(&x, &y, move |a, b| if small { a.min(b) } else { a.max(b) })
            }
            "sma" | "ema" | "rma" | "wma" | "stdev" | "sum" | "highest" | "lowest" | "shift" | "change" | "rsi" => {
                self.expect(b',')?;
                let len = self.compare()?.first().copied().unwrap_or(1.0);
                if !(1.0..=5000.0).contains(&len) {
                    return Err(format!("length of {word} must be 1 to 5000"));
                }
                let len = len as usize;
                // Start the window at the first value, so warm-ups can be nested.
                let first = x.iter().position(|v| v.is_finite()).unwrap_or(x.len());
                let tail = &x[first..];
                let f = match word.as_str() {
                    "sma" => math::sma,
                    "ema" => math::ema,
                    "rma" => math::rma,
                    "wma" => math::wma,
                    "stdev" => math::stdev,
                    "sum" => math::sum,
                    "highest" => math::highest,
                    "lowest" => math::lowest,
                    "shift" => math::shift,
                    "change" => math::change,
                    _ => math::rsi,
                };
                let mut v = vec![f64::NAN; first];
                if !tail.is_empty() {
                    v.extend(f(tail, len));
                }
                v
            }
            _ => return Err(format!("unknown function '{word}'")),
        };
        self.expect(b')')?;
        Ok(out)
    }
}

pub fn eval(formula: &str, bars: &[Bar]) -> Result<S, String> {
    if formula.len() > 500 {
        return Err("formula is longer than 500 characters".into());
    }
    let mut p = Parser { text: formula.as_bytes(), at: 0, bars, depth: 0 };
    let v = p.compare()?;
    p.space();
    if p.at != formula.len() {
        return Err(format!("unexpected text at position {}", p.at));
    }
    Ok(v)
}

impl Custom {
    pub fn check(&self) -> Result<(), String> {
        self.check_with(&Vec::new())
    }
    pub fn check_with(&self, libs: &crate::pine::Libraries) -> Result<(), String> {
        if self.name.trim().is_empty() || self.name.len() > 40 {
            return Err("name must be 1 to 40 characters".into());
        }
        if let Some(source) = &self.pine {
            return crate::pine::check(source, libs).map(|_| ());
        }
        if self.lines.is_empty() || self.lines.len() > 6 {
            return Err("give 1 to 6 lines".into());
        }
        let probe = crate::core::synthetic(3, 60, 600, 100.0, 1);
        for l in &self.lines {
            eval(&l.formula, &probe).map_err(|e| format!("{}: {e}", l.name))?;
        }
        Ok(())
    }
    pub fn run(&self, params: &[f64], bars: &[Bar], libs: &crate::pine::Libraries) -> Output {
        if let Some(source) = &self.pine {
            return crate::pine::run(source, params, bars, libs).map(|r| r.1).unwrap_or_default();
        }
        let plots = self
            .lines
            .iter()
            .map(|l| {
                let values = eval(&l.formula, bars).unwrap_or_else(|_| vec![f64::NAN; bars.len()]);
                Plot { name: "custom", values, style: Style::Line }
            })
            .collect();
        Output { plots, ..Default::default() }
    }
}

/// The saved scripts that others can import.
pub fn libraries(customs: &[Custom]) -> crate::pine::Libraries {
    customs.iter().filter_map(|c| c.pine.as_ref().filter(|p| crate::pine::is_library(p)).map(|p| (c.name.clone(), p.clone()))).collect()
}

/// Name, "on the price chart" and result of any study, built in or custom.
pub fn info<'a>(customs: &'a [Custom], id: &str) -> Option<(&'a str, bool)> {
    match id.strip_prefix("custom:") {
        Some(name) => customs.iter().find(|c| c.name == name).map(|c| (c.name.as_str(), c.overlay)),
        None => crate::indicators::by_id(id).map(|i| (i.name, i.overlay)),
    }
}

pub fn run(customs: &[Custom], id: &str, params: &[f64], bars: &[Bar]) -> Output {
    match id.strip_prefix("custom:") {
        Some(name) => customs.iter().find(|c| c.name == name).map(|c| c.run(params, bars, &libraries(customs))).unwrap_or_default(),
        None => crate::indicators::by_id(id).map(|i| i.run(bars, params)).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_compute_and_reject() {
        let b: Vec<Bar> = (1..=6).map(|i| Bar { t: i, o: 0.0, h: i as f64 + 1.0, l: i as f64 - 1.0, c: i as f64, v: 1.0 }).collect();
        assert_eq!(eval("sma(close, 3)", &b).unwrap()[5], 5.0);
        assert_eq!(eval("(high - low) * 2", &b).unwrap()[0], 4.0);
        assert_eq!(eval("close > 3", &b).unwrap(), [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        assert_eq!(eval("sma(sma(close,2),2)", &b).unwrap()[5], 5.0);
        for bad in ["system('x')", "close +", "sma(close, 0)", "close close", &"(".repeat(100)] {
            assert!(eval(bad, &b).is_err(), "{bad}");
        }
    }
}
