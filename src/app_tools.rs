//! Agent tools that read the market, plan a trade or need a moment to answer.

use super::*;
use openview::agent::Request;
use openview::core::Bar;
use openview::draw::{Drawing, Tool};
use openview::feed::Key;
use serde_json::Value;
use std::sync::mpsc::Sender;

type Reply = Sender<Result<String, String>>;

/// A tool call that is waiting for data.
pub(super) struct Wait {
    what: What,
    until: Instant,
    reply: Reply,
}

enum What {
    Candles(Key, usize),
    /// Days asked for, and when.
    History(u32, Instant),
    /// The window draws for a moment first, so a change just made has settled.
    /// Holds when the last warm-up frame was asked for.
    Screenshot(Instant),
}

fn failed(e: &str) -> String {
    openview::errors::AGENT_REQUEST.report(e)
}

/// One candle a line, newest last; `back` is what `draw` accepts as a time.
pub(super) fn rows(bars: &[Bar], count: usize) -> String {
    let take = count.min(bars.len());
    if take == 0 {
        return String::new();
    }
    let mut out = format!("\ncandles back,UTC time,open,high,low,close,volume (newest {take} of {}):", bars.len());
    for (k, b) in bars[bars.len() - take..].iter().enumerate() {
        out += &format!("\n{},{},{},{},{},{},{:.0}", k as i64 - (take as i64 - 1), app_agent::stamp(b.t), price(b.o), price(b.h), price(b.l), price(b.c), b.v);
    }
    out
}

/// Swing highs and lows, newest first: the points a trend line is drawn through.
pub(super) fn swings(bars: &[Bar], len: usize) -> String {
    let list: Vec<String> = openview::overlays::swing_labels(bars, len)
        .iter()
        .rev()
        .take(14)
        .map(|&(i, at, high, name)| format!("{name} {} {} at {} ({})", if high { "high" } else { "low" }, price(at), app_agent::stamp(bars[i].t), i as i64 - (bars.len() as i64 - 1)))
        .collect();
    if list.is_empty() {
        String::new()
    } else {
        format!("\nswing points, newest first (price, time, candles back):\n{}", list.join("\n"))
    }
}

fn png_base64(image: &egui::ColorImage) -> Result<String, String> {
    let [w, h] = image.resolution();
    // Small enough to send: at most about 1600 pixels wide.
    let step = w.div_ceil(1600).max(1);
    let (sw, sh) = (w / step, h / step);
    let mut data = Vec::with_capacity(sw * sh * 3);
    for y in 0..sh {
        for x in 0..sw {
            let mut sum = [0u32; 3];
            for j in 0..step {
                for i in 0..step {
                    let c = image.pixels()[(y * step + j) * w + x * step + i];
                    for (s, v) in sum.iter_mut().zip([c.r(), c.g(), c.b()]) {
                        *s += u32::from(v);
                    }
                }
            }
            data.extend(sum.map(|s| (s / (step * step) as u32) as u8));
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, sw as u32, sh as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().and_then(|mut w| w.write_image_data(&data)).map_err(|e| e.to_string())?;
    Ok(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, out))
}

fn news_text(events: &[openview::news::Event], now: i64, a: &Value) -> String {
    let currency = a["currency"].as_str().map(str::to_uppercase);
    let least = a["importance"].as_u64().unwrap_or(2).clamp(1, 3) as u8;
    let ahead = a["hours"].as_f64().unwrap_or(48.0).clamp(1.0, 336.0) * 3600.0;
    let mut list: Vec<_> = events
        .iter()
        .filter(|e| e.weight() >= least && e.at() >= now - 12 * 3600 && e.at() <= now + ahead as i64 && currency.as_ref().is_none_or(|c| e.currency == *c))
        .collect();
    list.sort_by_key(|e| e.at());
    let lines: Vec<String> = list
        .iter()
        .take(60)
        .map(|e| {
            let at = if e.all_day() { app_agent::stamp(e.at())[..10].to_string() } else { app_agent::stamp(e.at()) };
            format!("{at} {} {} {}: actual {}, forecast {}, previous {}", e.currency, "!".repeat(e.weight() as usize), e.name, e.figure(e.actual), e.figure(e.forecast), e.figure(e.previous))
        })
        .collect();
    if lines.is_empty() {
        "no events fit".into()
    } else {
        format!("times are UTC, !!! is high importance; times before now are past\n{}", lines.join("\n"))
    }
}

impl App {
    /// The symbol a call names, or the active chart's.
    fn agent_symbol(&self, a: &Value) -> Result<Symbol, String> {
        let source = match a["source"].as_str() {
            Some("binance") => Some(Source::Binance),
            Some("mt5") => Some(Source::Mt5),
            Some(_) => return Err("source is binance or mt5".into()),
            None => None,
        };
        let Some(name) = a["symbol"].as_str().filter(|s| !s.is_empty() && s.len() <= 30) else {
            return Ok(self.state.layout.panes[self.active].symbol.clone());
        };
        let fits = |s: &&Symbol| s.name.eq_ignore_ascii_case(name) && source.is_none_or(|x| x == s.src);
        if let Some(s) = self.state.watch.iter().chain(self.state.layout.panes.iter().map(|p| &p.symbol)).find(fits) {
            return Ok(s.clone());
        }
        let source = source.unwrap_or_else(|| if self.trade.specs.contains_key(name) { Source::Mt5 } else { app_agent::source_of(name) });
        // A name the source does not list would only keep it retrying.
        match self.symbols.get(&src_id(source)).filter(|l| !l.is_empty()) {
            Some(list) => list.iter().find(|n| n.eq_ignore_ascii_case(name)).map(|n| Symbol::new(source, n)).ok_or_else(|| format!("unknown symbol {name}; use the symbols tool")),
            None => Ok(Symbol::new(source, name)),
        }
    }

    /// Tools that answer later. Gives the request back when it is not one.
    pub(super) fn agent_slow(&mut self, ctx: &egui::Context, r: Request) -> Option<Request> {
        match r.tool.as_str() {
            "screenshot" => self.agent_screenshot(ctx, r.reply),
            "news" => {
                let (args, reply) = (r.args, r.reply);
                std::thread::spawn(move || {
                    let got = openview::news::fetch().map(|list| news_text(&list, chrono::Utc::now().timestamp(), &args));
                    let _ = reply.send(got.map_err(|e| failed(&e)));
                });
            }
            "backtest" => match self.backtest_input(&r.args) {
                Ok((source, bars, libs)) => {
                    let reply = r.reply;
                    std::thread::spawn(move || {
                        let _ = reply.send(openview::pine::backtest(&source, &bars, &libs).map_err(|e| failed(&e)));
                    });
                }
                Err(e) => _ = r.reply.send(Err(failed(&e))),
            },
            "candles" => self.agent_candles(&r.args, r.reply),
            "history" => {
                let days = r.args["days"].as_u64().unwrap_or(30).clamp(1, 365) as u32;
                if self.trade.account.is_none() {
                    let _ = r.reply.send(Err(failed("MetaTrader 5 is not connected")));
                } else {
                    self.feeds.history(days);
                    self.agent_waits.push(Wait { what: What::History(days, Instant::now()), until: Instant::now() + Duration::from_secs(5), reply: r.reply });
                }
            }
            _ => return Some(r),
        }
        None
    }

    fn agent_screenshot(&mut self, ctx: &egui::Context, reply: Reply) {
        // That window shows the email address, sign-in codes and recovery codes.
        let refused = if self.account_open || matches!(self.settings, Some(crate::app::settings::ACCOUNT | crate::app::settings::SECURITY)) {
            Some("the Account window is open and is private; ask the person to close it")
        } else if ctx.input(|i| i.viewport().minimized) == Some(true) {
            Some("OpenView is minimised; ask the person to bring the window back")
        } else {
            None
        };
        if let Some(why) = refused {
            let _ = reply.send(Err(failed(why)));
            return;
        }
        self.agent_waits.push(Wait { what: What::Screenshot(Instant::now()), until: Instant::now() + Duration::from_millis(900), reply });
    }

    /// Candles of any symbol and timeframe, without changing what is shown.
    fn agent_candles(&mut self, a: &Value, reply: Reply) {
        let key = self.agent_symbol(a).and_then(|symbol| {
            let tf = match a["timeframe"].as_str() {
                Some(tf) => openview::core::read_timeframe(tf).ok_or("unknown timeframe")?,
                None => self.state.layout.panes[self.active].tf,
            };
            Ok((symbol, tf))
        });
        let key = key.and_then(|k: Key| self.why_empty(k.0.src).map_or(Ok(k), |why| Err(why.to_string())));
        let key = match key {
            Ok(k) => k,
            Err(e) => {
                let _ = reply.send(Err(failed(&e)));
                return;
            }
        };
        let count = a["count"].as_u64().unwrap_or(100).clamp(1, 1000) as usize;
        // Candles that nothing shows may be old: load them again.
        if !self.feeds.wants_chart(&key) {
            self.bars.remove(&key);
            self.nodata.remove(&key);
        }
        self.agent_waits.push(Wait { what: What::Candles(key, count), until: Instant::now() + Duration::from_secs(15), reply });
    }

    /// Charts the waiting calls need loaded.
    pub(super) fn agent_charts(&self) -> impl Iterator<Item = &Key> {
        self.agent_waits.iter().filter_map(|w| match &w.what {
            What::Candles(k, _) => Some(k),
            _ => None,
        })
    }

    /// Answer the waiting calls whose data has come, or that waited long enough.
    pub(super) fn serve_waits(&mut self, ctx: &egui::Context) {
        if self.agent_waits.is_empty() {
            return;
        }
        for mut w in std::mem::take(&mut self.agent_waits) {
            let late = Instant::now() >= w.until;
            // A window in the background may only paint when a picture is asked
            // for, so throwaway pictures move it along.
            if let What::Screenshot(asked) = &mut w.what {
                if !late && asked.elapsed() > Duration::from_millis(80) {
                    *asked = Instant::now();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(|_| {})));
                }
            }
            let answer = match &w.what {
                What::Screenshot(_) if late && (self.account_open || matches!(self.settings, Some(crate::app::settings::ACCOUNT | crate::app::settings::SECURITY))) => Some(Err(failed("the Account window is open and is private; ask the person to close it"))),
                What::Screenshot(_) if late => {
                    let reply = w.reply;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |shot| {
                        std::thread::spawn(move || {
                            let _ = reply.send(png_base64(&shot).map_err(|e| failed(&e)));
                        });
                    })));
                    continue;
                }
                What::Screenshot(_) => None,
                What::Candles(key, count) => match self.bars.get(key).filter(|b| !b.is_empty()) {
                    Some(bars) => {
                        let source = if key.0.src == Source::Mt5 { "MetaTrader 5" } else { "Binance" };
                        Some(Ok(format!("{} ({source}) {}{}{}", key.0.name, openview::core::label(key.1), rows(bars, *count), swings(bars, 5))))
                    }
                    None => match self.nodata.get(key) {
                        Some(why) => Some(Err(failed(why))),
                        None => late.then(|| Err(failed("no candles arrived; check the symbol and the connection"))),
                    },
                },
                What::History(days, asked) => {
                    let fresh = self.trade.deals_at.is_some_and(|t| t >= *asked);
                    // Unchanged history is not sent again, so a short wait is enough.
                    (fresh || late || asked.elapsed() > Duration::from_secs(4)).then(|| {
                        let text = self.history_text(*days);
                        self.feeds.history(self.trade.days());
                        Ok(text)
                    })
                }
            };
            match answer {
                Some(a) => _ = w.reply.send(a),
                None => self.agent_waits.push(w),
            }
        }
        if self.agent_waits.iter().any(|w| matches!(w.what, What::Screenshot(_))) {
            ctx.request_repaint_after(Duration::from_millis(30));
        } else {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn history_text(&self, days: u32) -> String {
        let newest = self.trade.account.as_ref().map_or(0, |a| a.day) * 86400;
        let deals: Vec<_> = self.trade.deals.iter().filter(|d| newest == 0 || d.time >= newest - i64::from(days - 1) * 86400).collect();
        let net = |d: &openview::mt5::Deal| d.profit + d.commission + d.swap;
        let closed: Vec<_> = deals.iter().filter(|d| !d.entry).collect();
        let wins = closed.iter().filter(|d| net(d) > 0.0).count();
        let losses = closed.iter().filter(|d| net(d) < 0.0).count();
        let total: f64 = deals.iter().map(|d| net(d)).sum();
        let mut out = format!("last {days} day(s): {} closing deals, {wins} won, {losses} lost", closed.len());
        if wins + losses > 0 {
            out += &format!(", win rate {:.0}%", wins as f64 * 100.0 / (wins + losses) as f64);
        }
        out += &format!(", net {} (after commission and swap)", openview::core::money(total));
        let mut by: BTreeMap<&str, f64> = BTreeMap::new();
        for d in &deals {
            *by.entry(&d.symbol).or_default() += net(d);
        }
        for (symbol, v) in by {
            out += &format!("\n{symbol}: {}", openview::core::money(v));
        }
        out += "\nnewest deals (UTC, broker clock):";
        for d in deals.iter().rev().take(30) {
            out += &format!("\n{} {} {} {} {} at {} net {}", app_agent::stamp(d.time), if d.buy { "buy" } else { "sell" }, if d.entry { "in" } else { "out" }, d.volume, d.symbol, price(d.price), openview::core::money(net(d)));
        }
        out
    }

    fn backtest_input(&self, a: &Value) -> Result<(String, Vec<Bar>, openview::pine::Libraries), String> {
        let source = match (a["pine"].as_str(), a["name"].as_str()) {
            (Some(s), _) => s.to_string(),
            (None, Some(name)) => self.state.custom.iter().find(|c| c.name == name).and_then(|c| c.pine.clone()).ok_or("no saved script of that name")?,
            (None, None) => return Err("give pine, or the name of a saved script".into()),
        };
        let i = self.pane_arg(a)?;
        let bars = self.bars.get(&self.key(i)).map_or(&[][..], Vec::as_slice);
        // The newest candle is still forming.
        let closed = &bars[..bars.len().saturating_sub(1)];
        if closed.len() < 50 {
            return Err("not enough candles on the chart yet".into());
        }
        Ok((source, closed.to_vec(), openview::custom::libraries(&self.state.custom)))
    }

    pub(super) fn agent_symbols(&self, a: &Value) -> Result<String, String> {
        let query = a["query"].as_str().unwrap_or("").to_lowercase();
        let mut found = Vec::new();
        for source in [Source::Mt5, Source::Binance] {
            for name in self.symbols.get(&src_id(source)).into_iter().flatten() {
                let spec = (source == Source::Mt5).then(|| self.trade.specs.get(name)).flatten();
                if !(name.to_lowercase().contains(&query) || spec.is_some_and(|s| s.desc.to_lowercase().contains(&query))) {
                    continue;
                }
                let symbol = Symbol::new(source, name);
                let mut line = format!("{name} ({})", if source == Source::Mt5 { "mt5" } else { "binance" });
                if let Some(s) = spec {
                    line += &format!(" {}: lots {} to {} step {}", s.desc, s.min, s.max, s.step);
                }
                if let Some(&(bid, ask)) = self.books.get(&symbol) {
                    line += &format!(", bid {} ask {} spread {}", price(bid), price(ask), price(ask - bid));
                }
                if let Some(v) = (source == Source::Mt5).then(|| self.trade.values.get(name)).flatten().filter(|v| **v > 0.0) {
                    line += &format!(", 1.0 of price per lot = {}", openview::core::money(*v));
                }
                found.push(line);
            }
        }
        if found.is_empty() {
            return Ok("no symbol fits".into());
        }
        let more = found.len().saturating_sub(40);
        found.truncate(40);
        Ok(found.join("\n") + &if more > 0 { format!("\n{more} more; give a query") } else { String::new() })
    }

    pub(super) fn agent_watchlist(&self) -> Result<String, String> {
        let lines: Vec<String> = self
            .state
            .watch
            .iter()
            .map(|s| match self.quotes.get(s) {
                Some(&(last, change)) => {
                    let book = self.books.get(s).map_or(String::new(), |&(bid, ask)| format!(" bid {} ask {}", price(bid), price(ask)));
                    format!("{} {} day {change:+.2}%{book}", s.name, price(last))
                }
                None => format!("{} no price", s.name),
            })
            .collect();
        Ok(if lines.is_empty() { "the watch list is empty".into() } else { lines.join("\n") })
    }

    /// Lots for a stop, from the share of equity or the money the person will risk.
    pub(super) fn agent_risk_size(&self, a: &Value) -> Result<String, String> {
        let symbol = self.agent_symbol(a)?;
        if symbol.src != Source::Mt5 {
            return Err("risk_size works for MetaTrader symbols".into());
        }
        let account = self.trade.account.as_ref().ok_or("MetaTrader 5 is not connected")?;
        let spec = self.trade.specs.get(&symbol.name).ok_or("unknown MetaTrader symbol")?;
        let per_unit = self.trade.values.get(&symbol.name).copied().filter(|v| *v > 0.0).ok_or("no value for this symbol yet; put it on a chart first")?;
        let stop = a["stop"].as_f64().filter(|v| v.is_finite() && *v > 0.0).ok_or("give stop: the stop loss price")?;
        let entry = match a["entry"].as_f64().filter(|v| v.is_finite() && *v > 0.0) {
            Some(e) => e,
            None => {
                let &(bid, ask) = self.books.get(&symbol).ok_or("no price yet; give entry")?;
                if stop < bid { ask } else { bid }
            }
        };
        if entry == stop {
            return Err("entry and stop are the same price".into());
        }
        let percent = match a["money"].as_f64() {
            Some(m) => m / account.equity * 100.0,
            None => a["percent"].as_f64().unwrap_or(1.0),
        };
        if !(percent > 0.0 && percent <= 100.0) {
            return Err("risk must be more than 0 and at most all of the equity".into());
        }
        let volume = trade::risk_volume(account.equity, percent, entry - stop, per_unit, spec)
            .ok_or_else(|| format!("even the smallest volume ({}) would lose more than that at this stop", spec.min))?;
        let loss = (entry - stop).abs() * per_unit * volume;
        Ok(format!(
            "{} {} entry {} stop {}: {volume} lots loses about {} {} at the stop ({:.2}% of equity), before spread and slippage. The agent's limit is {} lots.",
            if stop < entry { "buy" } else { "sell" },
            symbol.name,
            price(entry),
            price(stop),
            openview::core::money(loss),
            account.currency,
            loss / account.equity * 100.0,
            self.trade.prefs.agent_max_lots,
        ))
    }

    /// Draw entry, stop and target on the active symbol and say what they are worth.
    pub(super) fn agent_trade_plan(&mut self, a: &Value) -> Result<String, String> {
        let get = |k: &str| a[k].as_f64().filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| format!("give {k}: a price"));
        let (entry, stop, target) = (get("entry")?, get("stop")?, get("target")?);
        let buy = target > entry;
        if !(if buy { stop < entry } else { stop > entry && target < entry }) {
            return Err("a buy needs stop < entry < target; a sell needs target < entry < stop".into());
        }
        let ratio = (target - entry).abs() / (entry - stop).abs();
        let key = self.key(self.active);
        let now = self.bars.get(&key).and_then(|b| b.last()).map(|b| b.t).ok_or("no candles yet")?;
        let list = self.state.drawings.entry(drawing_key(&key.0)).or_default();
        let mut add = |tool: Tool, at: f64, text: String, colour: [u8; 4]| {
            let look = openview::draw::Look { color: Some(colour), ..Default::default() };
            list.push(Drawing { tool, at: vec![openview::draw::Anchor { t: now, p: at }], text, look });
        };
        add(Tool::HLine, entry, String::new(), [41, 98, 255, 255]);
        add(Tool::HLine, stop, String::new(), [242, 54, 69, 255]);
        add(Tool::HLine, target, String::new(), [8, 153, 129, 255]);
        add(Tool::Text, entry, format!("{} PLAN  R:R {ratio:.2}", if buy { "BUY" } else { "SELL" }), [41, 98, 255, 255]);
        Ok(format!(
            "{} plan drawn (no order sent): entry {}, stop {} ({} away), target {} ({} away), reward to risk {ratio:.2}",
            if buy { "buy" } else { "sell" },
            price(entry),
            price(stop),
            price((entry - stop).abs()),
            price(target),
            price((target - entry).abs()),
        ))
    }

    /// Past values of one indicator on the chart.
    pub(super) fn agent_indicator_history(&self, a: &Value) -> Result<String, String> {
        let i = self.pane_arg(a)?;
        let p = &self.state.layout.panes[i];
        let k = a["index"].as_u64().unwrap_or(0) as usize;
        let study = p.studies.get(k).ok_or("no such index; see indicators list")?;
        let all = self.bars.get(&self.key(i)).map_or(&[][..], Vec::as_slice);
        let bars = &all[..self.views[i].replay.unwrap_or(all.len()).min(all.len())];
        let out = openview::study::run(&self.state.custom, study, bars, p.tf, &self.own_candles(i, study));
        if out.plots.is_empty() {
            return Ok("this indicator draws zones or marks, not values; get_chart lists them".into());
        }
        let count = a["count"].as_u64().unwrap_or(20).clamp(1, 500) as usize;
        let name = openview::custom::info(&self.state.custom, &study.id).map_or("?", |x| x.0);
        let mut text = format!("#{k} {name} {:?}\nUTC time,close,{}", study.params, out.plots.iter().map(|p| p.name).collect::<Vec<_>>().join(","));
        for (j, b) in bars.iter().enumerate().skip(bars.len().saturating_sub(count)) {
            let values: Vec<String> = out.plots.iter().map(|p| p.values.get(j).filter(|v| v.is_finite()).map_or("-".into(), |v| price(*v))).collect();
            text += &format!("\n{},{},{}", app_agent::stamp(b.t), price(b.c), values.join(","));
        }
        Ok(text)
    }

    /// Scroll a chart to a time, or back to now.
    pub(super) fn agent_go_to(&mut self, a: &Value) -> Result<String, String> {
        let i = self.pane_arg(a)?;
        let key = self.key(i);
        let bars = self.bars.get(&key).map_or(&[][..], Vec::as_slice);
        let n = self.views[i].replay.unwrap_or(bars.len()).min(bars.len());
        if n == 0 {
            return Err("no candles yet".into());
        }
        let to = if a["time"] == "now" {
            None
        } else {
            let t = openview::lines::time(bars, openview::core::secs(key.1), &a["time"]).ok_or("time is \"YYYY-MM-DD HH:MM\" in UTC, candles back, unix seconds or now")?;
            if t < bars[0].t {
                return Err(format!("the oldest candle loaded is {}; use a longer timeframe", app_agent::stamp(bars[0].t)));
            }
            Some(bars.partition_point(|b| b.t <= t).saturating_sub(1).min(n - 1))
        };
        let v = &mut self.views[i];
        match to {
            None => {
                v.reset();
                Ok("showing the newest candles".into())
            }
            Some(k) => {
                let shown = v.visible.1.saturating_sub(v.visible.0).max(20);
                // Empty candles to the right of the newest one; negative scrolls back.
                v.offset = k as f32 + shown as f32 / 2.0 - (n - 1) as f32;
                v.dirty = true;
                Ok(format!("centred on {}", app_agent::stamp(bars[k].t)))
            }
        }
    }
}
