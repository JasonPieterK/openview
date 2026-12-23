//! TradingView Pine Script indicators, run by the `pine-lang` interpreter (versions 4 and 5).
//! Plots, shapes and horizontal lines are drawn; drawings (lines, boxes, labels), fills,
//! imported libraries, other symbols and strategies are not.

use crate::core::Bar;
use crate::indicators::{Output, Plot, Style};
use pine_lang::builtins::DefaultPineOutput;
use pine_lang::core::{Data, InputOutput, InputValue, LineOutput, MetadataOutput, PlotOutput};
use pine_lang::ScriptBuilder;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What a script says about itself.
#[derive(Debug, Default, Clone)]
pub struct Meta {
    pub title: String,
    pub overlay: bool,
    /// Numeric inputs in the order declared: name and default.
    pub inputs: Vec<(String, f64)>,
}

/// Plot names live as long as the app; there are only as many as the scripts declare.
fn keep(name: &str) -> &'static str {
    static NAMES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let Ok(mut names) = NAMES.lock() else { return "plot" };
    let names = names.get_or_insert_default();
    if let Some(n) = names.get(name) {
        return n;
    }
    if names.len() >= 500 {
        return "plot";
    }
    let n: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.insert(n);
    n
}

fn numeric(v: &InputValue) -> Option<f64> {
    match v {
        InputValue::Int(n) => Some(*n as f64),
        InputValue::Float(n) => Some(*n),
        _ => None,
    }
}

fn replay(source: &str, bars: &[Bar], inputs: HashMap<String, InputValue>) -> Result<Vec<DefaultPineOutput>, String> {
    let bars: Vec<pine_lang::core::Bar> = bars
        .iter()
        .enumerate()
        .map(|(i, b)| pine_lang::core::Bar {
            open: b.o,
            high: b.h,
            low: b.l,
            close: b.c,
            volume: b.v,
            index: i as u64,
            time: b.t * 1000,
            is_first: i == 0,
            is_last: i + 1 == bars.len(),
            ..Default::default()
        })
        .collect();
    let script = ScriptBuilder::<DefaultPineOutput>::with_code(source).with_data(Data::new(bars)).with_inputs(inputs).compile().map_err(|e| e.to_string())?;
    Ok(script.run().map_err(|e| e.to_string())?.outputs)
}

/// Run a pasted script over `bars`. `params` replace its numeric inputs, in order.
pub fn run(source: &str, params: &[f64], bars: &[Bar]) -> Result<(Meta, Output), String> {
    // While only the forming candle moves, a script runs at most twice a second.
    static LAST: Mutex<Option<HashMap<u64, (Instant, Meta, Output)>>> = Mutex::new(None);
    let key = {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let ends = bars.first().zip(bars.last()).map(|(a, b)| (a.t, a.c.to_bits(), b.t, b.o.to_bits()));
        (source, params.iter().map(|p| p.to_bits()).collect::<Vec<_>>(), bars.len(), ends).hash(&mut h);
        h.finish()
    };
    if let Ok(mut last) = LAST.lock() {
        if let Some((at, meta, out)) = last.get_or_insert_default().get(&key) {
            if at.elapsed() < Duration::from_millis(500) {
                return Ok((meta.clone(), out.clone()));
            }
        }
    }
    // A fault inside the interpreter must not take the app down.
    let got = std::panic::catch_unwind(|| run_inner(source, params, bars)).unwrap_or_else(|_| Err("this script uses something OpenView cannot run yet".into()));
    if let (Ok((meta, out)), Ok(mut last)) = (&got, LAST.lock()) {
        let last = last.get_or_insert_default();
        if last.len() >= 64 {
            last.clear();
        }
        last.insert(key, (Instant::now(), meta.clone(), out.clone()));
    }
    got
}

fn run_inner(source: &str, params: &[f64], bars: &[Bar]) -> Result<(Meta, Output), String> {
    if source.len() > 40_000 {
        return Err("the script is longer than 40.000 characters".into());
    }
    if bars.is_empty() {
        return Ok(Default::default());
    }
    let mut outputs = replay(source, bars, HashMap::new())?;
    let declared = |o: &[DefaultPineOutput]| o.last().map(|l| l.inputs().to_vec()).unwrap_or_default();
    let inputs = declared(&outputs);
    let numbers: Vec<_> = inputs.iter().filter(|i| numeric(&i.default).is_some()).collect();
    let changed: HashMap<String, InputValue> = numbers
        .iter()
        .zip(params)
        .filter(|(i, p)| numeric(&i.default) != Some(**p))
        .map(|(i, &p)| (i.title.clone(), if matches!(i.default, InputValue::Int(_)) { InputValue::Int(p.round() as i64) } else { InputValue::Float(p) }))
        .collect();
    if !changed.is_empty() {
        outputs = replay(source, bars, changed)?;
    }
    let Some(last) = outputs.last() else { return Ok(Default::default()) };
    let declaration = last.indicator();
    let meta = Meta {
        title: declaration.map(|d| if d.shorttitle.is_empty() { d.title.clone() } else { d.shorttitle.clone() }).unwrap_or_default(),
        overlay: declaration.is_some_and(|d| d.overlay),
        inputs: numbers.iter().map(|i| (i.title.clone(), numeric(&i.default).unwrap_or(0.0))).collect(),
    };
    let n = bars.len();
    let mut out = Output::default();
    // Plots keep their place from bar to bar, so the position names them.
    for (k, first) in last.plots().iter().enumerate().take(12) {
        let values = outputs.iter().map(|o| o.plots().get(k).map_or(f64::NAN, |p| p.series)).collect();
        let style = if first.style.contains("histogram") || first.style.contains("columns") {
            Style::Histogram
        } else if first.style.contains("circles") || first.style.contains("cross") {
            Style::Marks
        } else {
            Style::Line
        };
        let name = if first.title.is_empty() { format!("Plot {}", k + 1) } else { first.title.clone() };
        out.plots.push(Plot { name: keep(&name), values, style });
    }
    let shapes = outputs.iter().map(|o| o.plotshapes().len()).max().unwrap_or(0).min(8);
    for k in 0..shapes {
        let mut values = vec![f64::NAN; n];
        let mut title = String::new();
        for (i, o) in outputs.iter().enumerate().take(n) {
            let Some(s) = o.plotshapes().get(k) else { continue };
            title.clone_from(&s.title);
            if s.series.is_finite() && s.series != 0.0 {
                values[i] = match s.location.as_str() {
                    "abovebar" => bars[i].h,
                    "absolute" => s.series,
                    _ => bars[i].l,
                };
            }
        }
        let name = if title.is_empty() { format!("Shape {}", k + 1) } else { title };
        out.plots.push(Plot { name: keep(&name), values, style: Style::Marks });
    }
    // A level can be listed once per bar, so each value counts once.
    for line in (0..bars.len() * 8).filter_map(|id| last.get_line(id)) {
        if line.y1 == line.y2 && line.x1 == 0.0 && line.x2 == 0.0 && !out.levels.contains(&line.y1) && out.levels.len() < 12 {
            out.levels.push(line.y1);
        }
    }
    Ok((meta, out))
}

/// Check a script before it is saved, and read what it declares.
pub fn check(source: &str) -> Result<Meta, String> {
    let bars = crate::core::synthetic(300, 3600, 1_700_000_000, 100.0, 1);
    let (meta, out) = run(source, &[], &bars)?;
    if out.plots.is_empty() && out.levels.is_empty() {
        return Err("the script plots nothing OpenView can draw (plot, plotshape or hline)".into());
    }
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMA: &str = "//@version=5\nindicator(\"My EMA\", overlay=true)\nlen = input.int(10, \"Length\")\nplot(ta.ema(close, len), \"EMA\")\n";

    #[test]
    fn a_pasted_script_plots_like_ours() {
        let bars = crate::core::synthetic(120, 60, 7200, 100.0, 3);
        let (meta, out) = run(EMA, &[], &bars).unwrap();
        assert_eq!((meta.title.as_str(), meta.overlay), ("My EMA", true));
        assert_eq!(meta.inputs, [("Length".to_string(), 10.0)]);
        let ours = crate::indicators::by_id("ema").unwrap().run(&bars, &[10.0]).plots[0].values[119];
        assert!((out.plots[0].values[119] - ours).abs() < 0.05, "{} {ours}", out.plots[0].values[119]);
        let (_, longer) = run(EMA, &[50.0], &bars).unwrap();
        assert!(longer.plots[0].values[119] != out.plots[0].values[119]);
    }

    #[test]
    fn levels_shapes_and_mistakes() {
        let script = "//@version=5\nindicator(\"RSI\")\nr = ta.rsi(close, 14)\nplot(r)\nhline(70)\nhline(30)\nplotshape(ta.crossover(r, 50), title=\"Up\")\n";
        let (meta, out) = run(script, &[], &crate::core::synthetic(200, 60, 12000, 100.0, 4)).unwrap();
        assert!(!meta.overlay);
        assert_eq!(out.levels, [70.0, 30.0]);
        assert_eq!(out.plots.len(), 2);
        assert!(check("//@version=5\nindicator(\"x\")\nplot(nothing_here)\n").is_err());
        assert!(check("this is not pine (").is_err());
    }
}
