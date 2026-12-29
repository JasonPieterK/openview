//! What each agent tool does to the running app.

use super::*;
use openview::agent::Request;
use openview::core::Bar;
use openview::custom::{self, Custom};
use openview::draw::Drawing;
use serde_json::Value;

pub(super) fn stamp(t: i64) -> String {
    chrono::DateTime::from_timestamp(t, 0).map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

pub(super) fn source_of(name: &str) -> Source {
    if name.ends_with("USDT") || name.ends_with("USDC") || name.ends_with("BTC") && name.len() > 5 {
        Source::Binance
    } else {
        Source::Mt5
    }
}

/// Merge `patch` into `base`: objects merge key by key, null removes.
fn merge_json(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                if v.is_null() {
                    b.remove(k);
                } else {
                    merge_json(b.entry(k.clone()).or_insert(Value::Null), v);
                }
            }
        }
        (b, p) => *b = p.clone(),
    }
}

const SETTINGS: [&str; 10] = ["utc", "dark", "motion", "show_watch", "watch", "signals", "smc", "look", "looks", "levels"];

impl App {
    /// Run waiting agent calls. Called even when the window is hidden.
    pub(super) fn serve_agent(&mut self, ctx: &egui::Context) {
        let requests: Vec<Request> = self.agent.as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
        for r in requests {
            if !self.state.agent_control {
                let _ = r.reply.send(Err(openview::errors::AGENT_OFF.report("")));
                continue;
            }
            let Some(r) = self.agent_slow(ctx, r) else { continue };
            let before = self.state.clone();
            let result = self.agent_call(&r.tool, &r.args).map_err(|e| openview::errors::AGENT_REQUEST.report(&e));
            let changed = result.is_ok() && serde_json::to_string(&before).ok() != serde_json::to_string(&self.state).ok();
            // Orders change nothing in the app, but the person should see them in the list.
            let ordered = result.is_ok() && matches!(r.tool.as_str(), "trade" | "pending" | "positions") && r.args["action"].as_str().is_some_and(|a| a != "list");
            if changed || ordered {
                if changed && r.tool != "undo" {
                    self.undo.push(before);
                    if self.undo.len() > 30 {
                        self.undo.remove(0);
                    }
                }
                let what = format!("{} {}", r.tool.replace('_', " "), r.args);
                let what: String = what.chars().take(70).collect();
                self.log.push((Instant::now(), what.clone()));
                if self.log.len() > 50 {
                    self.log.remove(0);
                }
                self.toast = Some((format!("Agent: {what}"), Instant::now()));
                // A minimised window paints no frame, so the save in `ui` does not run.
                self.autosave(true);
            }
            let _ = r.reply.send(result);
            ctx.request_repaint();
        }
        self.serve_waits(ctx);
    }

    pub(super) fn pane_arg(&self, a: &Value) -> Result<usize, String> {
        let i = a["pane"].as_u64().map_or(self.active, |v| v as usize);
        if i < self.state.layout.count {
            Ok(i)
        } else {
            Err(format!("there are {} charts", self.state.layout.count))
        }
    }

    fn refresh(&mut self) {
        self.views.iter_mut().for_each(|v| v.dirty = true);
    }

    pub(super) fn agent_undo(&mut self) -> Result<String, String> {
        let mut back = self.undo.pop().ok_or("nothing to undo")?;
        back.agent_control = self.state.agent_control;
        self.state = back;
        self.active = self.active.min(self.state.layout.count - 1);
        self.refresh();
        Ok("undone".into())
    }

    fn agent_call(&mut self, tool: &str, a: &Value) -> Result<String, String> {
        let action = a["action"].as_str().unwrap_or("");
        match tool {
            "get_chart" => {
                let i = self.pane_arg(a)?;
                Ok(self.describe(i, a["candles"].as_u64().unwrap_or(40).min(1000) as usize))
            }
            "set_chart" => self.agent_set_chart(a),
            "indicators" => self.agent_indicators(a),
            "create_indicator" => {
                let name = a["name"].as_str().unwrap_or("").trim().to_string();
                let id = format!("custom:{name}");
                if a["delete"] == true {
                    self.state.custom.retain(|c| c.name != name);
                    for p in &mut self.state.layout.panes {
                        p.studies.retain(|s| s.id != id);
                    }
                    self.refresh();
                    return Ok(format!("deleted {name}"));
                }
                let c = match a["pine"].as_str() {
                    Some(source) => {
                        let meta = openview::pine::check(source, &openview::custom::libraries(&self.state.custom))?;
                        Custom { name: name.clone(), overlay: meta.overlay, lines: Vec::new(), pine: Some(source.to_string()) }
                    }
                    None => {
                        let lines = serde_json::from_value(a["lines"].clone()).map_err(|_| "give pine, or lines as [{name, formula}]")?;
                        Custom { name: name.clone(), overlay: a["overlay"] == true, lines, pine: None }
                    }
                };
                c.check_with(&openview::custom::libraries(&self.state.custom))?;
                self.state.custom.retain(|x| x.name != name);
                self.state.custom.push(c);
                let library = self.state.custom.iter().any(|c| c.name == name && c.pine.as_deref().is_some_and(openview::pine::is_library));
                if library {
                    return Ok(format!("library {name} is saved"));
                }
                let studies = &mut self.state.layout.panes[self.active].studies;
                if !studies.iter().any(|s| s.id == id) {
                    if studies.len() >= 12 {
                        return Err("saved, but the chart already has 12 indicators".into());
                    }
                    studies.push(Study::new(&id, Vec::new()));
                }
                self.refresh();
                Ok(format!("{name} is on the chart"))
            }
            "draw" => self.agent_draw(a),
            "alerts" => {
                let symbol = self.state.layout.panes[self.active].symbol.clone();
                match action {
                    "add" => {
                        let level = a["price"].as_f64().filter(|v| *v > 0.0).ok_or("give a price")?;
                        let last = self.last_price(self.active).ok_or("no price yet")?;
                        self.state.alerts.push(Alert::new(symbol.clone(), level, last));
                        Ok(format!("alert on {} at {}", symbol.name, price(level)))
                    }
                    "remove" => {
                        let i = a["index"].as_u64().ok_or("give index")? as usize;
                        if i >= self.state.alerts.len() {
                            return Err("no such alert".into());
                        }
                        self.state.alerts.remove(i);
                        Ok("removed".into())
                    }
                    _ => Ok(self.state.alerts.iter().enumerate().map(|(i, x)| format!("#{i} {} {}{}", x.symbol.name, price(x.price), if x.fired { " fired" } else { "" })).collect::<Vec<_>>().join("\n")),
                }
            }
            "settings" => {
                let mut all = serde_json::to_value(&self.state).map_err(|e| e.to_string())?;
                let patch = &a["patch"];
                if patch.is_null() {
                    let shown: serde_json::Map<String, Value> = SETTINGS.iter().map(|k| (k.to_string(), all[*k].clone())).collect();
                    return Ok(Value::Object(shown).to_string());
                }
                let keys = patch.as_object().ok_or("patch must be an object")?;
                if let Some(bad) = keys.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
                    return Err(format!("unknown setting '{bad}'; settings are {}", SETTINGS.join(", ")));
                }
                merge_json(&mut all, patch);
                let mut next: State = serde_json::from_value(all).map_err(|e| format!("not accepted: {e}"))?;
                next.sanitize();
                self.state = next;
                self.refresh();
                Ok("changed".into())
            }
            "my_setup" => {
                self.state.apply_setup(self.active);
                self.refresh();
                Ok("applied".into())
            }
            "replay" => {
                let i = self.active;
                let total = self.bars.get(&self.key(i)).map_or(0, Vec::len);
                let v = &mut self.views[i];
                match action {
                    "start" => {
                        let back = a["bars_back"].as_u64().unwrap_or(100) as usize;
                        v.replay = Some(total.saturating_sub(back).max(total.min(2)));
                        v.playing = false;
                    }
                    "step" => {
                        let at = v.replay.ok_or("start a replay first")?;
                        v.replay = Some((at + a["steps"].as_u64().unwrap_or(1) as usize).min(total));
                    }
                    "play" | "pause" => v.playing = action == "play" && v.replay.is_some(),
                    "exit" => {
                        v.replay = None;
                        v.playing = false;
                    }
                    _ => return Err("action is start, step, play, pause or exit".into()),
                }
                v.dirty = true;
                Ok(v.replay.map_or("live".into(), |n| format!("replay at candle {n} of {total}")))
            }
            "undo" => self.agent_undo(),
            "account" => Ok(self.account_text()),
            "trade" => self.agent_trade(a),
            "pending" => self.agent_pending(a),
            "positions" => self.agent_positions(a),
            "symbols" => self.agent_symbols(a),
            "watchlist" => self.agent_watchlist(),
            "risk_size" => self.agent_risk_size(a),
            "trade_plan" => self.agent_trade_plan(a),
            "indicator_history" => self.agent_indicator_history(a),
            "go_to" => self.agent_go_to(a),
            _ => Err(format!("unknown tool {tool}")),
        }
    }

    fn last_price(&self, i: usize) -> Option<f64> {
        self.quotes.get(&self.state.layout.panes[i].symbol).map(|q| q.0).or_else(|| self.bars.get(&self.key(i)).and_then(|b| b.last()).map(|b| b.c))
    }

    fn agent_set_chart(&mut self, a: &Value) -> Result<String, String> {
        if let Some(n) = a["layout"].as_u64() {
            if ![1, 2, 4].contains(&n) {
                return Err("layout is 1, 2 or 4".into());
            }
            self.set_count(n as usize);
        }
        let i = self.pane_arg(a)?;
        self.active = i;
        let source = match a["source"].as_str() {
            Some("binance") => Some(Source::Binance),
            Some("mt5") => Some(Source::Mt5),
            Some(_) => return Err("source is binance or mt5".into()),
            None => None,
        };
        if let Some(name) = a["symbol"].as_str().filter(|s| !s.is_empty() && s.len() <= 30) {
            let known = self.state.watch.iter().find(|s| s.name.eq_ignore_ascii_case(name) && source.is_none_or(|x| x == s.src)).cloned();
            let symbol = known.unwrap_or_else(|| Symbol::new(source.unwrap_or_else(|| source_of(name)), name));
            self.set_symbol(symbol);
        }
        if let Some(tf) = a["timeframe"].as_str() {
            let k = TIMEFRAMES.iter().position(|t| t.0 == tf).or_else(|| TIMEFRAMES.iter().position(|t| t.0.eq_ignore_ascii_case(tf))).ok_or("unknown timeframe")?;
            self.state.layout.panes[i].tf = k;
            self.views[i].reset();
        }
        let p = &mut self.state.layout.panes[i];
        if let Some(kind) = a["type"].as_str() {
            p.kind = ChartType::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(kind)).ok_or("unknown chart type")?;
        }
        if let Some(v) = a["log"].as_bool() {
            p.log = v;
        }
        if let Some(v) = a["percent"].as_bool() {
            p.percent = v;
        }
        if let Some(c) = a["compare"].as_str() {
            p.compare = (!c.is_empty()).then(|| Symbol::new(source.unwrap_or_else(|| source_of(c)), c));
        }
        if let Some(n) = a["bars"].as_f64() {
            let v = &mut self.views[i];
            let width = (v.visible.1 - v.visible.0) as f32 * v.bar_w;
            v.bar_w_to = (width / n.clamp(20.0, 2000.0) as f32).clamp(1.0, 60.0);
        }
        self.views[i].dirty = true;
        let p = &self.state.layout.panes[i];
        Ok(format!("chart {i}: {} {} {}", p.symbol.name, TIMEFRAMES[p.tf].0, p.kind.name()))
    }

    fn agent_indicators(&mut self, a: &Value) -> Result<String, String> {
        let action = a["action"].as_str().unwrap_or("list");
        if action == "catalog" {
            let q = a["query"].as_str().unwrap_or("").to_lowercase();
            let mut out: Vec<String> = ALL
                .iter()
                .filter(|i| q.is_empty() || i.id.contains(&q) || i.name.to_lowercase().contains(&q) || i.category.to_lowercase().contains(&q))
                .map(|i| format!("{} = {}({}){}", i.id, i.name, i.params.iter().map(|p| format!("{} {}", p.0, p.1)).collect::<Vec<_>>().join(", "), if openview::indicators::archived(i.id) { " [archive]" } else { "" }))
                .collect();
            out.extend(self.state.custom.iter().map(|c| format!("custom:{} = your formula", c.name)));
            return Ok(out.join("\n"));
        }
        let i = self.pane_arg(a)?;
        let customs = self.state.custom.clone();
        let studies = &mut self.state.layout.panes[i].studies;
        let index = a["index"].as_u64().map(|v| v as usize);
        let params: Option<Vec<f64>> = a["params"].as_array().map(|v| v.iter().filter_map(Value::as_f64).collect());
        match action {
            "add" => {
                let id = a["id"].as_str().ok_or("give id")?;
                custom::info(&customs, id).ok_or("unknown id; use action catalog")?;
                if studies.len() >= 12 {
                    return Err("the chart already has 12 indicators".into());
                }
                let defaults = openview::indicators::by_id(id).map(|d| d.defaults()).unwrap_or_default();
                studies.push(Study::new(id, params.unwrap_or(defaults)));
            }
            "set" => {
                let s = index.and_then(|k| studies.get_mut(k)).ok_or("no such index")?;
                s.params = params.ok_or("give params")?;
            }
            "remove" => {
                let k = index.filter(|k| *k < studies.len()).ok_or("no such index")?;
                studies.remove(k);
            }
            "clear" => studies.clear(),
            "list" => {}
            _ => return Err("action is list, catalog, add, set, remove or clear".into()),
        }
        let list = studies.iter().enumerate().map(|(k, s)| format!("#{k} {} {:?}", s.id, s.params)).collect::<Vec<_>>().join("\n");
        self.editing = None;
        self.refresh();
        Ok(if list.is_empty() { "no indicators".into() } else { list })
    }

    fn agent_draw(&mut self, a: &Value) -> Result<String, String> {
        let key = self.key(self.active);
        let dkey = drawing_key(&key.0);
        let all = self.bars.get(&key).map(Vec::as_slice).unwrap_or(&[]);
        // In a replay only the candles shown count.
        let bars = &all[..self.views[self.active].replay.unwrap_or(all.len()).min(all.len())];
        match a["action"].as_str().unwrap_or("list") {
            "add" => {
                let name = a["tool"].as_str().ok_or("give tool")?;
                let tool = Tool::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(name) && *t != Tool::Brush).ok_or("unknown tool")?;
                let step = TIMEFRAMES[key.1].2;
                if bars.is_empty() {
                    return Err("no candles yet".into());
                }
                // Lines that follow price snap to the wick they mean.
                let snaps = a["snap"] != false && matches!(tool, Tool::Trend | Tool::Ray | Tool::Extended | Tool::Arrow | Tool::Channel | Tool::FibRetracement | Tool::FibExtension);
                let given = a["points"].as_array().filter(|v| v.len() == tool.points()).ok_or_else(|| format!("{} needs {} points [time, price]", tool.name(), tool.points()))?;
                let mut at = Vec::new();
                let mut on = Vec::new();
                for point in given {
                    let mut t = openview::lines::time(bars, step, &point[0]).ok_or("a time is candles back (0, -10), unix seconds or \"YYYY-MM-DD HH:MM\"")?;
                    let mut candle = openview::lines::candle(bars, step, t);
                    let p = match (point[1].as_f64(), point[1].as_str()) {
                        (Some(mut p), _) => {
                            if let Some((i, wick)) = candle.filter(|_| snaps).and_then(|i| openview::lines::snap(bars, i, p)) {
                                (candle, t, p) = (Some(i), bars[i].t, wick);
                            }
                            p
                        }
                        (None, Some(word)) => {
                            let b = bars[candle.ok_or("\"high\" and \"low\" need the time of a loaded candle")?];
                            t = b.t;
                            match word {
                                "high" => b.h,
                                "low" => b.l,
                                "open" => b.o,
                                "close" => b.c,
                                _ => return Err("a price is a number, high, low, open or close".into()),
                            }
                        }
                        _ => return Err("each point is [time, price]".into()),
                    };
                    at.push(Anchor { t, p });
                    on.push(candle);
                }
                let text = a["text"].as_str().unwrap_or(if tool == Tool::Text { "Text" } else { "" }).chars().take(200).collect();
                let mut look = openview::draw::Look::default();
                if !a["color"].is_null() {
                    look.color = Some(openview::draw::parse_colour(&a["color"])?);
                }
                let mut note = at.iter().map(|p| format!("{} @ {}", stamp(p.t), price(p.p))).collect::<Vec<_>>().join(", ");
                if let (Tool::Trend | Tool::Ray | Tool::Extended, [Some(i), Some(j)]) = (tool, on.as_slice()) {
                    if let Some(c) = openview::lines::check(bars, (*i, at[0].p), (*j, at[1].p)) {
                        note += &format!("\nchecked against the candles: {} line, {} touches, {} candles closed through it", if c.support { "support" } else { "resistance" }, c.touches, c.broken);
                    }
                }
                let list = self.state.drawings.entry(dkey).or_default();
                list.push(Drawing { tool, at, text, look });
                Ok(format!("drawing #{} added: {note}", list.len() - 1))
            }
            "remove" => {
                let i = a["index"].as_u64().ok_or("give index")? as usize;
                let list = self.state.drawings.get_mut(&dkey).filter(|l| i < l.len()).ok_or("no such drawing")?;
                list.remove(i);
                self.selected = None;
                Ok("removed".into())
            }
            "clear" => {
                self.state.drawings.remove(&dkey);
                self.selected = None;
                Ok("cleared".into())
            }
            "list" => Ok(self.drawings_text(&dkey)),
            _ => Err("action is add, list, remove or clear".into()),
        }
    }

    fn drawings_text(&self, key: &str) -> String {
        let list = self.state.drawings.get(key).map(Vec::as_slice).unwrap_or(&[]);
        list.iter()
            .enumerate()
            .map(|(i, d)| {
                let points: Vec<String> = d.at.iter().take(6).map(|p| format!("{} @ {}", stamp(p.t), price(p.p))).collect();
                format!("#{i} {}: {} {}", d.tool.name(), points.join(", "), d.text)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The chart as compact text, with the numbers that are on screen.
    fn describe(&self, i: usize, count: usize) -> String {
        let p = &self.state.layout.panes[i];
        let v = &self.views[i];
        let key = self.key(i);
        let all: &[Bar] = self.bars.get(&key).map(Vec::as_slice).unwrap_or(&[]);
        let bars = &all[..v.replay.unwrap_or(all.len()).min(all.len())];
        let source = if p.symbol.src == Source::Mt5 { "MetaTrader 5" } else { "Binance" };
        let mut out = format!(
            "chart {i} of {}: {} ({source}) {}, {}{}{}\n",
            self.state.layout.count,
            p.symbol.name,
            TIMEFRAMES[p.tf].0,
            p.kind.name(),
            if p.log { ", log scale" } else { "" },
            if v.replay.is_some() { ", REPLAY" } else { "" },
        );
        let status = self.status.get(&src_id(p.symbol.src)).map(|s| s.1.as_str()).unwrap_or("");
        let Some(last) = bars.last() else { return out + &format!("no candles yet ({status})") };
        out += &format!("last {} (data: {status})", price(self.quotes.get(&p.symbol).map_or(last.c, |q| q.0)));
        if let Some((bid, ask)) = self.books.get(&p.symbol) {
            out += &format!(" bid {} ask {}", price(*bid), price(*ask));
        }
        if let Some(q) = self.quotes.get(&p.symbol) {
            out += &format!(" day {:+.2}%", q.1);
        }
        let (from, to) = (v.visible.0.min(bars.len() - 1), v.visible.1.clamp(1, bars.len()));
        if from < to {
            let seen = &bars[from..to];
            out += &format!(
                "\non screen: {} to {} ({} candles), high {} low {}",
                stamp(seen[0].t),
                stamp(seen[seen.len() - 1].t),
                seen.len(),
                price(seen.iter().map(|b| b.h).fold(f64::MIN, f64::max)),
                price(seen.iter().map(|b| b.l).fold(f64::MAX, f64::min))
            );
        }
        out += &app_tools::rows(bars, count);
        out += "\nindicators (value now, previous):";
        for (k, s) in p.studies.iter().enumerate() {
            let name = custom::info(&self.state.custom, &s.id).map_or("?", |x| x.0);
            let out_ = openview::study::run(&self.state.custom, s, bars, p.tf);
            let lines = self.state.custom.iter().find(|c| s.id.strip_prefix("custom:") == Some(c.name.as_str()));
            let values: Vec<String> = out_
                .plots
                .iter()
                .enumerate()
                .filter_map(|(j, plot)| {
                    let line = lines.and_then(|c| c.lines.get(j)).map_or(plot.name, |l| l.name.as_str());
                    let mut it = plot.values.iter().rev().filter(|x| x.is_finite());
                    let now = it.next()?;
                    let before = it.next().copied().unwrap_or(*now);
                    Some(format!("{line}={} ({})", price(*now), price(before)))
                })
                .collect();
            out += &format!("\n#{k} {name} {:?}: {}", s.params, values.join(" "));
            for z in out_.zones.iter().rev().take(6) {
                out += &format!("\n  {} {} {}-{} since {}", z.label, if z.bullish { "bullish" } else { "bearish" }, price(z.bottom), price(z.top), stamp(bars[z.start].t));
            }
        }
        let smc = &self.state.smc;
        let at = |k: usize| stamp(bars[k.min(bars.len() - 1)].t);
        if smc.bos.on || smc.choch.on {
            for z in v.breaks.iter().rev().filter(|z| if z.label == "BOS" { smc.bos.on } else { smc.choch.on }).take(5) {
                out += &format!("\n{} {} at {}, broken {}", z.label, if z.bullish { "up" } else { "down" }, price(z.top), at(z.end));
            }
        }
        for (on, list) in [(smc.order_blocks.on, &v.blocks), (smc.fvg.on, &v.gaps)] {
            for z in list.iter().filter(|_| on) {
                out += &format!("\n{} {} {}-{} since {}", z.label, if z.bullish { "bullish" } else { "bearish" }, price(z.bottom), price(z.top), at(z.start));
            }
        }
        out += &app_tools::swings(bars, smc.swing_len);
        if let Some(r) = v.range.filter(|_| smc.premium.on || smc.equilibrium.on || smc.discount.on || smc.extremes.on) {
            let span = r.top - r.bottom;
            out += &format!(
                "\nrange {}-{} ({}), premium above {}, equilibrium {}, discount below {}",
                price(r.bottom),
                price(r.top),
                if r.bearish { "strong high, weak low" } else { "weak high, strong low" },
                price(r.top - 0.08 * span),
                price((r.top + r.bottom) / 2.0),
                price(r.bottom + 0.08 * span)
            );
        }
        if let Some((_, _, a, b)) = v.fib.filter(|_| smc.fib.on) {
            let levels: Vec<String> = openview::smc::shown(&smc.fib_levels, false).iter().map(|l| format!("{}={}", l.ratio, price(b + (a - b) * l.ratio))).collect();
            out += &format!("\nfibonacci: {}", levels.join(" "));
        }
        if let Some((_, a, b, c)) = v.ext.filter(|_| smc.fib_ext.on) {
            let levels: Vec<String> = openview::smc::shown(&smc.fib_levels, true).iter().map(|l| format!("{}={}", l.ratio, price(c + (b - a) * l.ratio))).collect();
            out += &format!("\nfibonacci extension: {}", levels.join(" "));
        }
        let set = self.state.levels.get(&drawing_key(&p.symbol)).copied().unwrap_or_default();
        let shown: Vec<String> = LEVEL_NAMES
            .iter()
            .enumerate()
            .filter(|(k, _)| match k {
                0..=2 => smc.resistance.on,
                3 => smc.pivot.on,
                _ => smc.support.on,
            })
            .filter_map(|(k, n)| Some(format!("{n}={}", price(set.get(k).copied().filter(|x| *x > 0.0).or(v.levels[k])?))))
            .collect();
        if !shown.is_empty() {
            out += &format!("\nlevels: {}", shown.join(", "));
        }
        let drawings = self.drawings_text(&drawing_key(&p.symbol));
        if !drawings.is_empty() {
            out += &format!("\ndrawings:\n{drawings}");
        }
        if self.state.signals.on {
            for s in v.signals.signals.iter().rev().take(3) {
                out += &format!("\nsignal {} {} entry {} stop {} targets {}", if s.buy { "BUY" } else { "SELL" }, stamp(s.t), price(s.entry), price(s.stop), s.tp.map(price).join("/"));
            }
            if let Some(now) = v.signals.last {
                out += &format!("\nnewest signal: stop now {} ({})", price(now.stop), if now.over { "closed" } else { "open" });
            }
        }
        let alerts: Vec<String> = self.state.alerts.iter().filter(|x| x.symbol == p.symbol && !x.fired).map(|x| price(x.price)).collect();
        if !alerts.is_empty() {
            out += &format!("\nalerts at: {}", alerts.join(", "));
        }
        out
    }

    pub(super) fn agent_window(&mut self, ctx: &egui::Context) {
        let t = motion::presence(ctx, egui::Id::unique("agent-t"), self.agent_open);
        if t <= 0.0 {
            return;
        }
        let mut open = true;
        let mut undo = false;
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "OpenView.exe".into());
        let command = format!("claude mcp add openview -- \"{exe}\" --mcp");
        dialog(ctx, "Agent control", "agent", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 40.0).min(460.0));
            ui.horizontal(|ui| {
                kit::card(ui, |ui| kit::toggle(ui, icon::ROBOT, "Agent control", "A local program may drive this app", &mut self.state.agent_control));
                help(ui, "An agent on this computer, such as Claude Code, can read the chart and change anything in the app while this is on. It can trade only if you allow that below. Nothing outside this computer can connect.");
            });
            if !cfg!(target_os = "android") {
                ui.add_enabled(self.state.agent_control, egui::Checkbox::new(&mut self.trade.prefs.agent_trade, "Also let it trade in MetaTrader"))
                    .on_hover_text("Off by default. Each order still asks you first unless One-click is on.");
                ui.horizontal(|ui| {
                    ui.label("Largest order it may send (lots)");
                    ui.add(egui::DragValue::new(&mut self.trade.prefs.agent_max_lots).speed(0.01).range(0.01..=100.0).max_decimals(2));
                });
            }
            ui.label("Set up once, in a terminal:");
            ui.code(&command);
            if ui.button(format!("{}  Copy command", icon::COPY)).on_hover_text("Then paste it into a terminal and press Enter").clicked() {
                ui.ctx().copy_text(command.clone());
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("What the agent did");
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new(format!("{}  Undo last", icon::ARROW_COUNTER_CLOCKWISE))).clicked() {
                    undo = true;
                }
            });
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                if self.log.is_empty() {
                    ui.label(RichText::new("Nothing yet").size(12.0));
                }
                for (at, what) in self.log.iter().rev() {
                    ui.label(RichText::new(format!("{}s ago  {what}", at.elapsed().as_secs())).size(12.0));
                }
            });
        });
        if undo {
            let _ = self.agent_undo();
        }
        self.agent_open &= open;
    }
}
