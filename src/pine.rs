//! TradingView Pine Script indicators, run by the `pine-lang` interpreter (versions 4 to 6).
//! Drawn: plots and their colours, shapes, horizontal lines, fills, backgrounds, candle
//! colours, lines, boxes and labels. Strategies show a backtest of their trades and never
//! place an order. Other timeframes are built from the candles on the chart; other symbols
//! are not available. Imports resolve to libraries the person has pasted and saved.

use crate::core::Bar;
use crate::indicators::{Art, Output, Plot, Rgba, Style};
use pine_lang::builtins::DefaultPineOutput;
use pine_lang::core::{
    BoxOutput, Color, Data, DataProvider, Extend, GlobalOutput, InputOutput, InputValue, LabelOutput, LibraryLoader, LineOutput,
    MetadataOutput, PlotOutput, ProviderError, SymInfo, Timeframe, TimeframeUnit, XLoc, YLoc, FillOutput,
};
use pine_lang::{Script, ScriptBuilder};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Saved library scripts: name and source.
pub type Libraries = Vec<(String, String)>;

/// What a script says about itself.
#[derive(Debug, Default, Clone)]
pub struct Meta {
    pub title: String,
    pub overlay: bool,
    /// Numeric inputs in the order declared: name and default.
    pub inputs: Vec<(String, f64)>,
}

/// A script that only holds functions for other scripts to import.
pub fn is_library(source: &str) -> bool {
    source.lines().any(|l| l.trim_start().starts_with("library("))
}

/// Finds `import someone/Name/1` among the saved libraries, by its name.
struct Saved(Libraries);

impl LibraryLoader for Saved {
    fn load_library(&self, path: &str) -> Result<String, String> {
        let wanted = path.split('/').nth(1).unwrap_or(path);
        self.0
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
            .map(|(_, source)| source.clone())
            .ok_or_else(|| format!("paste the library \"{wanted}\" and save it under that name first"))
    }
}

/// Answers `request.security` for this symbol by joining the chart's candles.
struct Joined(Vec<pine_lang::core::Bar>);

impl DataProvider for Joined {
    fn request(&self, symbol: &str, timeframe: Timeframe) -> Result<Data, ProviderError> {
        if !symbol.is_empty() && symbol != "CHART" {
            return Err(ProviderError::from(format!("{symbol} is not the chart's symbol")));
        }
        let unit = match timeframe.unit {
            TimeframeUnit::Seconds => 1,
            TimeframeUnit::Minutes => 60,
            TimeframeUnit::Daily => 86_400,
            TimeframeUnit::Weekly => 7 * 86_400,
            TimeframeUnit::Monthly => 30 * 86_400,
            TimeframeUnit::Ticks => return Err(ProviderError::from("no tick data")),
        };
        let span = i64::from(timeframe.multiplier.max(1)) * unit * 1000;
        let mut out: Vec<pine_lang::core::Bar> = Vec::new();
        for b in &self.0 {
            let start = b.time.div_euclid(span) * span;
            match out.last_mut().filter(|l| l.time == start) {
                Some(l) => {
                    l.high = l.high.max(b.high);
                    l.low = l.low.min(b.low);
                    l.close = b.close;
                    l.volume += b.volume;
                }
                None => out.push(pine_lang::core::Bar { time: start, index: out.len() as u64, ..b.clone() }),
            }
        }
        Ok(Data::new(out))
    }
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

/// Pine counts transparency from 0 (solid) to 100 (invisible).
fn rgba(c: &Color) -> Rgba {
    [c.r, c.g, c.b, (f32::from(100 - c.t.min(100)) * 2.55).round() as u8]
}

fn bars_for(bars: &[Bar]) -> Vec<pine_lang::core::Bar> {
    bars.iter()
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
        .collect()
}

fn compile(source: &str, bars: &[pine_lang::core::Bar], inputs: HashMap<String, InputValue>, libs: &Libraries) -> Result<Script<DefaultPineOutput>, String> {
    let step = bars.windows(2).map(|w| w[1].time - w[0].time).filter(|d| *d > 0).min().unwrap_or(60_000) / 1000;
    let timeframe = if step >= 86_400 {
        Timeframe { multiplier: (step / 86_400) as u32, unit: TimeframeUnit::Daily }
    } else {
        Timeframe { multiplier: (step / 60).max(1) as u32, unit: TimeframeUnit::Minutes }
    };
    let mut data = Data::new(bars.to_vec());
    data.syminfo = SymInfo { ticker: "CHART".into(), tickerid: "CHART".into(), mintick: 0.01, ..SymInfo::default() };
    ScriptBuilder::<DefaultPineOutput>::with_code(source)
        .with_data(data)
        .with_timeframe(timeframe)
        .with_inputs(inputs)
        .with_library_loader(Box::new(Saved(libs.clone())))
        .with_request_provider(Box::new(Joined(bars.to_vec())))
        .compile()
        .map_err(|e| e.to_string())
}

/// Run a pasted script over `bars`. `params` replace its numeric inputs, in order.
pub fn run(source: &str, params: &[f64], bars: &[Bar], libs: &Libraries) -> Result<(Meta, Output), String> {
    // While only the forming candle moves, a script runs at most twice a second.
    static LAST: Mutex<Option<HashMap<u64, (Instant, Meta, Output)>>> = Mutex::new(None);
    let key = {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let ends = bars.first().zip(bars.last()).map(|(a, b)| (a.t, a.c.to_bits(), b.t, b.o.to_bits()));
        (source, libs, params.iter().map(|p| p.to_bits()).collect::<Vec<_>>(), bars.len(), ends).hash(&mut h);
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
    let got = std::panic::catch_unwind(|| run_inner(source, params, bars, libs)).unwrap_or_else(|_| Err("this script uses something OpenView cannot run yet".into()));
    if let (Ok((meta, out)), Ok(mut last)) = (&got, LAST.lock()) {
        let last = last.get_or_insert_default();
        if last.len() >= 64 {
            last.clear();
        }
        last.insert(key, (Instant::now(), meta.clone(), out.clone()));
    }
    got
}

/// What each bar gave, and the drawings that stand at the end.
struct Replay {
    each: Vec<Bar1>,
    last: DefaultPineOutput,
    trades: Option<pine_lang::Backtest>,
}

/// The part of one bar's output that is not carried to the next.
struct Bar1 {
    plots: Vec<(f64, Option<Rgba>)>,
    shapes: Vec<f64>,
    fills: Vec<Option<Rgba>>,
    back: Option<Rgba>,
    candle: Option<Rgba>,
}

fn take(o: &DefaultPineOutput) -> Bar1 {
    let global = o.global_context();
    Bar1 {
        plots: o.plots().iter().map(|p| (p.series, p.color.as_ref().map(rgba))).collect(),
        shapes: o.plotshapes().iter().map(|s| s.series).collect(),
        fills: o.fills().iter().map(|f| f.color.as_ref().map(rgba)).collect(),
        back: global.bgcolor.as_ref().map(rgba),
        candle: global.barcolor.as_ref().map(rgba),
    }
}

fn replay(source: &str, bars: &[pine_lang::core::Bar], inputs: HashMap<String, InputValue>, libs: &Libraries) -> Result<Replay, String> {
    let mut script = compile(source, bars, inputs, libs)?;
    // A strategy needs the whole run for its backtest; others are read bar by bar.
    if source.lines().any(|l| l.trim_start().starts_with("strategy(")) {
        let run = script.run().map_err(|e| e.to_string())?;
        let each = run.outputs.iter().map(take).collect();
        let last = run.outputs.into_iter().last().unwrap_or_default();
        return Ok(Replay { each, last, trades: run.backtest });
    }
    let end = bars.last().cloned();
    let mut each = Vec::with_capacity(bars.len());
    let mut last = DefaultPineOutput::default();
    for bar in bars {
        last = script.execute(bar, end.as_ref()).map_err(|e| e.to_string())?;
        each.push(take(&last));
    }
    Ok(Replay { each, last, trades: None })
}

fn run_inner(source: &str, params: &[f64], bars: &[Bar], libs: &Libraries) -> Result<(Meta, Output), String> {
    if source.len() > 40_000 {
        return Err("the script is longer than 40.000 characters".into());
    }
    if bars.is_empty() {
        return Ok(Default::default());
    }
    let pine = bars_for(bars);
    let mut done = replay(source, &pine, HashMap::new(), libs)?;
    let inputs = done.last.inputs().to_vec();
    let numbers: Vec<_> = inputs.iter().filter(|i| numeric(&i.default).is_some()).collect();
    let changed: HashMap<String, InputValue> = numbers
        .iter()
        .zip(params)
        .filter(|(i, p)| numeric(&i.default) != Some(**p))
        .map(|(i, &p)| (i.title.clone(), if matches!(i.default, InputValue::Int(_)) { InputValue::Int(p.round() as i64) } else { InputValue::Float(p) }))
        .collect();
    if !changed.is_empty() {
        done = replay(source, &pine, changed, libs)?;
    }
    let Replay { each, last, trades } = done;
    let declaration = last.indicator();
    let meta = Meta {
        title: declaration.map(|d| if d.shorttitle.is_empty() { d.title.clone() } else { d.shorttitle.clone() }).unwrap_or_default(),
        // A strategy marks its trades on the price chart.
        overlay: declaration.is_some_and(|d| d.overlay) || trades.is_some(),
        inputs: numbers.iter().map(|i| (i.title.clone(), numeric(&i.default).unwrap_or(0.0))).collect(),
    };
    let n = bars.len();
    let mut out = Output::default();
    // Plots keep their place from bar to bar, so the position names them.
    for (k, first) in last.plots().iter().enumerate().take(12) {
        let values: Vec<f64> = each.iter().map(|b| b.plots.get(k).map_or(f64::NAN, |p| p.0)).collect();
        let style = if first.style.contains("histogram") || first.style.contains("columns") {
            Style::Histogram
        } else if first.style.contains("circles") || first.style.contains("cross") {
            Style::Marks
        } else {
            Style::Line
        };
        let colors: Vec<Option<Rgba>> = each.iter().map(|b| b.plots.get(k).and_then(|p| p.1)).collect();
        if colors.iter().any(Option::is_some) {
            out.art.push(Art::Tint { plot: out.plots.len(), colors });
        }
        let name = if first.title.is_empty() { format!("Plot {}", k + 1) } else { first.title.clone() };
        out.plots.push(Plot { name: keep(&name), values, style });
    }
    let shapes = each.iter().map(|b| b.shapes.len()).max().unwrap_or(0).min(8);
    for k in 0..shapes {
        let shown = last.plotshapes().get(k);
        let location = shown.map_or("belowbar", |s| s.location.as_str());
        let values = each
            .iter()
            .enumerate()
            .map(|(i, b)| match b.shapes.get(k) {
                Some(&v) if v.is_finite() && v != 0.0 => match location {
                    "abovebar" => bars[i].h,
                    "absolute" => v,
                    _ => bars[i].l,
                },
                _ => f64::NAN,
            })
            .collect();
        let title = shown.map(|s| s.title.clone()).filter(|t| !t.is_empty());
        out.plots.push(Plot { name: keep(&title.unwrap_or_else(|| format!("Shape {}", k + 1))), values, style: Style::Marks });
    }
    // Horizontal lines and drawn lines share one numbering.
    let ids = 0..n * 8;
    let mut hlines: HashMap<usize, f64> = HashMap::new();
    let at = |x: f64, loc: XLoc| match loc {
        XLoc::BarIndex => x,
        XLoc::BarTime => bars.partition_point(|b| (b.t * 1000) < x as i64) as f64,
    };
    let mut lines = 0;
    for id in ids.clone() {
        let Some(l) = last.get_line(id) else { continue };
        let color = l.color.as_ref().map_or([41, 98, 255, 255], rgba);
        if l.y1 == l.y2 && l.x1 == 0.0 && l.x2 == 0.0 && l.extend == Extend::Both {
            hlines.insert(id, l.y1);
            if !out.levels.contains(&l.y1) && out.levels.len() < 12 {
                out.levels.push(l.y1);
            }
        } else if lines < 500 && l.y1.is_finite() && l.y2.is_finite() {
            lines += 1;
            out.art.push(Art::Line {
                a: (at(l.x1, l.xloc), l.y1),
                b: (at(l.x2, l.xloc), l.y2),
                color,
                width: l.width as f32,
                left: matches!(l.extend, Extend::Left | Extend::Both),
                right: matches!(l.extend, Extend::Right | Extend::Both),
                dash: 0,
            });
        }
    }
    for b in ids.clone().filter_map(|id| last.get_box(id)).take(500) {
        let loc = if b.xloc.contains("time") { XLoc::BarTime } else { XLoc::BarIndex };
        let ink = b.text_color.as_ref().map_or([150, 150, 150, 255], rgba);
        let right = if b.extend == "right" || b.extend == "both" { n as f64 + 50.0 } else { at(b.right, loc) };
        out.art.push(Art::Box { a: (at(b.left, loc), b.top), b: (right, b.bottom), fill: b.bgcolor.as_ref().map(rgba), border: b.border_color.as_ref().map(rgba), text: b.text.clone(), ink, halign: 0, size: 13.0 });
    }
    for l in ids.filter_map(|id| last.get_label(id)).take(500) {
        let x = at(l.x, l.xloc);
        let bar = bars.get((x.max(0.0) as usize).min(n - 1));
        let (y, side) = match l.yloc {
            YLoc::Abovebar => (bar.map_or(l.y, |b| b.h), 1),
            YLoc::Belowbar => (bar.map_or(l.y, |b| b.l), -1),
            YLoc::Price => {
                let style = format!("{:?}", l.style);
                (l.y, if style.contains("Down") { 1 } else if style.contains("Up") { -1 } else { 0 })
            }
        };
        let back = l.color.as_ref().map(rgba);
        let ink = l.textcolor.as_ref().map_or(if back.is_some() { [255, 255, 255, 255] } else { [150, 150, 150, 255] }, rgba);
        let text = if l.text.is_empty() { "•".into() } else { l.text.chars().take(60).collect() };
        out.art.push(Art::Text { at: (x, y), text, ink, back, side, size: 11.0 });
    }
    // A fill names two plots (numbered from a million) or two horizontal lines.
    let series = |id: usize| -> Option<Vec<f64>> {
        match id.checked_sub(1_000_000) {
            Some(k) => out.plots.get(k).map(|p| p.values.clone()),
            None => hlines.get(&id).map(|&v| vec![v; n]),
        }
    };
    let mut fills = Vec::new();
    for (k, f) in last.fills().iter().enumerate().take(8) {
        if let Some((a, b)) = f.id1.and_then(series).zip(f.id2.and_then(series)) {
            let colors = each.iter().map(|x| x.fills.get(k).copied().flatten().or(Some([41, 98, 255, 30]))).collect();
            fills.push(Art::Fill { a, b, colors });
        }
    }
    out.art.extend(fills);
    if each.iter().any(|b| b.back.is_some()) {
        out.art.push(Art::Back(each.iter().map(|b| b.back).collect()));
    }
    if each.iter().any(|b| b.candle.is_some()) {
        out.art.push(Art::Candles(each.iter().map(|b| b.candle).collect()));
    }
    if let Some(t) = trades {
        for trade in t.trades.iter().rev().take(200) {
            let long = trade.size > 0.0;
            let mut mark = |bar: u64, price: f64, buy: bool, text: String| {
                let back = Some(if buy { [41, 98, 255, 220] } else { [242, 54, 69, 220] });
                out.art.push(Art::Text { at: (bar as f64, price), text, ink: [255, 255, 255, 255], back, side: if buy { -1 } else { 1 }, size: 11.0 });
            };
            mark(trade.entry_bar, trade.entry_price, long, if long { "Long".into() } else { "Short".into() });
            if let Some((bar, price)) = trade.exit_bar.zip(trade.exit_price) {
                mark(bar, price, !long, "Exit".into());
            }
        }
        let closed = t.win_trades + t.loss_trades + t.even_trades;
        let won = if closed > 0 { t.win_trades * 100 / closed } else { 0 };
        out.art.push(Art::Note(format!("Backtest: {closed} trades, {won}% won, net {}", crate::core::money(t.net_profit))));
    }
    Ok((meta, out))
}

/// What a strategy would have done on these candles, in words.
pub fn backtest(source: &str, bars: &[Bar], libs: &Libraries) -> Result<String, String> {
    if source.len() > 40_000 {
        return Err("the script is longer than 40.000 characters".into());
    }
    let done = replay(source, &bars_for(bars), HashMap::new(), libs)?;
    let t = done.trades.ok_or("this script is not a strategy; it must call strategy()")?;
    let closed = t.win_trades + t.loss_trades + t.even_trades;
    let money = crate::core::money;
    let mut out = format!(
        "{} candles: {closed} closed trades, {} won, {} lost, win rate {}%, net {}, gross profit {}, gross loss {}, largest drawdown {}, from a starting {}",
        bars.len(),
        t.win_trades,
        t.loss_trades,
        (t.win_trades * 100).checked_div(closed).unwrap_or(0),
        money(t.net_profit),
        money(t.gross_profit),
        money(t.gross_loss),
        money(t.max_drawdown),
        money(t.initial_capital),
    );
    let at = |i: u64| {
        let t = bars.get(i as usize).map_or(0, |b| b.t);
        chrono::DateTime::from_timestamp(t, 0).map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
    };
    out += "\nnewest trades (UTC):";
    for trade in t.trades.iter().rev().take(20) {
        let exit = trade.exit_bar.zip(trade.exit_price).map_or("still open".to_string(), |(i, p)| format!("out {} at {p}", at(i)));
        out += &format!("\n{} {} in {} at {}, {exit}", if trade.size > 0.0 { "long" } else { "short" }, trade.size.abs(), at(trade.entry_bar), trade.entry_price);
    }
    Ok(out + "\nPast results say nothing sure about the future. Fees and spread count only if the script sets them.")
}

/// Check a script before it is saved, and read what it declares.
pub fn check(source: &str, libs: &Libraries) -> Result<Meta, String> {
    let bars = crate::core::synthetic(300, 3600, 1_700_000_000, 100.0, 1);
    if is_library(source) {
        compile(source, &bars_for(&bars), HashMap::new(), libs)?;
        return Ok(Meta::default());
    }
    let (meta, out) = run(source, &[], &bars, libs)?;
    if out.plots.is_empty() && out.levels.is_empty() && out.art.is_empty() {
        return Err("the script draws nothing OpenView can show".into());
    }
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMA: &str = "//@version=5\nindicator(\"My EMA\", overlay=true)\nlen = input.int(10, \"Length\")\nplot(ta.ema(close, len), \"EMA\")\n";

    fn bars() -> Vec<Bar> {
        crate::core::synthetic(200, 60, 12000, 100.0, 4)
    }

    fn art(script: &str, libs: &Libraries) -> Vec<Art> {
        run(script, &[], &bars(), libs).unwrap().1.art
    }

    #[test]
    fn a_pasted_script_plots_like_ours() {
        let bars = bars();
        let (meta, out) = run(EMA, &[], &bars, &Vec::new()).unwrap();
        assert_eq!((meta.title.as_str(), meta.overlay), ("My EMA", true));
        assert_eq!(meta.inputs, [("Length".to_string(), 10.0)]);
        let ours = crate::indicators::by_id("ema").unwrap().run(&bars, &[10.0]).plots[0].values[199];
        assert!((out.plots[0].values[199] - ours).abs() < 0.05, "{} {ours}", out.plots[0].values[199]);
        let (_, longer) = run(EMA, &[50.0], &bars, &Vec::new()).unwrap();
        assert!(longer.plots[0].values[199] != out.plots[0].values[199]);
    }

    #[test]
    fn levels_shapes_and_mistakes() {
        let script = "//@version=5\nindicator(\"RSI\")\nr = ta.rsi(close, 14)\nplot(r)\nhline(70)\nhline(30)\nplotshape(ta.crossover(r, 50), title=\"Up\")\n";
        let (meta, out) = run(script, &[], &bars(), &Vec::new()).unwrap();
        assert!(!meta.overlay);
        assert_eq!(out.levels, [70.0, 30.0]);
        assert_eq!(out.plots.len(), 2);
        assert!(check("//@version=5\nindicator(\"x\")\nplot(nothing_here)\n", &Vec::new()).is_err());
        assert!(check("this is not pine (", &Vec::new()).is_err());
    }

    #[test]
    fn fills_colours_and_drawings() {
        let got = art(
            "//@version=5\nindicator(\"d\", overlay=true)\na = plot(high)\nb = plot(low)\nfill(a, b, color=color.new(color.blue, 80))\nbgcolor(close > open ? color.new(color.green, 90) : na)\nbarcolor(color.orange)\nif barstate.islast\n    line.new(bar_index-20, low, bar_index, high)\n    box.new(bar_index-10, high, bar_index, low)\n    label.new(bar_index, high, \"Top\")\n",
            &Vec::new(),
        );
        let has = |f: fn(&Art) -> bool| got.iter().any(f);
        assert!(has(|a| matches!(a, Art::Fill { .. })), "fill");
        assert!(has(|a| matches!(a, Art::Back(_))), "background");
        assert!(has(|a| matches!(a, Art::Candles(_))), "candles");
        assert!(has(|a| matches!(a, Art::Line { .. })), "line");
        assert!(has(|a| matches!(a, Art::Box { .. })), "box");
        assert!(has(|a| matches!(a, Art::Text { text, .. } if text == "Top")), "label");
    }

    #[test]
    fn arrays_keep_each_bars_value() {
        let (_, out) = run("//@version=6\nindicator(\"a\")\nvar a = array.new<float>()\narray.push(a, close)\nif array.size(a) > 5\n    array.shift(a)\nplot(array.avg(a))\n", &[], &bars(), &Vec::new()).unwrap();
        let want: f64 = bars()[195..].iter().map(|b| b.c).sum::<f64>() / 5.0;
        assert!((out.plots[0].values[199] - want).abs() < 1e-9, "{}", out.plots[0].values[199]);
    }

    #[test]
    fn version_6_methods_and_polylines() {
        let script = "//@version=6\nindicator(\"m\", overlay=true)\nmethod twice(float x) => x * 2\nplot(close.twice())\nm = matrix.new<float>(1, 1, close)\nplot(matrix.sum(m, m).get(0, 0))\nif barstate.islast\n    pts = array.new<chart.point>()\n    pts.push(chart.point.from_index(bar_index - 5, low))\n    pts.push(chart.point.from_index(bar_index - 2, high))\n    pts.push(chart.point.from_index(bar_index, low))\n    p = polyline.new(pts)\n    polyline.delete(p)\n    polyline.new(pts)\n";
        let (_, out) = run(script, &[], &bars(), &Vec::new()).unwrap();
        let twice = bars()[199].c * 2.0;
        assert_eq!((out.plots[0].values[199], out.plots[1].values[199]), (twice, twice));
        assert_eq!(out.art.iter().filter(|a| matches!(a, Art::Line { .. })).count(), 2);
    }

    #[test]
    fn other_timeframes_libraries_and_strategies() {
        let (_, out) = run("//@version=5\nindicator(\"h\")\nplot(request.security(syminfo.tickerid, \"15\", close))\n", &[], &bars(), &Vec::new()).unwrap();
        assert!(out.plots[0].values[199].is_finite(), "higher timeframe");
        let libs = vec![("Twice".to_string(), "//@version=5\nlibrary(\"Twice\")\nexport two(float x) => x * 2\n".to_string())];
        let script = "//@version=5\nindicator(\"i\")\nimport someone/Twice/1 as t\nplot(t.two(close))\n";
        let (_, out) = run(script, &[], &bars(), &libs).unwrap();
        assert!((out.plots[0].values[199] - bars()[199].c * 2.0).abs() < 1e-9, "library");
        assert!(run(script, &[], &bars(), &Vec::new()).is_err(), "missing library says so");
        let got = art("//@version=5\nstrategy(\"s\")\nif bar_index % 40 == 0\n    strategy.entry(\"L\", strategy.long)\nif bar_index % 40 == 20\n    strategy.close(\"L\")\n", &Vec::new());
        assert!(got.iter().any(|a| matches!(a, Art::Note(n) if n.starts_with("Backtest:"))), "backtest");
        assert!(got.iter().any(|a| matches!(a, Art::Text { text, .. } if text == "Long")), "trade marks");
    }
}
