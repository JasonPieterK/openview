//! Trading through MetaTrader 5: the order box, positions, history and the safety switches.

use super::*;
use std::collections::HashSet;
use openview::mt5::{Account, Deal, Order, Position, Spec};
use serde::{Deserialize, Serialize};

/// Kept in `trade.json`, apart from the synced settings, so neither the account
/// nor an agent can change them.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub(super) struct Prefs {
    /// The MetaTrader login one-click trading was switched on for; 0 is off.
    one_click_login: u64,
    pub agent_trade: bool,
    pub lots: f64,
    pub panel: bool,
    /// Automatic rules below belong to this MetaTrader login only.
    rules_login: u64,
    /// Money; 0 is off.
    loss_limit: f64,
    profit_target: f64,
    /// Broker day on which the loss limit fired; no new trades on it.
    locked_day: i64,
    /// Split take profits by position: the volume at the start and the levels left.
    splits: BTreeMap<u64, Split>,
    /// Percent of equity to risk; 0 keeps the typed volume.
    risk: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
struct Split {
    volume: f64,
    levels: Vec<f64>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { one_click_login: 0, agent_trade: false, lots: 0.01, panel: true, rules_login: 0, loss_limit: 0.0, profit_target: 0.0, locked_day: 0, splits: BTreeMap::new(), risk: 0.0 }
    }
}

/// What a chart or a row asks for.
pub(crate) enum Ask {
    Open { symbol: String, buy: bool },
    Close(u64),
    Modify { ticket: u64, sl: f64, tp: f64 },
}

/// An order waiting for the person's yes.
struct Ticket {
    order: Order,
    title: String,
    /// Stop loss and take profit as typed; empty means none.
    sl: String,
    tp: String,
    volume: f64,
}

/// What a bulk action does to each position.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Bulk {
    CloseAll,
    CloseProfit,
    CloseLoss,
    Half,
    Reverse,
    Breakeven,
    Stops,
}

impl Bulk {
    const ALL: [(Bulk, &'static str, &'static str); 7] = [
        (Bulk::Stops, icon::CROSSHAIR, "Set SL / TP"),
        (Bulk::Breakeven, icon::EQUALS, "Breakeven"),
        (Bulk::Half, icon::DIVIDE, "Close half"),
        (Bulk::Reverse, icon::ARROWS_LEFT_RIGHT, "Reverse"),
        (Bulk::CloseProfit, icon::TREND_UP, "Close profitable"),
        (Bulk::CloseLoss, icon::TREND_DOWN, "Close losing"),
        (Bulk::CloseAll, icon::X_CIRCLE, "Close all"),
    ];
    fn name(self) -> &'static str {
        Bulk::ALL.iter().find(|x| x.0 == self).map_or("", |x| x.2)
    }
    fn takes(self, p: &Position) -> bool {
        let profit = p.profit + p.swap;
        match self {
            Bulk::CloseProfit => profit > 0.0,
            Bulk::CloseLoss => profit < 0.0,
            // A stop at the entry is only valid once the price is past it.
            Bulk::Breakeven => (p.buy && p.now > p.open) || (!p.buy && p.now < p.open),
            _ => true,
        }
    }
}

struct BulkBox {
    kind: Bulk,
    /// The positions present when the box opened; nothing opened later is touched.
    tickets: Vec<u64>,
    /// None is every symbol.
    symbol: Option<String>,
    side: Option<bool>,
    sl: String,
    tp: String,
}

/// The positions an action applies to: the ticked ones, or all when none is ticked.
fn pick(positions: &[Position], kind: Bulk, ticked: &HashSet<u64>) -> Vec<u64> {
    let any = positions.iter().any(|p| ticked.contains(&p.ticket));
    positions.iter().filter(|p| kind.takes(p) && (!any || ticked.contains(&p.ticket))).map(|p| p.ticket).collect()
}

/// Half of a position in broker steps; None when it cannot be split.
fn half(volume: f64, spec: &Spec) -> Option<f64> {
    let step = if spec.step > 0.0 { spec.step } else { 0.01 };
    let v = (((volume / 2.0) / step + 1e-9).floor() * step * 1e8).round() / 1e8;
    (v >= spec.min.max(step) && v < volume).then_some(v)
}

/// Volume that loses at most `percent` of equity at the stop. Rounds down, never up.
fn risk_volume(equity: f64, percent: f64, distance: f64, per_unit: f64, spec: &Spec) -> Option<f64> {
    let loss = distance.abs() * per_unit;
    if !(equity > 0.0 && percent > 0.0 && loss > 0.0 && loss.is_finite()) {
        return None;
    }
    let step = if spec.step > 0.0 { spec.step } else { 0.01 };
    let v = ((equity * percent / 100.0 / loss / step + 1e-9).floor() * step * 1e8).round() / 1e8;
    (v >= spec.min.max(step)).then(|| if spec.max > 0.0 { v.min(spec.max) } else { v })
}

/// The split take profit to run now: the volume to close (0 closes what is left).
fn split_due(p: &Position, split: &mut Split, spec: &Spec) -> Option<f64> {
    let level = *split.levels.first()?;
    if !(p.now > 0.0 && ((p.buy && p.now >= level) || (!p.buy && p.now <= level))) {
        return None;
    }
    split.levels.remove(0);
    if split.levels.is_empty() {
        return Some(0.0);
    }
    let part = spec.clamp(split.volume / 3.0);
    Some(if part < p.volume { part } else { 0.0 })
}

/// Requests still waiting from one bulk action, and how it went.
struct Batch {
    left: HashSet<u64>,
    total: usize,
    failed: usize,
    why: String,
}

#[derive(Default)]
pub(super) struct Trading {
    pub account: Option<Account>,
    pub positions: Vec<Position>,
    pub deals: Vec<Deal>,
    pub specs: HashMap<String, Spec>,
    pub prefs: Prefs,
    saved: Prefs,
    path: PathBuf,
    ticket: Option<Ticket>,
    shown: Option<Ticket>,
    bulk: Option<BulkBox>,
    bulk_last: &'static str,
    batch: Option<Batch>,
    /// Ticked rows; bulk actions then touch only these.
    ticked: HashSet<u64>,
    /// The order to send once a reverse's close has succeeded.
    after: HashMap<u64, Order>,
    pub values: HashMap<String, f64>,
    guards: bool,
    /// Loss limit and profit target as typed.
    typed: [String; 2],
    split: Option<(u64, [String; 3])>,
    history: bool,
    days: u32,
}

fn level(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', "");
    if t.is_empty() {
        return Some(0.0);
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)
}

fn money(v: f64) -> String {
    format!("{v:+.2}")
}

impl Trading {
    /// The message for one answered request (a bulk action speaks once, at its end),
    /// and the order that waited for it.
    pub fn answered(&mut self, id: u64, ok: bool, why: &str) -> (Option<String>, Option<Order>) {
        let next = self.after.remove(&id).filter(|_| ok);
        if let Some(b) = self.batch.as_mut().filter(|b| b.left.contains(&id)) {
            b.left.remove(&id);
            if !ok {
                b.failed += 1;
                b.why = why.to_string();
            }
            if !b.left.is_empty() || next.is_some() {
                return (None, next);
            }
            let done = format!("{} of {} done", b.total - b.failed, b.total);
            let text = if b.failed == 0 { done } else { openview::errors::ORDER.report(&format!("{done}; {}", b.why)) };
            self.batch = None;
            return (Some(text), next);
        }
        (Some(if ok { "Order done".to_string() } else { openview::errors::ORDER.report(why) }), next)
    }

    fn rules_on(&self) -> bool {
        self.account.as_ref().is_some_and(|a| a.login != 0 && a.login == self.prefs.rules_login)
    }

    /// True for the rest of the broker day after the loss limit fired.
    pub fn locked(&self) -> bool {
        self.rules_on() && self.account.as_ref().is_some_and(|a| a.day != 0 && a.day == self.prefs.locked_day)
    }

    pub fn load(state: &std::path::Path) -> Trading {
        let path = state.with_file_name("trade.json");
        let prefs: Prefs = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Trading { saved: prefs.clone(), prefs, path, days: 30, ..Default::default() }
    }

    pub fn save(&mut self) {
        if self.prefs == self.saved {
            return;
        }
        self.saved = self.prefs.clone();
        let _ = std::fs::write(&self.path, serde_json::to_vec_pretty(&self.prefs).unwrap_or_default());
    }

    pub fn one_click(&self) -> bool {
        self.account.as_ref().is_some_and(|a| a.login != 0 && a.login == self.prefs.one_click_login)
    }

    pub fn set_one_click(&mut self, on: bool) {
        self.prefs.one_click_login = if on { self.account.as_ref().map_or(0, |a| a.login) } else { 0 };
    }

    /// Why no order can be sent right now.
    pub fn blocked(&self) -> Option<&'static str> {
        match &self.account {
            None => Some("MetaTrader 5 is not connected."),
            Some(a) if !a.trade_allowed => Some("Turn on Algo Trading in MetaTrader 5 (the button in its top bar)."),
            _ => None,
        }
    }

    pub fn volume_for(&self, symbol: &str) -> f64 {
        self.specs.get(symbol).map_or(self.prefs.lots, |s| s.clamp(self.prefs.lots))
    }
}

impl App {
    fn say(&mut self, text: String) {
        self.toast = Some((text, Instant::now()));
    }

    pub(super) fn traded(&mut self, id: u64, ok: bool, why: &str) {
        let (text, next) = self.trade.answered(id, ok, why);
        if let Some(text) = text {
            self.say(text);
        }
        if let Some(order) = next {
            if self.trade.locked() {
                self.trade.batch = None;
                self.say(openview::errors::ORDER.report("closed, but not reopened: the daily loss limit is reached"));
                return;
            }
            if let Some(id) = self.feeds.order(order) {
                if let Some(b) = &mut self.trade.batch {
                    b.left.insert(id);
                }
            }
        }
    }

    /// Daily loss limit, profit target and split take profits. They act only while
    /// OpenView is open and MetaTrader accepts orders.
    pub(super) fn guard(&mut self) {
        if self.trade.blocked().is_some() || !self.trade.rules_on() {
            return;
        }
        let Some(a) = self.trade.account.clone() else { return };
        let floating: f64 = self.trade.positions.iter().map(|p| p.profit + p.swap).sum();
        let everything: Vec<u64> = self.trade.positions.iter().map(|p| p.ticket).collect();
        let loss = self.trade.prefs.loss_limit;
        if loss > 0.0 && a.day != 0 && a.day != self.trade.prefs.locked_day && a.day_closed + floating <= -loss {
            self.trade.prefs.locked_day = a.day;
            self.trade.prefs.splits.clear();
            self.trade.ticket = None;
            self.trade.after.clear();
            self.close_many(&everything);
            self.say(format!("Daily loss limit reached: closing {} position(s). No new trades today.", everything.len()));
            return;
        }
        let target = self.trade.prefs.profit_target;
        if target > 0.0 && !everything.is_empty() && floating >= target {
            // One shot: set it again for another round.
            self.trade.prefs.profit_target = 0.0;
            self.trade.prefs.splits.clear();
            self.close_many(&everything);
            self.say(format!("Profit target reached: closing {} position(s).", everything.len()));
            return;
        }
        let mut orders = Vec::new();
        for p in &self.trade.positions {
            let spec = self.trade.specs.get(&p.symbol).cloned().unwrap_or_default();
            if let Some(s) = self.trade.prefs.splits.get_mut(&p.ticket) {
                if let Some(volume) = split_due(p, s, &spec) {
                    orders.push(Order::Close { ticket: p.ticket, volume });
                }
            }
        }
        for o in orders {
            self.send_order(o);
        }
    }

    fn close_many(&mut self, tickets: &[u64]) {
        let ids: HashSet<u64> = tickets.iter().filter_map(|&ticket| self.feeds.order(Order::Close { ticket, volume: 0.0 })).collect();
        if !ids.is_empty() {
            self.trade.batch = Some(Batch { total: ids.len(), left: ids, failed: 0, why: String::new() });
        }
    }

    fn send_order(&mut self, order: Order) -> String {
        if matches!(order, Order::Market { .. }) && self.trade.locked() {
            let text = openview::errors::ORDER.report("the daily loss limit is reached; no new trades today");
            self.say(text.clone());
            return text;
        }
        // The terminal may have dropped since the box was opened.
        let text = match self.trade.blocked() {
            Some(why) => openview::errors::ORDER.report(why),
            None => match self.feeds.order(order) {
                Some(_) => "Order sent to MetaTrader".to_string(),
                None => openview::errors::ORDER.report("MetaTrader 5 is not available here"),
            },
        };
        self.say(text.clone());
        text
    }

    /// Turn a wish into an order: sent at once with one-click on, else confirmed on screen.
    pub(super) fn request(&mut self, ask: Ask) -> Result<String, String> {
        if let Some(why) = self.trade.blocked() {
            let text = openview::errors::ORDER.report(why);
            self.say(text.clone());
            return Err(text);
        }
        let find = |id: u64| self.trade.positions.iter().find(|p| p.ticket == id).cloned().ok_or_else(|| openview::errors::ORDER.text("no such position"));
        if matches!(ask, Ask::Open { .. }) && self.trade.locked() {
            let text = openview::errors::ORDER.report("the daily loss limit is reached; no new trades today");
            self.say(text.clone());
            return Err(text);
        }
        let (order, title, volume, sl, tp) = match ask {
            Ask::Open { symbol, buy } => {
                let v = self.trade.volume_for(&symbol);
                let title = format!("{} {symbol} at market", if buy { "Buy" } else { "Sell" });
                (Order::Market { symbol, buy, volume: v, sl: 0.0, tp: 0.0 }, title, v, 0.0, 0.0)
            }
            Ask::Close(ticket) => {
                let p = find(ticket)?;
                let title = format!("Close {} {} {}", if p.buy { "buy" } else { "sell" }, p.volume, p.symbol);
                (Order::Close { ticket, volume: 0.0 }, title, p.volume, 0.0, 0.0)
            }
            Ask::Modify { ticket, sl, tp } => {
                let p = find(ticket)?;
                (Order::Modify { ticket, sl, tp }, format!("Change stops on {}", p.symbol), p.volume, sl, tp)
            }
        };
        if self.trade.one_click() {
            return Ok(self.send_order(order));
        }
        let text = |v: f64| if v > 0.0 { price(v) } else { String::new() };
        self.trade.ticket = Some(Ticket { order, title, sl: text(sl), tp: text(tp), volume });
        Ok("waiting for your confirmation on screen".into())
    }

    fn open_bulk(&mut self, kind: Bulk) {
        let tickets = pick(&self.trade.positions, kind, &self.trade.ticked);
        // Stop prices belong to one symbol.
        let shown = self.state.layout.panes[self.active].symbol.name.clone();
        let symbol = (kind == Bulk::Stops)
            .then(|| self.trade.positions.iter().find(|p| p.symbol == shown).or(self.trade.positions.first()).map(|p| p.symbol.clone()))
            .flatten();
        self.trade.bulk = Some(BulkBox { kind, tickets, symbol, side: None, sl: String::new(), tp: String::new() });
    }

    /// One confirmation for many positions. It is asked even with one-click on.
    pub(super) fn bulk_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let t = motion::presence(ctx, egui::Id::unique("bulk-t"), self.trade.bulk.is_some());
        if t <= 0.0 {
            return;
        }
        let Some(mut b) = self.trade.bulk.take() else {
            let title = self.trade.bulk_last;
            dialog(ctx, title, "bulk", t, Align2::CENTER_CENTER, 0.0, &mut true, |ui| {
                ui.set_width(330.0);
                ui.label(" ");
            });
            return;
        };
        let title = b.kind.name();
        self.trade.bulk_last = title;
        let account = self.trade.account.clone().unwrap_or_default();
        let positions = self.trade.positions.clone();
        let (mut open, mut confirm, mut cancel) = (true, false, false);
        let mut chosen: Vec<Position> = Vec::new();
        dialog(ctx, title, "bulk", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            ui.set_width(330.0);
            let kind = if account.demo { "Demo account" } else { "REAL ACCOUNT: real money" };
            ui.label(RichText::new(format!("{}  {kind}", icon::WARNING_CIRCLE)).color(if account.demo { pal.mute } else { pal.down }).font(bold(12.0)));
            let mut symbols: Vec<String> = positions.iter().map(|p| p.symbol.clone()).collect();
            symbols.sort_unstable();
            symbols.dedup();
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("bulk-symbol").selected_text(b.symbol.clone().unwrap_or_else(|| "All symbols".into())).show_ui(ui, |ui| {
                    if b.kind != Bulk::Stops {
                        ui.selectable_value(&mut b.symbol, None, "All symbols");
                    }
                    for s in symbols {
                        ui.selectable_value(&mut b.symbol, Some(s.clone()), s);
                    }
                });
                for (side, label) in [(None, "Both"), (Some(true), "Buys"), (Some(false), "Sells")] {
                    ui.selectable_value(&mut b.side, side, label);
                }
            });
            if b.kind == Bulk::Stops {
                for (name, text) in [("Stop loss", &mut b.sl), ("Take profit", &mut b.tp)] {
                    ui.horizontal(|ui| {
                        ui.add_sized([100.0, 22.0], egui::Label::new(name));
                        ui.add(egui::TextEdit::singleline(text).hint_text("keep as is").desired_width(150.0));
                    });
                }
            }
            chosen = positions
                .iter()
                .filter(|p| b.tickets.contains(&p.ticket) && b.symbol.as_ref().is_none_or(|s| *s == p.symbol) && b.side.is_none_or(|s| s == p.buy))
                .cloned()
                .collect();
            let total: f64 = chosen.iter().map(|p| p.profit + p.swap).sum();
            ui.label(RichText::new(format!("{} position(s), now {} {}", chosen.len(), money(total), account.currency)).font(bold(13.0)));
            if b.kind == Bulk::Reverse {
                ui.label(RichText::new("Each one is closed, then opened the other way with the same volume and no stops.").size(11.0));
            }
            if b.kind == Bulk::Breakeven {
                ui.label(RichText::new("Stops move to the entry price. Only positions in profit can take it.").size(11.0));
            }
            let ok = !chosen.is_empty() && level(&b.sl).is_some() && level(&b.tp).is_some() && (b.kind != Bulk::Stops || !(b.sl.trim().is_empty() && b.tp.trim().is_empty()));
            ui.horizontal(|ui| {
                confirm = ui.add_enabled(ok, egui::Button::new(RichText::new(format!("{}  Confirm", icon::CHECK)).color(pal.on)).fill(pal.accent).min_size(vec2(130.0, 30.0))).clicked();
                cancel = ui.add(egui::Button::new("Cancel").min_size(vec2(90.0, 30.0))).clicked();
            });
        });
        if confirm {
            self.send_bulk(&chosen, b.kind, &b.sl, &b.tp);
        } else if !cancel && open {
            self.trade.bulk = Some(b);
        }
    }

    fn send_bulk(&mut self, chosen: &[Position], kind: Bulk, sl: &str, tp: &str) {
        if let Some(why) = self.trade.blocked() {
            self.say(openview::errors::ORDER.report(why));
            return;
        }
        if kind == Bulk::Reverse && self.trade.locked() {
            self.say(openview::errors::ORDER.report("the daily loss limit is reached; no new trades today"));
            return;
        }
        let keep = |text: &str, old: f64| if text.trim().is_empty() { old } else { level(text).unwrap_or(old) };
        let mut ids = HashSet::new();
        let mut skipped = 0;
        for p in chosen {
            let order = match kind {
                Bulk::Stops => Order::Modify { ticket: p.ticket, sl: keep(sl, p.sl), tp: keep(tp, p.tp) },
                Bulk::Breakeven => Order::Modify { ticket: p.ticket, sl: p.open, tp: p.tp },
                Bulk::Half => {
                    let spec = self.trade.specs.get(&p.symbol).cloned().unwrap_or_default();
                    let Some(volume) = half(p.volume, &spec) else {
                        skipped += 1;
                        continue;
                    };
                    Order::Close { ticket: p.ticket, volume }
                }
                _ => Order::Close { ticket: p.ticket, volume: 0.0 },
            };
            if let Some(id) = self.feeds.order(order) {
                ids.insert(id);
                if kind == Bulk::Reverse {
                    self.trade.after.insert(id, Order::Market { symbol: p.symbol.clone(), buy: !p.buy, volume: p.volume, sl: 0.0, tp: 0.0 });
                }
            }
        }
        let note = if skipped > 0 { format!(", {skipped} too small to halve") } else { String::new() };
        self.say(format!("{} request(s) sent to MetaTrader{note}", ids.len()));
        // A reverse counts its close and its new order.
        let total = if kind == Bulk::Reverse { ids.len() * 2 } else { ids.len() };
        if !ids.is_empty() {
            self.trade.batch = Some(Batch { total, left: ids, failed: 0, why: String::new() });
        }
    }

    /// Daily loss limit and profit target.
    pub(super) fn guard_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let t = motion::presence(ctx, egui::Id::unique("guards-t"), self.trade.guards);
        if t <= 0.0 {
            return;
        }
        let account = self.trade.account.clone().unwrap_or_default();
        let on = self.trade.rules_on();
        let (loss, target, locked) = (self.trade.prefs.loss_limit, self.trade.prefs.profit_target, self.trade.locked());
        let typed = &mut self.trade.typed;
        let (mut open, mut set, mut off) = (true, false, false);
        dialog(ctx, "Auto close", "guards", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new(format!("{}  These work only while OpenView is open and connected.", icon::WARNING)).color(pal.down).size(11.5));
            let [first, second] = typed;
            for (name, explain, text) in [
                ("Daily loss limit", "When today's closed and open result together lose this much, every position is closed and no new trade can be opened until the broker's next day.", first),
                ("Profit target", "When the open positions together gain this much, every position is closed. It fires once.", second),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized([120.0, 22.0], egui::Label::new(name));
                    ui.add(egui::TextEdit::singleline(text).hint_text("off").desired_width(120.0));
                    ui.label(account.currency.as_str());
                    help(ui, explain);
                });
            }
            let now = |v: f64| if on && v > 0.0 { format!("{v:.2}") } else { "off".into() };
            ui.label(RichText::new(format!("Now: loss limit {}, profit target {}{}", now(loss), now(target), if locked { ". Locked for today." } else { "" })).size(11.5));
            let ok = level(&typed[0]).is_some() && level(&typed[1]).is_some() && account.login != 0 && !locked;
            ui.horizontal(|ui| {
                set = ui.add_enabled(ok, egui::Button::new(RichText::new("Turn on").color(pal.on)).fill(pal.accent)).clicked();
                off = ui.add_enabled(!locked && on, egui::Button::new("Turn off")).clicked();
            });
        });
        if set {
            self.trade.prefs.rules_login = account.login;
            self.trade.prefs.loss_limit = level(&self.trade.typed[0]).unwrap_or(0.0);
            self.trade.prefs.profit_target = level(&self.trade.typed[1]).unwrap_or(0.0);
        }
        if off {
            self.trade.prefs.loss_limit = 0.0;
            self.trade.prefs.profit_target = 0.0;
        }
        self.trade.guards = open && !set;
    }

    /// Three take-profit levels for one position, each closing a third.
    pub(super) fn split_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let t = motion::presence(ctx, egui::Id::unique("split-t"), self.trade.split.is_some());
        if t <= 0.0 {
            return;
        }
        let Some((ticket, mut text)) = self.trade.split.take() else { return };
        let Some(p) = self.trade.positions.iter().find(|p| p.ticket == ticket).cloned() else { return };
        let armed = self.trade.prefs.splits.get(&ticket).map_or(0, |s| s.levels.len());
        let (mut open, mut set, mut off) = (true, false, false);
        let mut levels = Vec::new();
        dialog(ctx, &format!("Split take profit on {}", p.symbol), "split", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            ui.set_width(320.0);
            ui.label(RichText::new(format!("{}  Works only while OpenView is open.", icon::WARNING)).color(pal.down).size(11.5));
            ui.label(RichText::new(format!("{} {} lots, price now {}. Each level closes a third; the last closes the rest.", if p.buy { "Buy" } else { "Sell" }, p.volume, price(p.now))).size(11.5));
            for (k, text) in text.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized([60.0, 22.0], egui::Label::new(format!("TP{}", k + 1)));
                    ui.add(egui::TextEdit::singleline(text).hint_text("price").desired_width(150.0));
                });
            }
            levels = text.iter().filter(|t| !t.trim().is_empty()).map(|t| level(t).unwrap_or(0.0)).collect();
            // Every level must still lie ahead, each further than the one before.
            let ahead = |a: f64, b: f64| if p.buy { b > a } else { b < a && b > 0.0 };
            let ok = !levels.is_empty() && ahead(p.now, levels[0]) && levels.windows(2).all(|w| ahead(w[0], w[1]));
            if armed > 0 {
                ui.label(RichText::new(format!("On now with {armed} level(s) left.")).size(11.5));
            }
            ui.horizontal(|ui| {
                set = ui.add_enabled(ok, egui::Button::new(RichText::new("Turn on").color(pal.on)).fill(pal.accent)).clicked();
                off = ui.add_enabled(armed > 0, egui::Button::new("Turn off")).clicked();
            });
        });
        if set {
            let login = self.trade.account.as_ref().map_or(0, |a| a.login);
            if login != self.trade.prefs.rules_login {
                // Rules of another account do not carry over.
                self.trade.prefs.rules_login = login;
                self.trade.prefs.loss_limit = 0.0;
                self.trade.prefs.profit_target = 0.0;
                self.trade.prefs.splits.clear();
            }
            self.trade.prefs.splits.insert(ticket, Split { volume: p.volume, levels });
        }
        if off {
            self.trade.prefs.splits.remove(&ticket);
        }
        if open && !set && !off {
            self.trade.split = Some((ticket, text));
        }
    }

    pub(super) fn ticket_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let t = motion::presence(ctx, egui::Id::unique("ticket-t"), self.trade.ticket.is_some());
        // Keep the last box so it can fade out.
        let mut ticket = match self.trade.ticket.take() {
            Some(t) => t,
            None => match self.trade.shown.take() {
                Some(t0) if t > 0.0 => {
                    self.trade.shown = Some(t0);
                    let s = self.trade.shown.as_ref().map(|s| s.title.clone()).unwrap_or_default();
                    dialog(ctx, &s, "ticket", t, Align2::CENTER_CENTER, 0.0, &mut true, |ui| {
                        ui.set_width(300.0);
                        ui.label(" ");
                    });
                    return;
                }
                _ => return,
            },
        };
        let account = self.trade.account.clone().unwrap_or_default();
        let symbol = match &ticket.order {
            Order::Market { symbol, .. } => symbol.clone(),
            Order::Close { ticket: id, .. } | Order::Modify { ticket: id, .. } => self.trade.positions.iter().find(|p| p.ticket == *id).map(|p| p.symbol.clone()).unwrap_or_default(),
        };
        let spec = self.trade.specs.get(&symbol).cloned().unwrap_or_default();
        let quote = self.books.get(&Symbol::new(Source::Mt5, &symbol)).copied();
        let (mut open, mut confirm, mut cancel) = (true, false, false);
        let per_unit = self.trade.values.get(&symbol).copied().unwrap_or(0.0);
        let risk = &mut self.trade.prefs.risk;
        dialog(ctx, &ticket.title, "ticket", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            ui.set_width(300.0);
            let kind = if account.demo { "Demo account" } else { "REAL ACCOUNT: real money" };
            let color = if account.demo { pal.mute } else { pal.down };
            ui.label(RichText::new(format!("{}  {kind}  ({} on {})", icon::WARNING_CIRCLE, account.login, account.server)).color(color).font(bold(12.0)));
            if let Some((bid, ask)) = quote {
                ui.label(RichText::new(format!("Bid {}   Ask {}", price(bid), price(ask))).font(mono(12.0)));
            }
            let row = |ui: &mut egui::Ui, name: &str, text: &mut String| {
                ui.horizontal(|ui| {
                    ui.add_sized([100.0, 22.0], egui::Label::new(name));
                    ui.add(egui::TextEdit::singleline(text).hint_text("none").desired_width(150.0));
                });
            };
            if !matches!(ticket.order, Order::Modify { .. }) {
                ui.horizontal(|ui| {
                    ui.add_sized([100.0, 22.0], egui::Label::new("Volume (lots)"));
                    let step = if spec.step > 0.0 { spec.step } else { 0.01 };
                    ui.add(egui::DragValue::new(&mut ticket.volume).speed(step).range(step..=10_000.0).max_decimals(3));
                });
            }
            if !matches!(ticket.order, Order::Close { .. }) {
                row(ui, "Stop loss", &mut ticket.sl);
                row(ui, "Take profit", &mut ticket.tp);
            }
            let mut ok = level(&ticket.sl).is_some() && level(&ticket.tp).is_some();
            if let Order::Market { buy, .. } = ticket.order {
                ui.horizontal(|ui| {
                    ui.add_sized([100.0, 22.0], egui::Label::new("Risk % of equity"));
                    ui.add(egui::DragValue::new(risk).speed(0.1).range(0.0..=100.0).max_decimals(2));
                    help(ui, "Above 0, the volume is worked out from the stop loss so that hitting the stop loses at most this share of your equity. It rounds down. Spread, slippage and gaps can add to the loss.");
                });
                if *risk > 0.0 {
                    let entry = quote.map(|(bid, ask)| if buy { ask } else { bid });
                    let stop = level(&ticket.sl).filter(|v| *v > 0.0);
                    let volume = entry.zip(stop).filter(|(e, s)| if buy { s < e } else { s > e }).and_then(|(e, s)| risk_volume(account.equity, *risk, e - s, per_unit, &spec));
                    match volume {
                        Some(v) => {
                            ticket.volume = v;
                            ui.label(RichText::new(format!("Volume {v} lots")).font(bold(12.5)));
                        }
                        None => {
                            ok = false;
                            ui.label(RichText::new("Type a stop loss on the losing side, far enough for at least the smallest volume.").size(11.0).color(pal.down));
                        }
                    }
                }
            }
            ui.horizontal(|ui| {
                confirm = ui.add_enabled(ok, egui::Button::new(RichText::new(format!("{}  Confirm", icon::CHECK)).color(pal.on)).fill(pal.accent).min_size(vec2(130.0, 30.0))).clicked();
                cancel = ui.add(egui::Button::new("Cancel").min_size(vec2(90.0, 30.0))).clicked();
            });
        });
        if confirm {
            let (sl, tp) = (level(&ticket.sl).unwrap_or(0.0), level(&ticket.tp).unwrap_or(0.0));
            let order = match ticket.order.clone() {
                Order::Market { symbol, buy, .. } => {
                    let volume = if spec.name.is_empty() { ticket.volume } else { spec.clamp(ticket.volume) };
                    self.trade.prefs.lots = volume;
                    Order::Market { symbol, buy, volume, sl, tp }
                }
                // The whole position unless a smaller volume was typed.
                Order::Close { ticket: id, .. } => {
                    let held = self.trade.positions.iter().find(|p| p.ticket == id).map_or(0.0, |p| p.volume);
                    Order::Close { ticket: id, volume: if ticket.volume < held { ticket.volume } else { 0.0 } }
                }
                Order::Modify { ticket: id, .. } => Order::Modify { ticket: id, sl, tp },
            };
            self.send_order(order);
        }
        if confirm || cancel || !open {
            self.trade.shown = Some(ticket);
        } else {
            self.trade.ticket = Some(ticket);
        }
    }

    /// The bottom panel, as MetaTrader's Toolbox: open positions and past deals.
    pub(super) fn trade_panel(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let account = self.trade.account.clone();
        ui.horizontal(|ui| {
            if ui.selectable_label(!self.trade.history, format!("{}  Positions {}", icon::BRIEFCASE, self.trade.positions.len())).clicked() {
                self.trade.history = false;
            }
            if ui.selectable_label(self.trade.history, format!("{}  History", icon::CLOCK_COUNTER_CLOCKWISE)).clicked() {
                self.trade.history = true;
            }
            if self.trade.history {
                let before = self.trade.days;
                for (days, label) in [(1, "Today"), (7, "Week"), (30, "Month"), (365, "Year")] {
                    ui.selectable_value(&mut self.trade.days, days, label);
                }
                if before != self.trade.days {
                    self.feeds.history(self.trade.days);
                }
            }
            ui.separator();
            match &account {
                Some(a) => {
                    let kind = if a.demo { "Demo" } else { "REAL" };
                    ui.label(RichText::new(format!("{kind}  Balance {:.2}  Equity {:.2}  Free {:.2} {}", a.balance, a.equity, a.free, a.currency)).font(mono(11.5)));
                    ui.label(RichText::new(money(a.profit)).font(mono(11.5)).color(if a.profit >= 0.0 { pal.up } else { pal.down }));
                    let mut on = self.trade.one_click();
                    if ui.checkbox(&mut on, "One-click").on_hover_text("Orders go at once, without the confirmation box. Switches off when the MetaTrader account changes.").changed() {
                        self.trade.set_one_click(on);
                    }
                }
                None => {
                    ui.label(RichText::new("MetaTrader 5 not connected").color(pal.mute));
                }
            }
            if let Some(why) = account.as_ref().and(self.trade.blocked()) {
                ui.label(RichText::new(why).size(11.5).color(pal.down));
            }
        });
        if !self.trade.history {
            let mut bulk = None;
            ui.horizontal_wrapped(|ui| {
                for (kind, glyph, label) in Bulk::ALL {
                    let any = !pick(&self.trade.positions, kind, &self.trade.ticked).is_empty();
                    if ui.add_enabled(any, egui::Button::new(format!("{glyph}  {label}"))).clicked() {
                        bulk = Some(kind);
                    }
                }
                ui.separator();
                let armed = self.trade.rules_on() && (self.trade.prefs.loss_limit > 0.0 || self.trade.prefs.profit_target > 0.0);
                let label = if self.trade.locked() { "Locked today" } else if armed { "Auto close on" } else { "Auto close" };
                if ui.add_enabled(self.trade.account.is_some(), egui::Button::new(format!("{}  {label}", icon::SHIELD_CHECK)).selected(armed)).on_hover_text("Daily loss limit and profit target").clicked() {
                    self.trade.guards = true;
                    let text = |v: f64| if v > 0.0 && self.trade.rules_on() { v.to_string() } else { String::new() };
                    self.trade.typed = [text(self.trade.prefs.loss_limit), text(self.trade.prefs.profit_target)];
                }
                let ticked = self.trade.ticked.len();
                if ticked > 0 {
                    ui.label(RichText::new(format!("Only the {ticked} ticked")).size(11.5).color(pal.accent));
                }
            });
            if let Some(kind) = bulk {
                self.open_bulk(kind);
            }
        }
        ui.separator();
        let mut ask = None;
        let mut show = None;
        let mut one = None;
        let mut splitting = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if self.trade.history {
                egui::Grid::new("deals").num_columns(6).striped(true).spacing([18.0, 4.0]).show(ui, |ui| {
                    for head in ["Time", "Symbol", "Side", "Volume", "Price", "Profit"] {
                        ui.label(RichText::new(head).size(11.0).color(pal.mute));
                    }
                    ui.end_row();
                    for d in self.trade.deals.iter().rev() {
                        let when = chrono::DateTime::from_timestamp(d.time, 0).map(|t| t.format("%d %b %H:%M").to_string()).unwrap_or_default();
                        let side = format!("{} {}", if d.buy { "Buy" } else { "Sell" }, if d.entry { "in" } else { "out" });
                        let total = d.profit + d.commission + d.swap;
                        for cell in [when, d.symbol.clone(), side, format!("{}", d.volume), price(d.price)] {
                            ui.label(RichText::new(cell).font(mono(11.5)));
                        }
                        ui.label(RichText::new(money(total)).font(mono(11.5)).color(if total >= 0.0 { pal.up } else { pal.down }));
                        ui.end_row();
                    }
                });
            } else if self.trade.positions.is_empty() {
                ui.label(RichText::new("No open positions. Pick a MetaTrader symbol and press Buy or Sell on the chart.").color(pal.mute));
            } else {
                egui::Grid::new("positions").num_columns(9).striped(true).spacing([18.0, 4.0]).show(ui, |ui| {
                    for head in ["", "Symbol", "Side", "Volume", "Open", "Stop / Target", "Now", "Profit", ""] {
                        ui.label(RichText::new(head).size(11.0).color(pal.mute));
                    }
                    ui.end_row();
                    for p in &self.trade.positions {
                        let mut on = self.trade.ticked.contains(&p.ticket);
                        if ui.checkbox(&mut on, "").changed() {
                            if on {
                                self.trade.ticked.insert(p.ticket);
                            } else {
                                self.trade.ticked.remove(&p.ticket);
                            }
                        }
                        if ui.link(&p.symbol).on_hover_text("Show on the chart").clicked() {
                            show = Some(p.symbol.clone());
                        }
                        ui.label(RichText::new(if p.buy { "Buy" } else { "Sell" }).color(if p.buy { pal.up } else { pal.down }));
                        let or_dash = |v: f64| if v > 0.0 { price(v) } else { "-".into() };
                        for cell in [format!("{}", p.volume), price(p.open), format!("{} / {}", or_dash(p.sl), or_dash(p.tp)), price(p.now)] {
                            ui.label(RichText::new(cell).font(mono(11.5)));
                        }
                        ui.label(RichText::new(money(p.profit + p.swap)).font(mono(11.5)).color(if p.profit + p.swap >= 0.0 { pal.up } else { pal.down }));
                        ui.horizontal(|ui| {
                            if ui.small_button(icon::PENCIL_SIMPLE).on_hover_text("Stop loss and take profit").clicked() {
                                ask = Some(Ask::Modify { ticket: p.ticket, sl: p.sl, tp: p.tp });
                            }
                            let spec = self.trade.specs.get(&p.symbol).cloned().unwrap_or_default();
                            if ui.add_enabled(half(p.volume, &spec).is_some(), egui::Button::new(icon::DIVIDE).small()).on_hover_text("Close half").clicked() {
                                one = Some((Bulk::Half, p.ticket));
                            }
                            if ui.small_button(icon::ARROWS_LEFT_RIGHT).on_hover_text("Reverse").clicked() {
                                one = Some((Bulk::Reverse, p.ticket));
                            }
                            let armed = self.trade.prefs.splits.contains_key(&p.ticket);
                            if ui.add(egui::Button::new(icon::STAIRS).small().selected(armed)).on_hover_text("Split take profit").clicked() {
                                splitting = Some(p.ticket);
                            }
                            if ui.small_button(icon::X).on_hover_text("Close position").clicked() {
                                ask = Some(Ask::Close(p.ticket));
                            }
                        });
                        ui.end_row();
                    }
                });
            }
        });
        if let Some(a) = ask {
            // Editing stops always opens the box, one-click or not.
            if let Ask::Modify { ticket, sl, tp } = a {
                let symbol = self.trade.positions.iter().find(|p| p.ticket == ticket).map(|p| p.symbol.clone()).unwrap_or_default();
                let text = |v: f64| if v > 0.0 { price(v) } else { String::new() };
                self.trade.ticket = Some(Ticket { order: Order::Modify { ticket, sl, tp }, title: format!("Change stops on {symbol}"), sl: text(sl), tp: text(tp), volume: 0.0 });
            } else {
                let _ = self.request(a);
            }
        }
        if let Some((kind, ticket)) = one {
            self.trade.bulk = Some(BulkBox { kind, tickets: vec![ticket], symbol: None, side: None, sl: String::new(), tp: String::new() });
        }
        if let Some(ticket) = splitting {
            self.trade.split = Some((ticket, Default::default()));
        }
        if let Some(s) = show {
            self.set_symbol(Symbol::new(Source::Mt5, &s));
        }
    }

    pub(super) fn account_text(&self) -> String {
        let Some(a) = &self.trade.account else { return "MetaTrader 5 is not connected".into() };
        let mut out = format!(
            "{} account {} on {}: balance {:.2} equity {:.2} free margin {:.2} {}\nagent trading {}",
            if a.demo { "demo" } else { "REAL" },
            a.login,
            a.server,
            a.balance,
            a.equity,
            a.free,
            a.currency,
            if self.trade.prefs.agent_trade { "allowed" } else { "not allowed" },
        );
        out += "\nopen positions:";
        for p in &self.trade.positions {
            out += &format!("\n#{} {} {} {} at {} sl {} tp {} profit {:.2}", p.ticket, if p.buy { "buy" } else { "sell" }, p.volume, p.symbol, price(p.open), price(p.sl), price(p.tp), p.profit);
        }
        out += "\nrecent deals:";
        for d in self.trade.deals.iter().rev().take(20) {
            out += &format!("\n{} {} {} {} at {} profit {:.2}", if d.buy { "buy" } else { "sell" }, if d.entry { "in" } else { "out" }, d.volume, d.symbol, price(d.price), d.profit);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(ticket: u64, profit: f64, swap: f64) -> Position {
        Position { ticket, profit, swap, buy: true, volume: 0.3, open: 100.0, now: 100.0 + profit, ..Position::default() }
    }
    fn spec() -> Spec {
        Spec { min: 0.01, max: 50.0, step: 0.01, ..Spec::default() }
    }

    #[test]
    fn bulk_picks_by_profit_after_swap_and_ticks() {
        let all = [p(1, 5.0, 0.0), p(2, 1.0, -3.0), p(3, 0.0, 0.0)];
        let none = HashSet::new();
        assert_eq!(pick(&all, Bulk::CloseProfit, &none), [1]);
        assert_eq!(pick(&all, Bulk::CloseLoss, &none), [2]);
        assert_eq!(pick(&all, Bulk::CloseAll, &none), [1, 2, 3]);
        assert_eq!(pick(&all, Bulk::Breakeven, &none), [1, 2]);
        assert_eq!(pick(&all, Bulk::CloseAll, &HashSet::from([3])), [3]);
        // A ticked position that has since closed does not limit the rest to nothing.
        assert_eq!(pick(&all, Bulk::CloseAll, &HashSet::from([9])), [1, 2, 3]);
    }

    #[test]
    fn halves_and_risk_sizes_round_down() {
        assert_eq!(half(0.03, &spec()), Some(0.01));
        assert_eq!(half(0.01, &spec()), None);
        // 1% of 10 000 is 100; a 2.0 stop at 100 per unit loses 200 per lot.
        assert_eq!(risk_volume(10_000.0, 1.0, 2.0, 100.0, &spec()), Some(0.5));
        assert_eq!(risk_volume(10_000.0, 1.0, 3.0, 100.0, &spec()), Some(0.33));
        assert_eq!(risk_volume(10.0, 1.0, 3.0, 100.0, &spec()), None);
        assert_eq!(risk_volume(10_000.0, 1.0, 0.0, 100.0, &spec()), None);
    }

    #[test]
    fn split_levels_fire_once_in_order() {
        let mut s = Split { volume: 0.3, levels: vec![101.0, 102.0, 103.0] };
        let mut at = p(1, 0.0, 0.0);
        assert_eq!(split_due(&at, &mut s, &spec()), None);
        at.now = 101.5;
        assert_eq!(split_due(&at, &mut s, &spec()), Some(0.1));
        assert_eq!(split_due(&at, &mut s, &spec()), None);
        at.now = 110.0;
        at.volume = 0.2;
        assert_eq!(split_due(&at, &mut s, &spec()), Some(0.1));
        assert_eq!(split_due(&at, &mut s, &spec()), Some(0.0));
        assert_eq!(split_due(&at, &mut s, &spec()), None);
    }
}
