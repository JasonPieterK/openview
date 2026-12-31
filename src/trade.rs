//! Trading through MetaTrader 5: the order box, positions, history and the safety switches.

use super::*;
use serde_json::Value;
use std::collections::HashSet;
use openview::mt5::{Account, By, Deal, Gate, Order, Position, Resting, Spec, Switches, MAGIC};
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
    /// Stops are typed as profit or loss in account money, not as prices.
    in_money: bool,
    /// The largest volume the local agent may ask for in one order.
    pub agent_max_lots: f64,
    /// In a bulk box, the amount is for each position and not for all together.
    per_position: bool,
    /// Whether OpenView reads MetaTrader's charts, and whether it may trade there.
    pub mt5: Switches,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
struct Split {
    volume: f64,
    levels: Vec<f64>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { one_click_login: 0, agent_trade: false, lots: 0.01, panel: true, rules_login: 0, loss_limit: 0.0, profit_target: 0.0, locked_day: 0, splits: BTreeMap::new(), risk: 0.0, in_money: true, agent_max_lots: 0.1, per_position: false, mt5: Switches::default() }
    }
}

/// What a chart or a row asks for.
pub(crate) enum Ask {
    /// `volume` is given only by the agent. `sl` and `tp` are prices, 0 for none.
    Open { symbol: String, buy: bool, volume: Option<f64>, sl: f64, tp: f64 },
    Pending { symbol: String, buy: bool, stop: bool, volume: f64, price: f64, sl: f64, tp: f64 },
    Cancel(u64),
    /// Another price for a waiting order, which may turn from a limit into a stop order.
    Move { ticket: u64, price: f64, stop: bool },
    Close(u64),
    /// Close it and open the same volume the other way.
    Reverse(u64),
    Modify { ticket: u64, sl: f64, tp: f64 },
    /// One stop loss or take profit price for several positions; None keeps each one's own.
    Stops { tickets: Vec<u64>, sl: Option<f64>, tp: Option<f64> },
}

/// An order waiting for the person's yes.
struct Ticket {
    order: Order,
    title: String,
    /// Stop loss and take profit as typed; empty means none.
    sl: String,
    tp: String,
    volume: f64,
    /// Whether `sl` and `tp` are typed as money. Fixed when the box opens, so a
    /// price is never read as an amount.
    in_money: bool,
    /// The volume was asked for, so risk sizing must not replace it.
    fixed: bool,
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
    /// What it did to a position.
    fn done(self) -> &'static str {
        match self {
            Bulk::CloseAll | Bulk::CloseProfit | Bulk::CloseLoss => "closed",
            Bulk::Half => "halved",
            Bulk::Reverse => "reversed",
            Bulk::Breakeven | Bulk::Stops => "changed",
        }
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
    /// Whether `sl` and `tp` are typed as money.
    in_money: bool,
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
pub(super) fn risk_volume(equity: f64, percent: f64, distance: f64, per_unit: f64, spec: &Spec) -> Option<f64> {
    let loss = distance.abs() * per_unit;
    if !(equity > 0.0 && percent > 0.0 && loss > 0.0 && loss.is_finite()) {
        return None;
    }
    let step = if spec.step > 0.0 { spec.step } else { 0.01 };
    let v = ((equity * percent / 100.0 / loss / step + 1e-9).floor() * step * 1e8).round() / 1e8;
    (v >= spec.min.max(step)).then(|| if spec.max > 0.0 { v.min(spec.max) } else { v })
}

/// The price at which `volume` lots opened at `entry` win `gain` (a loss is negative).
/// None without a symbol value, or when the price would not be positive.
fn price_for(entry: f64, buy: bool, volume: f64, per_unit: f64, gain: f64, digits: u8) -> Option<f64> {
    if !(entry > 0.0 && volume > 0.0 && per_unit > 0.0 && gain.is_finite()) {
        return None;
    }
    let way = if buy { 1.0 } else { -1.0 };
    let scale = 10f64.powi(i32::from(if digits == 0 { 5 } else { digits }));
    let at = ((entry + way * gain / (per_unit * volume)) * scale).round() / scale;
    (at > 0.0).then_some(at)
}

/// What a position wins at `level`; negative is a loss.
pub(crate) fn gain_at(entry: f64, buy: bool, volume: f64, per_unit: f64, level: f64) -> f64 {
    (level - entry) * if buy { 1.0 } else { -1.0 } * volume * per_unit
}

/// A typed stop as a price. Empty is none (0); None is not usable.
/// In money, a stop loss reads as a loss unless it starts with "+" (a locked-in profit),
/// and a take profit as a profit unless it starts with "-". "0" is the open price.
#[allow(clippy::too_many_arguments)]
fn stop_price(text: &str, in_money: bool, stop: bool, entry: f64, buy: bool, volume: f64, per_unit: f64, digits: u8) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() || !in_money {
        return level(t);
    }
    let amount = openview::core::parse_money(t.trim_start_matches(['+', '-']))?;
    let loss = if stop { !t.starts_with('+') } else { t.starts_with('-') };
    price_for(entry, buy, volume, per_unit, if loss { -amount } else { amount }, digits)
}

/// The other way round: how a stop's money is written in its box.
fn money_text(gain: f64, stop: bool) -> String {
    match (stop, gain > 0.005, gain < -0.005) {
        (true, true, _) => format!("+{}", openview::core::money(gain)),
        (false, _, true) => openview::core::money(gain),
        _ => openview::core::money(gain.abs()),
    }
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
#[derive(Default)]
struct Batch {
    left: HashSet<u64>,
    /// The second halves of a reverse: the position is closed, the new one not yet open.
    reopening: HashSet<u64>,
    /// What happened to each one that worked, such as "closed".
    verb: &'static str,
    done: usize,
    /// Found as asked for already: the stops set, or the position closed.
    unchanged: usize,
    gone: usize,
    /// Left out, being too small to halve.
    small: usize,
    /// Each trade that failed, and why.
    failed: Vec<(String, String)>,
}

impl Batch {
    /// "Done: 11 changed, 1 already set", and every real failure with its trade and reason.
    fn text(&self) -> String {
        let parts: Vec<String> = [(self.done, self.verb), (self.unchanged, openview::mt5::UNCHANGED), (self.gone, openview::mt5::GONE), (self.small, "too small to halve")]
            .into_iter()
            .filter(|p| p.0 > 0)
            .map(|(n, what)| format!("{n} {what}"))
            .collect();
        let done = if parts.is_empty() { "Nothing done".to_string() } else { format!("Done: {}", parts.join(", ")) };
        if self.failed.is_empty() {
            return done;
        }
        // One reason is said once, with the trades it stopped.
        let mut why: Vec<(&str, Vec<&str>)> = Vec::new();
        for (name, reason) in &self.failed {
            match why.iter_mut().find(|w| w.0 == reason) {
                Some(w) => w.1.push(name),
                None => why.push((reason, vec![name])),
            }
        }
        let mut out = format!("{done}, {} failed", self.failed.len());
        for (reason, names) in why {
            let more = if names.len() > 4 { format!(" and {} more", names.len() - 4) } else { String::new() };
            out += &format!("\n{}{more}: {reason}", names[..names.len().min(4)].join(", "));
        }
        let text = format!("{out} [{}]", openview::errors::ORDER.code);
        openview::errors::log(&text);
        text
    }
}

/// A request not yet answered.
struct Sent {
    at: Instant,
    /// The position or order it touches; 0 for a new one.
    ticket: u64,
    /// The trade in words, for a message about it.
    name: String,
}

#[derive(Default)]
pub(super) struct Trading {
    /// The child lock is on: nobody trades, though the closing rules go on.
    pub held: bool,
    pub account: Option<Account>,
    pub positions: Vec<Position>,
    pub deals: Vec<Deal>,
    /// When the deals last arrived.
    pub deals_at: Option<Instant>,
    pub resting: Vec<Resting>,
    pub specs: HashMap<String, Spec>,
    pub prefs: Prefs,
    saved: Prefs,
    path: PathBuf,
    ticket: Option<Ticket>,
    shown: Option<Ticket>,
    bulk: Option<BulkBox>,
    bulk_last: &'static str,
    batches: Vec<Batch>,
    /// Ticked rows; bulk actions then touch only these.
    ticked: HashSet<u64>,
    /// The order to send once a reverse's close has succeeded.
    after: HashMap<u64, Order>,
    sent: HashMap<u64, Sent>,
    pub values: HashMap<String, f64>,
    pub guards: bool,
    /// Loss limit and profit target as typed.
    typed: [String; 2],
    split: Option<(u64, [String; 3])>,
    history: bool,
    days: u32,
    pub ask_one_click: bool,
}

/// A typed amount of money; empty means none.
fn amount(text: &str) -> Option<f64> {
    if text.trim().is_empty() {
        return Some(0.0);
    }
    openview::core::parse_money(text)
}

/// A typed price; empty means none.
fn level(text: &str) -> Option<f64> {
    if text.trim().is_empty() {
        return Some(0.0);
    }
    openview::core::parse_price(text)
}

/// Price or money for stops. True when the person just changed it.
fn mode_row(ui: &mut egui::Ui, in_money: &mut bool) -> bool {
    ui.horizontal(|ui| {
        let a = ui.selectable_value(in_money, true, format!("{}  Profit / loss", icon::CURRENCY_DOLLAR)).changed();
        let b = ui.selectable_value(in_money, false, format!("{}  Price", icon::TAG)).changed();
        a || b
    })
    .inner
}

/// Column widths in proportion, filling the whole line.
fn widths(all: f32, shares: &[f32]) -> Vec<f32> {
    let gaps = 8.0 * shares.len() as f32;
    let each = ((all - gaps) / shares.iter().sum::<f32>()).max(0.0);
    shares.iter().map(|s| s * each).collect()
}

/// One table line of height `h`; a column of no width is left out. A cell too narrow for its
/// text cuts it and shows the whole on hover.
fn line(ui: &mut egui::Ui, h: f32, widths: &[f32], mut cell: impl FnMut(&mut egui::Ui, usize)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), h), Layout::left_to_right(Align::Center), |ui| {
        for (k, &w) in widths.iter().enumerate() {
            if w > 0.0 {
                ui.allocate_ui_with_layout(vec2(w, h), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_size(vec2(w, h));
                    ui.set_clip_rect(ui.max_rect().expand(2.0).intersect(ui.clip_rect()));
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    cell(ui, k);
                });
            }
        }
    });
}

fn head(ui: &mut egui::Ui, pal: Palette, text: &str) {
    ui.label(RichText::new(text).font(bold(12.0)).color(pal.mute));
}

/// Height of a table row, and of the toolbar controls.
const ROW: f32 = 24.0;

/// An icon button in a row, with a name for screen readers and on hover.
fn tool(ui: &mut egui::Ui, glyph: &str, name: &str, symbol: &str, enabled: bool, selected: bool) -> bool {
    let res = ui.add_enabled(enabled, egui::Button::new(glyph).selected(selected).min_size(vec2(ROW, ROW)));
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled && ui.is_enabled(), format!("{name}, {symbol}")));
    res.on_hover_text(name).on_disabled_hover_text(name).clicked()
}

/// A muted name and its figure, as one piece that wraps as a whole.
fn figure(pal: Palette, name: &str, value: &str, color: Color32, size: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(name, 0.0, egui::TextFormat { font_id: theme::ui_font(12.0), color: pal.mute, valign: Align::Center, ..Default::default() });
    job.append(value, 5.0, egui::TextFormat { font_id: mono(size), color, valign: Align::Center, ..Default::default() });
    job
}

/// A volume with no floating-point tail: 0.1 + 0.2 reads 0.3.
pub(crate) fn lots(v: f64) -> String {
    ((v * 1e8).round() / 1e8).to_string()
}

fn when(t: i64) -> String {
    chrono::DateTime::from_timestamp(t, 0).map(|t| t.format("%d %b %H:%M").to_string()).unwrap_or_default()
}

/// A result, always with its sign.
fn money(v: f64) -> String {
    let text = openview::core::money(v);
    if v >= 0.005 { format!("+{text}") } else { text }
}

/// A result with its currency: "+$163.95", "-€45.00", "+12.00 AUD".
pub(crate) fn cash(v: f64, currency: &str) -> String {
    let text = openview::core::money(v.abs());
    let sign = match text.as_str() {
        "0.00" => "",
        _ if v > 0.0 => "+",
        _ => "-",
    };
    let mark = match currency {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" => "¥",
        "IDR" => "Rp",
        "" => "",
        other => return format!("{sign}{text} {other}"),
    };
    format!("{sign}{mark}{text}")
}

/// A stop or target with what it is worth: "3546.00 · +$163.95".
fn worth(at: f64, gain: Option<f64>, currency: &str) -> String {
    match gain {
        Some(v) => format!("{} · {}", price(at), cash(v, currency)),
        None => price(at),
    }
}

const AMBER: Color32 = Color32::from_rgb(245, 158, 11);

fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new().fill(color.gamma_multiply(0.16)).corner_radius(4).inner_margin(egui::Margin::symmetric(6, 1)).show(ui, |ui| {
        ui.label(RichText::new(text).font(bold(12.0)).color(color));
    });
}

impl Trading {
    /// The message for one answered request (a bulk action speaks once, at its end),
    /// and the order that waited for it.
    pub fn answered(&mut self, id: u64, ok: bool, why: &str) -> (Option<String>, Option<Order>) {
        let already = ok && (why == openview::mt5::UNCHANGED || why == openview::mt5::GONE);
        // A position that was closed already is not opened the other way.
        let next = self.after.remove(&id).filter(|_| ok && !already);
        let (took, name) = self.sent.remove(&id).map_or((0, String::new()), |s| (s.at.elapsed().as_millis(), s.name));
        if let Some(b) = self.batches.iter_mut().find(|b| b.left.contains(&id)) {
            b.left.remove(&id);
            if next.is_some() {
                // Its second half is still to come.
                return (None, next);
            }
            match (ok, why) {
                (true, openview::mt5::UNCHANGED) => b.unchanged += 1,
                (true, openview::mt5::GONE) => b.gone += 1,
                (true, _) => b.done += 1,
                (false, _) if b.reopening.contains(&id) => b.failed.push((name, format!("closed, but not opened the other way. {why}"))),
                (false, _) => b.failed.push((name, why.to_string())),
            }
            return (self.finished(), None);
        }
        let text = match (ok, already) {
            (true, true) => format!("Nothing to do: {why}"),
            (true, false) => format!("Order done in {took} ms"),
            _ if name.is_empty() => openview::errors::ORDER.report(why),
            _ => openview::errors::ORDER.report(&format!("{name}: {why}")),
        };
        (Some(text), next)
    }

    /// The last word on a bulk action with nothing left to wait for.
    fn finished(&mut self) -> Option<String> {
        let k = self.batches.iter().position(|b| b.left.is_empty())?;
        Some(self.batches.remove(k).text())
    }

    /// A trade in words: "Buy 0.1 XAUUSD #123".
    fn name_of(&self, order: &Order) -> String {
        let side = |buy: bool| if buy { "Buy" } else { "Sell" };
        match order {
            Order::Market { symbol, buy, volume, .. } | Order::Pending { symbol, buy, volume, .. } => format!("{} {} {symbol}", side(*buy), lots(*volume)),
            Order::Close { ticket, .. } | Order::Modify { ticket, .. } => match self.positions.iter().find(|p| p.ticket == *ticket) {
                Some(p) => format!("{} {} {} #{ticket}", side(p.buy), lots(p.volume), p.symbol),
                None => format!("#{ticket}"),
            },
            Order::Cancel { ticket } | Order::Move { ticket, .. } => format!("Order #{ticket}"),
        }
    }

    /// How far back the person's history view goes.
    pub fn days(&self) -> u32 {
        self.days
    }

    pub fn has_ticket(&self) -> bool {
        self.ticket.is_some()
    }
    pub fn has_bulk(&self) -> bool {
        self.bulk.is_some()
    }
    pub fn has_split(&self) -> bool {
        self.split.is_some()
    }
    pub fn close(&mut self, ticket: bool, bulk: bool, guards: bool, split: bool) {
        if ticket {
            self.shown = self.ticket.take().or(self.shown.take());
        }
        if bulk {
            self.bulk = None;
        }
        self.guards &= !guards;
        if split {
            self.split = None;
        }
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

    /// Switching it off is at once; switching it on shows the warning first.
    pub fn want_one_click(&mut self, on: bool) {
        self.ask_one_click = on;
        if !on {
            self.set_one_click(false);
        }
    }

    /// One-click never carries over to another account, even on a return to the first.
    pub fn one_click_follows(&mut self, login: u64) {
        if login != self.prefs.one_click_login {
            self.prefs.one_click_login = 0;
        }
    }

    pub fn set_one_click(&mut self, on: bool) {
        self.prefs.one_click_login = if on { self.account.as_ref().map_or(0, |a| a.login) } else { 0 };
    }

    pub fn gate(&self) -> Gate {
        Gate { mt5: self.prefs.mt5, locked: self.held }
    }

    /// Why no order can be sent right now.
    pub fn blocked(&self) -> Option<&'static str> {
        self.blocked_for(By::Person)
    }

    fn blocked_for(&self, by: By) -> Option<&'static str> {
        if let Some(why) = self.gate().refuses(by) {
            return Some(why);
        }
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

    /// Send one request and remember it until it is answered.
    fn post(&mut self, order: Order) -> Result<u64, &'static str> {
        self.post_by(order, By::Person)
    }

    fn post_by(&mut self, order: Order, by: By) -> Result<u64, &'static str> {
        let ticket = match &order {
            Order::Close { ticket, .. } | Order::Modify { ticket, .. } | Order::Cancel { ticket } | Order::Move { ticket, .. } => *ticket,
            Order::Market { .. } | Order::Pending { .. } => 0,
        };
        let name = self.trade.name_of(&order);
        // The switches as they are now, not as they were when the frame began.
        self.feeds.guard(self.trade.gate());
        let id = self.feeds.order(order, by)?;
        self.trade.sent.insert(id, Sent { at: Instant::now(), ticket, name });
        Ok(id)
    }

    pub(super) fn traded(&mut self, id: u64, ok: bool, why: &str) {
        let mine = self.trade.batches.iter().position(|b| b.left.contains(&id));
        let (mut text, next) = self.trade.answered(id, ok, why);
        if let Some(order) = next {
            let name = self.trade.name_of(&order);
            let sent = if self.trade.locked() { Err("The daily loss limit is reached.") } else { self.post(order) };
            if let Some(b) = mine.and_then(|k| self.trade.batches.get_mut(k)) {
                match sent {
                    Ok(id) => {
                        b.left.insert(id);
                        b.reopening.insert(id);
                    }
                    Err(why) => b.failed.push((name, format!("closed, but not opened the other way. {why}"))),
                }
                text = self.trade.finished();
            }
        }
        if let Some(text) = text {
            let refused = text.contains("[OV-");
            self.cue(if refused { Cue::Rejected } else { Cue::Filled });
            if refused || !self.state.chart.trading.only_rejections {
                self.say(text);
            }
        }
    }

    /// Daily loss limit, profit target and split take profits. They act only while
    /// OpenView is open and MetaTrader accepts orders.
    pub(super) fn guard(&mut self) {
        if self.trade.blocked_for(By::Rule).is_some() || !self.trade.rules_on() {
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
            // Orders still waiting would open new trades later.
            let waiting: Vec<u64> = self.trade.resting.iter().filter(|o| o.magic == MAGIC).map(|o| o.ticket).collect();
            for ticket in waiting {
                let _ = self.post_by(Order::Cancel { ticket }, By::Rule);
            }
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
            self.send_order_by(o, By::Rule);
        }
    }

    /// For the closing rules only.
    fn close_many(&mut self, tickets: &[u64]) {
        let ids: HashSet<u64> = tickets.iter().filter_map(|&ticket| self.post_by(Order::Close { ticket, volume: 0.0 }, By::Rule).ok()).collect();
        if !ids.is_empty() {
            self.trade.batches.push(Batch { left: ids, verb: "closed", ..Batch::default() });
        }
    }

    fn send_order(&mut self, order: Order) -> String {
        self.send_order_by(order, By::Person)
    }

    fn send_order_by(&mut self, order: Order, by: By) -> String {
        if matches!(order, Order::Market { .. } | Order::Pending { .. } | Order::Move { .. }) && self.trade.locked() {
            let text = openview::errors::ORDER.report("the daily loss limit is reached; no new trades today");
            self.say(text.clone());
            return text;
        }
        // The terminal may have dropped since the box was opened.
        let text = match self.trade.blocked_for(by) {
            Some(why) => openview::errors::ORDER.report(why),
            None => match self.post_by(order, by) {
                Ok(_) => "Order sent to MetaTrader".to_string(),
                Err(why) => openview::errors::ORDER.report(why),
            },
        };
        if text.contains("[OV-") || !self.state.chart.trading.only_rejections {
            self.say(text.clone());
        }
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
        if matches!(ask, Ask::Open { .. } | Ask::Pending { .. } | Ask::Move { .. } | Ask::Reverse(_)) && self.trade.locked() {
            let text = openview::errors::ORDER.report("the daily loss limit is reached; no new trades today");
            self.say(text.clone());
            return Err(text);
        }
        if let Ask::Reverse(ticket) = ask {
            find(ticket)?;
            self.bulk_or_run(BulkBox { kind: Bulk::Reverse, tickets: vec![ticket], symbol: None, side: None, sl: String::new(), tp: String::new(), in_money: false });
            return Ok("sent, or waiting for your confirmation on screen".into());
        }
        if let Ask::Stops { tickets, sl, tp } = ask {
            if self.trade.one_click() {
                let stops: Vec<(u64, f64, f64)> = self.trade.positions.iter().filter(|p| tickets.contains(&p.ticket)).map(|p| (p.ticket, sl.unwrap_or(p.sl), tp.unwrap_or(p.tp))).collect();
                self.send_stops(&stops);
                return Ok("sent".into());
            }
            let symbol = self.trade.positions.iter().find(|p| tickets.contains(&p.ticket)).map(|p| p.symbol.clone());
            let text = |v: Option<f64>| v.map(price).unwrap_or_default();
            self.trade.bulk = Some(BulkBox { kind: Bulk::Stops, tickets, symbol, side: None, sl: text(sl), tp: text(tp), in_money: false });
            return Ok("waiting for your confirmation on screen".into());
        }
        let fixed = matches!(ask, Ask::Open { volume: Some(_), .. } | Ask::Pending { .. });
        let (order, title, volume, sl, tp) = match ask {
            Ask::Open { symbol, buy, volume, sl, tp } => {
                let v = volume.unwrap_or_else(|| self.trade.volume_for(&symbol));
                let title = format!("{} {symbol} at market", if buy { "Buy" } else { "Sell" });
                (Order::Market { symbol, buy, volume: v, sl, tp }, title, v, sl, tp)
            }
            Ask::Pending { symbol, buy, stop, volume, price: at, sl, tp } => {
                let title = format!("{} {} {symbol} at {}", if buy { "Buy" } else { "Sell" }, if stop { "stop" } else { "limit" }, price(at));
                (Order::Pending { symbol, buy, stop, volume, price: at, sl, tp }, title, volume, sl, tp)
            }
            Ask::Cancel(ticket) => {
                let o = self.trade.resting.iter().find(|o| o.ticket == ticket).ok_or_else(|| openview::errors::ORDER.text("no such order"))?;
                let title = format!("Cancel {} {} {} at {}", if o.buy { "buy" } else { "sell" }, if o.stop { "stop" } else { "limit" }, o.symbol, price(o.price));
                (Order::Cancel { ticket }, title, o.volume, 0.0, 0.0)
            }
            Ask::Move { ticket, price: at, stop } => {
                let o = self.trade.resting.iter().find(|o| o.ticket == ticket).ok_or_else(|| openview::errors::ORDER.text("no such order"))?;
                let title = format!("Move {} {} {} to {}", if o.buy { "buy" } else { "sell" }, if stop { "stop" } else { "limit" }, o.symbol, price(at));
                (Order::Move { ticket, price: at, stop }, title, o.volume, 0.0, 0.0)
            }
            Ask::Close(ticket) => {
                let p = find(ticket)?;
                let title = format!("Close {} {} {}", if p.buy { "buy" } else { "sell" }, lots(p.volume), p.symbol);
                (Order::Close { ticket, volume: 0.0 }, title, p.volume, 0.0, 0.0)
            }
            Ask::Modify { ticket, sl, tp } => {
                let p = find(ticket)?;
                (Order::Modify { ticket, sl, tp }, format!("Change stops on {}", p.symbol), p.volume, sl, tp)
            }
            // Answered above.
            Ask::Stops { .. } | Ask::Reverse(_) => return Ok(String::new()),
        };
        if self.trade.one_click() {
            return Ok(self.send_order(order));
        }
        let (sl, tp, in_money) = match &order {
            Order::Modify { ticket, .. } => self.stop_texts(*ticket, sl, tp),
            // Stops that came with the order are shown as the prices they are.
            _ if sl > 0.0 || tp > 0.0 || matches!(order, Order::Pending { .. }) => {
                let text = |v: f64| if v > 0.0 { price(v) } else { String::new() };
                (text(sl), text(tp), false)
            }
            _ => (String::new(), String::new(), self.trade.prefs.in_money),
        };
        self.trade.ticket = Some(Ticket { order, title, sl, tp, volume, in_money, fixed });
        Ok("waiting for your confirmation on screen".into())
    }

    /// A position's stop and target as the box shows them: money or price.
    fn stop_texts(&self, ticket: u64, sl: f64, tp: f64) -> (String, String, bool) {
        let found = self.trade.positions.iter().find(|p| p.ticket == ticket);
        let per_unit = found.and_then(|p| self.trade.values.get(&p.symbol)).copied().unwrap_or(0.0);
        let in_money = self.trade.prefs.in_money && per_unit > 0.0;
        let text = |at: f64, stop: bool| match found {
            _ if at <= 0.0 => String::new(),
            Some(p) if in_money => money_text(gain_at(p.open, p.buy, p.volume, per_unit, at), stop),
            _ => price(at),
        };
        (text(sl, true), text(tp, false), in_money)
    }

    fn open_bulk(&mut self, kind: Bulk) {
        let tickets = pick(&self.trade.positions, kind, &self.trade.ticked);
        // Stop prices belong to one symbol.
        let shown = self.state.layout.panes[self.active].symbol.name.clone();
        let symbol = (kind == Bulk::Stops)
            .then(|| self.trade.positions.iter().find(|p| p.symbol == shown).or(self.trade.positions.first()).map(|p| p.symbol.clone()))
            .flatten();
        self.bulk_or_run(BulkBox { kind, tickets, symbol, side: None, sl: String::new(), tp: String::new(), in_money: self.trade.prefs.in_money });
    }

    /// With one-click on, every action but typing stops runs on the press.
    fn bulk_or_run(&mut self, b: BulkBox) {
        if self.trade.one_click() && b.kind != Bulk::Stops {
            let chosen: Vec<Position> = self.trade.positions.iter().filter(|p| b.tickets.contains(&p.ticket)).cloned().collect();
            self.send_bulk(&chosen, b.kind);
        } else {
            self.trade.bulk = Some(b);
        }
    }

    /// What one-click means, accepted each time it is switched on.
    pub(super) fn one_click_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let t = motion::presence(ctx, egui::Id::unique("one-click-t"), self.trade.ask_one_click);
        if t <= 0.0 {
            return;
        }
        let demo = self.trade.account.as_ref().is_some_and(|a| a.demo);
        let (mut open, mut yes, mut no) = (true, false, false);
        dialog(ctx, "Turn on one-click trading?", "one-click", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            kit::width(ui, 360.0);
            let (kind, color) = if demo { ("Demo account", pal.mute) } else { ("REAL ACCOUNT: real money", pal.down) };
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(format!("{}  {kind}", icon::WARNING_CIRCLE)).color(color).font(bold(13.0)));
            });
            ui.add_space(6.0);
            kit::card(ui, |ui| {
                kit::row(ui, icon::CURSOR_CLICK, "One press sends it", "Buy, sell, close and dragged stops go to your broker", |_| ());
                kit::row(ui, icon::ARROW_U_UP_LEFT, "No confirmation, no undo", "Also close-many buttons and orders from an agent you allowed to trade", |_| ());
                kit::row(ui, icon::ARROWS_DOWN_UP, "The price can move", "Before your broker fills", |_| ());
            });
            ui.vertical_centered(|ui| ui.label(RichText::new("You are responsible for every order.").size(12.0)));
            ui.add_space(6.0);
            yes = kit::primary(ui, true, "I understand, turn on");
            no = kit::secondary(ui, true, "Cancel");
        });
        if yes {
            self.trade.set_one_click(true);
        }
        self.trade.ask_one_click &= open && !yes && !no;
    }

    /// One confirmation for many positions.
    pub(super) fn bulk_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let t = motion::presence(ctx, egui::Id::unique("bulk-t"), self.trade.bulk.is_some());
        if t <= 0.0 {
            return;
        }
        let Some(mut b) = self.trade.bulk.take() else {
            let title = self.trade.bulk_last;
            dialog(ctx, title, "bulk", t, Align2::CENTER_CENTER, 0.0, &mut true, |ui| {
                kit::width(ui, 340.0);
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
        let (mut in_money, mut each) = (b.in_money, self.trade.prefs.per_position);
        let mut switched = false;
        let per_unit = b.symbol.as_ref().and_then(|s| self.trade.values.get(s)).copied().unwrap_or(0.0);
        let digits = b.symbol.as_ref().and_then(|s| self.trade.specs.get(s)).map_or(0, |s| s.digits);
        let mut stops: Vec<(u64, f64, f64)> = Vec::new();
        dialog(ctx, title, "bulk", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            kit::width(ui, 340.0);
            let kind = if account.demo { "Demo account" } else { "REAL ACCOUNT: real money" };
            ui.label(RichText::new(format!("{}  {kind}", icon::WARNING_CIRCLE)).color(if account.demo { pal.mute } else { pal.down }).font(bold(12.0)));
            let mut symbols: Vec<String> = positions.iter().map(|p| p.symbol.clone()).collect();
            symbols.sort_unstable();
            symbols.dedup();
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("bulk-symbol").selected_text(b.symbol.clone().unwrap_or_else(|| "All symbols".into())).show_ui(ui, |ui| {
                    if b.kind != Bulk::Stops {
                        ui.selectable_value(&mut b.symbol, None, format!("{}  All symbols", icon::SQUARES_FOUR));
                    }
                    for s in symbols {
                        ui.selectable_value(&mut b.symbol, Some(s.clone()), s);
                    }
                });
                for (side, label) in [(None, format!("{}  Both", icon::ARROWS_DOWN_UP)), (Some(true), format!("{}  Buys", icon::ARROW_UP)), (Some(false), format!("{}  Sells", icon::ARROW_DOWN))] {
                    ui.selectable_value(&mut b.side, side, label);
                }
            });
            if b.kind == Bulk::Stops {
                if mode_row(ui, &mut in_money) {
                    b.sl.clear();
                    b.tp.clear();
                    switched = true;
                }
                if in_money {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut each, false, format!("{}  All together", icon::STACK));
                        ui.selectable_value(&mut each, true, format!("{}  Each position", icon::LIST_BULLETS));
                    });
                }
                let names = if in_money { ["Lose at most", "Take profit of"] } else { ["Stop loss", "Take profit"] };
                for (name, text) in names.into_iter().zip([&mut b.sl, &mut b.tp]) {
                    ui.horizontal(|ui| {
                        ui.add_sized([100.0, 22.0], egui::Label::new(name));
                        ui.add(egui::TextEdit::singleline(text).hint_text("keep as is").desired_width(150.0));
                        if in_money {
                            ui.label(RichText::new(&account.currency).size(12.0).color(pal.mute));
                        }
                    });
                }
            }
            chosen = positions
                .iter()
                .filter(|p| b.tickets.contains(&p.ticket) && b.symbol.as_ref().is_none_or(|s| *s == p.symbol) && b.side.is_none_or(|s| s == p.buy))
                .cloned()
                .collect();
            let total: f64 = chosen.iter().map(|p| p.profit + p.swap).sum();
            // The new stop and target of each position, as prices.
            stops.clear();
            let mut usable = true;
            if b.kind == Bulk::Stops {
                let lots: f64 = chosen.iter().map(|p| p.volume).sum();
                let (mut at_stop, mut at_target) = (0.0, 0.0);
                for p in &chosen {
                    // All together, every position shares the same price distance.
                    let volume = if each { p.volume } else { lots };
                    let sl = stop_price(&b.sl, in_money, true, p.open, p.buy, volume, per_unit, digits);
                    let tp = stop_price(&b.tp, in_money, false, p.open, p.buy, volume, per_unit, digits);
                    let (Some(sl), Some(tp)) = (sl, tp) else {
                        usable = false;
                        break;
                    };
                    let sl = if b.sl.trim().is_empty() { p.sl } else { sl };
                    let tp = if b.tp.trim().is_empty() { p.tp } else { tp };
                    if sl > 0.0 {
                        at_stop += gain_at(p.open, p.buy, p.volume, per_unit, sl);
                    }
                    if tp > 0.0 {
                        at_target += gain_at(p.open, p.buy, p.volume, per_unit, tp);
                    }
                    stops.push((p.ticket, sl, tp));
                }
                if let (true, Some(&(_, sl, tp))) = (usable && per_unit > 0.0, stops.first()) {
                    let cur = &account.currency;
                    if sl > 0.0 {
                        ui.label(RichText::new(format!("If stops hit: {}  (first at {})", cash(at_stop, cur), price(sl))).color(pal.down).size(12.0));
                    }
                    if tp > 0.0 {
                        ui.label(RichText::new(format!("If targets hit: {}  (first at {})", cash(at_target, cur), price(tp))).color(pal.up).size(12.0));
                    }
                }
                if !usable {
                    ui.label(RichText::new(if !in_money { openview::core::PRICE_HELP } else if per_unit > 0.0 { "That amount puts the price below zero or is not a number. Type it like 10,312.90 or 50.5." } else { "Waiting for MetaTrader to value this symbol." }).color(pal.down).size(12.0));
                }
            }
            ui.label(RichText::new(format!("{} position(s), now {} {}", chosen.len(), money(total), account.currency)).font(bold(13.0)));
            if b.kind == Bulk::Reverse {
                ui.label(RichText::new("Each one is closed, then opened the other way with the same volume and no stops.").size(12.0));
            }
            if b.kind == Bulk::Breakeven {
                ui.label(RichText::new("Stops move to the entry price. Only positions in profit can take it.").size(12.0));
            }
            let ok = !chosen.is_empty() && usable && (b.kind != Bulk::Stops || !(b.sl.trim().is_empty() && b.tp.trim().is_empty()));
            ui.horizontal(|ui| {
                confirm = ui.add_enabled(ok, egui::Button::new(RichText::new(format!("{}  Confirm", icon::CHECK)).color(pal.on)).fill(pal.accent).min_size(vec2(130.0, 30.0))).clicked();
                cancel = ui.add(egui::Button::new(format!("{}  Cancel", icon::X)).min_size(vec2(90.0, 30.0))).clicked();
            });
        });
        b.in_money = in_money;
        if switched {
            self.trade.prefs.in_money = in_money;
        }
        self.trade.prefs.per_position = each;
        if confirm && b.kind == Bulk::Stops {
            self.send_stops(&stops);
        } else if confirm {
            self.send_bulk(&chosen, b.kind);
        } else if !cancel && open {
            self.trade.bulk = Some(b);
        }
    }

    fn send_stops(&mut self, stops: &[(u64, f64, f64)]) {
        if let Some(why) = self.trade.blocked() {
            self.say(openview::errors::ORDER.report(why));
            return;
        }
        let ids: HashSet<u64> = stops.iter().filter_map(|&(ticket, sl, tp)| self.post(Order::Modify { ticket, sl, tp }).ok()).collect();
        self.say(format!("{} request(s) sent to MetaTrader", ids.len()));
        if !ids.is_empty() {
            self.trade.batches.push(Batch { left: ids, verb: "changed", ..Batch::default() });
        }
    }

    fn send_bulk(&mut self, chosen: &[Position], kind: Bulk) {
        if let Some(why) = self.trade.blocked() {
            self.say(openview::errors::ORDER.report(why));
            return;
        }
        if kind == Bulk::Reverse && self.trade.locked() {
            self.say(openview::errors::ORDER.report("the daily loss limit is reached; no new trades today"));
            return;
        }
        let mut ids = HashSet::new();
        let mut small = 0;
        for p in chosen {
            let order = match kind {
                Bulk::Breakeven => Order::Modify { ticket: p.ticket, sl: p.open, tp: p.tp },
                Bulk::Half => {
                    let spec = self.trade.specs.get(&p.symbol).cloned().unwrap_or_default();
                    let Some(volume) = half(p.volume, &spec) else {
                        small += 1;
                        continue;
                    };
                    Order::Close { ticket: p.ticket, volume }
                }
                _ => Order::Close { ticket: p.ticket, volume: 0.0 },
            };
            if let Ok(id) = self.post(order) {
                ids.insert(id);
                if kind == Bulk::Reverse {
                    self.trade.after.insert(id, Order::Market { symbol: p.symbol.clone(), buy: !p.buy, volume: p.volume, sl: 0.0, tp: 0.0 });
                }
            }
        }
        let batch = Batch { left: ids, verb: kind.done(), small, ..Batch::default() };
        if batch.left.is_empty() {
            self.say(batch.text());
        } else {
            if !self.state.chart.trading.only_rejections {
                self.say(format!("{} request(s) sent to MetaTrader", batch.left.len()));
            }
            self.trade.batches.push(batch);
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
            kit::width(ui, 340.0);
            ui.label(RichText::new(format!("{}  These work only while OpenView is open and connected.", icon::WARNING)).color(pal.down).size(12.0));
            let [first, second] = typed;
            for (name, explain, text) in [
                ("Daily loss limit", "When today's closed and open result together lose this much, every position is closed and no new trade can be opened until the broker's next day.", first),
                ("Profit target", "When the open positions together gain this much, every position is closed. It fires once.", second),
            ] {
                kit::card(ui, |ui| {
                    let glyph = if name.starts_with("Daily") { icon::TREND_DOWN } else { icon::TREND_UP };
                    kit::row(ui, glyph, name, account.currency.as_str(), |ui| {
                        help(ui, explain);
                        ui.add(egui::TextEdit::singleline(text).hint_text("off").font(mono(14.0)).desired_width(110.0));
                    });
                });
            }
            if typed.iter().any(|t| amount(t).is_none()) {
                ui.label(RichText::new("Type amounts like 10,312.90 or 50.5.").size(12.0).color(pal.down));
            }
            let now = |v: f64| if on && v > 0.0 { openview::core::money(v) } else { "off".into() };
            ui.label(RichText::new(format!("Now: loss limit {}, profit target {}{}", now(loss), now(target), if locked { ". Locked for today." } else { "" })).size(12.0));
            let ok = amount(&typed[0]).is_some() && amount(&typed[1]).is_some() && account.login != 0 && !locked;
            ui.add_space(6.0);
            set = kit::primary(ui, ok, "Turn on");
            off = kit::secondary(ui, !locked && on, &format!("{}  Turn off", icon::POWER));
        });
        if set {
            self.trade.prefs.rules_login = account.login;
            self.trade.prefs.loss_limit = amount(&self.trade.typed[0]).unwrap_or(0.0);
            self.trade.prefs.profit_target = amount(&self.trade.typed[1]).unwrap_or(0.0);
        }
        if off {
            self.trade.prefs.loss_limit = 0.0;
            self.trade.prefs.profit_target = 0.0;
        }
        // Esc and a press outside close it too.
        self.trade.guards &= open && !set;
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
        let currency = self.trade.account.as_ref().map_or("", |a| a.currency.as_str());
        dialog(ctx, &format!("Split take profit on {}", p.symbol), "split", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            kit::width(ui, 360.0);
            ui.horizontal(|ui| {
                let path = self.trade.specs.get(&p.symbol).map_or("", |x| x.path.as_str());
                self.marks.inline(ui, &Symbol::new(Source::Mt5, &p.symbol), path);
                ui.label(RichText::new(&p.symbol).font(bold(14.0)));
            });
            ui.label(RichText::new(format!("{}  Works only while OpenView is open.", icon::WARNING)).color(pal.down).size(12.0));
            ui.label(RichText::new(format!("{} {} lots, price now {}. Each level closes a third; the last closes the rest.", if p.buy { "Buy" } else { "Sell" }, lots(p.volume), price(p.now))).size(12.0));
            let value = self.trade.values.get(&p.symbol).copied().filter(|v| *v > 0.0);
            let third = self.trade.specs.get(&p.symbol).cloned().unwrap_or_default().clamp(p.volume / 3.0).min(p.volume);
            let filled = text.iter().filter(|t| !t.trim().is_empty()).count();
            for (k, text) in text.iter_mut().enumerate() {
                // The last level closes what the others left.
                let volume = if k + 1 == filled { (p.volume - third * k as f64).max(0.0) } else { third };
                let gain = level(text).filter(|v| *v > 0.0).zip(value).map(|(at, v)| cash(gain_at(p.open, p.buy, volume, v, at), currency));
                let sub = gain.map_or_else(|| "Closes a third".to_string(), |g| format!("Closes {} · {g}", lots(volume)));
                kit::card(ui, |ui| {
                    kit::row(ui, icon::TARGET, &format!("Target {}", k + 1), &sub, |ui| {
                        ui.add(egui::TextEdit::singleline(text).hint_text("price").font(mono(14.0)).desired_width(130.0));
                    });
                });
            }
            levels = text.iter().filter(|t| !t.trim().is_empty()).map(|t| level(t).unwrap_or(0.0)).collect();
            if text.iter().any(|t| level(t).is_none()) {
                ui.label(RichText::new(openview::core::PRICE_HELP).size(12.0).color(pal.down));
            }
            // Every level must still lie ahead, each further than the one before.
            let ahead = |a: f64, b: f64| if p.buy { b > a } else { b < a && b > 0.0 };
            let ok = !levels.is_empty() && text.iter().all(|t| level(t).is_some()) && ahead(p.now, levels[0]) && levels.windows(2).all(|w| ahead(w[0], w[1]));
            if armed > 0 {
                ui.label(RichText::new(format!("On now with {armed} level(s) left.")).size(12.0));
            }
            ui.add_space(6.0);
            set = kit::primary(ui, ok, "Turn on");
            off = kit::secondary(ui, armed > 0, &format!("{}  Turn off", icon::POWER));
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
                        kit::width(ui, 340.0);
                        ui.label(" ");
                    });
                    return;
                }
                _ => return,
            },
        };
        let account = self.trade.account.clone().unwrap_or_default();
        let symbol = match &ticket.order {
            Order::Market { symbol, .. } | Order::Pending { symbol, .. } => symbol.clone(),
            Order::Cancel { ticket: id } | Order::Move { ticket: id, .. } => self.trade.resting.iter().find(|o| o.ticket == *id).map(|o| o.symbol.clone()).unwrap_or_default(),
            Order::Close { ticket: id, .. } | Order::Modify { ticket: id, .. } => self.trade.positions.iter().find(|p| p.ticket == *id).map(|p| p.symbol.clone()).unwrap_or_default(),
        };
        let spec = self.trade.specs.get(&symbol).cloned().unwrap_or_default();
        let quote = self.books.get(&Symbol::new(Source::Mt5, &symbol)).copied();
        let (mut open, mut confirm, mut cancel) = (true, false, false);
        let per_unit = self.trade.values.get(&symbol).copied().unwrap_or(0.0);
        let position = match &ticket.order {
            Order::Close { ticket: id, .. } | Order::Modify { ticket: id, .. } => self.trade.positions.iter().find(|p| p.ticket == *id).cloned(),
            Order::Market { .. } | Order::Pending { .. } | Order::Cancel { .. } | Order::Move { .. } => None,
        };
        // What the stops are measured from: the open price, or the price an order would get now.
        let (entry, buy) = match (&ticket.order, &position) {
            (Order::Market { buy, .. }, _) => (quote.map_or(0.0, |(bid, ask)| if *buy { ask } else { bid }), *buy),
            (Order::Pending { buy, price, .. }, _) => (*price, *buy),
            (_, Some(p)) => (p.open, p.buy),
            _ => (0.0, true),
        };
        let held = position.as_ref().map(|p| p.volume);
        let mut in_money = ticket.in_money;
        let mut stops = None;
        let mut switched = false;
        let risk = &mut self.trade.prefs.risk;
        let marks = &mut self.marks;
        dialog(ctx, &ticket.title, "ticket", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            kit::width(ui, 340.0);
            ui.horizontal(|ui| {
                marks.inline(ui, &Symbol::new(Source::Mt5, &symbol), &spec.path);
                ui.label(RichText::new(&symbol).font(bold(14.0)));
            });
            let kind = if account.demo { "Demo account" } else { "REAL ACCOUNT: real money" };
            let color = if account.demo { pal.mute } else { pal.down };
            ui.label(RichText::new(format!("{}  {kind}  ({} on {})", icon::WARNING_CIRCLE, account.login, account.server)).color(color).font(bold(12.0)));
            if let Some((bid, ask)) = quote {
                ui.label(RichText::new(format!("Bid {}   Ask {}", price(bid), price(ask))).font(mono(12.0)));
            }
            // The title can be cut short, so a waiting order is spelled out.
            match ticket.order {
                Order::Pending { buy, stop, price: at, .. } => {
                    ui.label(RichText::new(format!("{} {} order: waits until the price reaches {}", if buy { "Buy" } else { "Sell" }, if stop { "stop" } else { "limit" }, price(at))).size(12.0));
                }
                Order::Cancel { ticket: id } => {
                    if let Some(o) = self.trade.resting.iter().find(|o| o.ticket == id) {
                        ui.label(RichText::new(format!("Removes the {} {} order of {} lots at {}", if o.buy { "buy" } else { "sell" }, if o.stop { "stop" } else { "limit" }, lots(o.volume), price(o.price))).size(12.0));
                    }
                }
                Order::Move { ticket: id, price: to, stop } => {
                    if let Some(o) = self.trade.resting.iter().find(|o| o.ticket == id) {
                        let turned = if stop != o.stop { format!(" It becomes a {} order.", if stop { "stop" } else { "limit" }) } else { String::new() };
                        ui.label(RichText::new(format!("Moves the {} {} order of {} lots from {} to {}.{turned}", if o.buy { "buy" } else { "sell" }, if o.stop { "stop" } else { "limit" }, lots(o.volume), price(o.price), price(to))).size(12.0));
                    }
                }
                _ => {}
            }
            if !matches!(ticket.order, Order::Modify { .. } | Order::Cancel { .. } | Order::Move { .. }) {
                ui.horizontal(|ui| {
                    ui.add_sized([100.0, 22.0], egui::Label::new("Volume (lots)"));
                    let step = if spec.step > 0.0 { spec.step } else { 0.01 };
                    ui.add(egui::DragValue::new(&mut ticket.volume).speed(step).range(step..=10_000.0).max_decimals(3));
                });
            }
            let editing = !matches!(ticket.order, Order::Close { .. } | Order::Cancel { .. } | Order::Move { .. });
            let mut ok = true;
            if editing {
                let was = in_money;
                let volume = held.unwrap_or(ticket.volume);
                let read = |text: &str, stop: bool| stop_price(text, was, stop, entry, buy, volume, per_unit, spec.digits);
                if mode_row(ui, &mut in_money) && was != in_money && (read(&ticket.sl, true).is_none() || read(&ticket.tp, false).is_none()) {
                    // A box that cannot be read stays, with its message: emptying it would drop the stop.
                    in_money = was;
                }
                if was != in_money {
                    switched = true;
                    // Carry what is typed over to the other way of saying it.
                    for (k, text) in [&mut ticket.sl, &mut ticket.tp].into_iter().enumerate() {
                        let at = read(text, k == 0).unwrap_or(0.0);
                        *text = if at <= 0.0 || per_unit <= 0.0 {
                            String::new()
                        } else if in_money {
                            money_text(gain_at(entry, buy, volume, per_unit, at), k == 0)
                        } else {
                            price(at)
                        };
                    }
                }
                let mut out = [0.0; 2];
                let names = if in_money { ["Lose at most", "Take profit of"] } else { ["Stop loss", "Take profit"] };
                for (k, (name, text)) in names.into_iter().zip([&mut ticket.sl, &mut ticket.tp]).enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_sized([100.0, 22.0], egui::Label::new(name));
                        ui.add(egui::TextEdit::singleline(text).hint_text("none").desired_width(110.0));
                        if in_money {
                            ui.label(RichText::new(&account.currency).size(12.0).color(pal.mute));
                        }
                    });
                    match stop_price(text, in_money, k == 0, entry, buy, volume, per_unit, spec.digits) {
                        Some(at) => {
                            out[k] = at;
                            if at > 0.0 && per_unit > 0.0 && entry > 0.0 {
                                let said = worth(at, Some(gain_at(entry, buy, volume, per_unit, at)), &account.currency);
                                ui.label(RichText::new(said).size(12.0).color(if k == 0 { pal.down } else { pal.up }));
                            }
                        }
                        None => {
                            ok = false;
                            let why = if !in_money { openview::core::PRICE_HELP } else if per_unit <= 0.0 { "Waiting for MetaTrader to value this symbol." } else { "Not a usable amount. Type it like 10,312.90 or 50.5." };
                            ui.label(RichText::new(why).size(12.0).color(pal.down));
                        }
                    }
                }
                stops = Some(out);
                if per_unit > 0.0 {
                    ui.label(RichText::new("An estimate. Spread, commission and slippage can change it.").size(12.0).color(pal.mute));
                }
            }
            if let (Order::Market { .. }, false) = (&ticket.order, ticket.fixed) {
                // With a typed loss the volume is yours; risk sizing needs a stop price.
                if !in_money {
                    ui.horizontal(|ui| {
                        ui.add_sized([100.0, 22.0], egui::Label::new("Risk % of equity"));
                        ui.add(egui::DragValue::new(risk).speed(0.1).range(0.0..=100.0).max_decimals(2));
                        help(ui, "Above 0, the volume is worked out from the stop loss so that hitting the stop loses at most this share of your equity. It rounds down. Spread, slippage and gaps can add to the loss.");
                    });
                }
                if !in_money && *risk > 0.0 {
                    let stop = level(&ticket.sl).filter(|v| *v > 0.0);
                    let volume = stop.filter(|s| entry > 0.0 && if buy { *s < entry } else { *s > entry }).and_then(|s| risk_volume(account.equity, *risk, entry - s, per_unit, &spec));
                    match volume {
                        Some(v) => {
                            ticket.volume = v;
                            ui.label(RichText::new(format!("Volume {v} lots")).font(bold(12.5)));
                        }
                        None => {
                            ok = false;
                            ui.label(RichText::new("Type a stop loss on the losing side, far enough for at least the smallest volume.").size(12.0).color(pal.down));
                        }
                    }
                }
            }
            ui.horizontal(|ui| {
                confirm = ui.add_enabled(ok, egui::Button::new(RichText::new(format!("{}  Confirm", icon::CHECK)).color(pal.on)).fill(pal.accent).min_size(vec2(130.0, 30.0))).clicked();
                cancel = ui.add(egui::Button::new(format!("{}  Cancel", icon::X)).min_size(vec2(90.0, 30.0))).clicked();
            });
        });
        ticket.in_money = in_money;
        if switched {
            self.trade.prefs.in_money = in_money;
        }
        if confirm {
            let [mut sl, mut tp] = stops.unwrap_or_default();
            // A box left as it was keeps the exact price, not one rounded through money.
            if let Order::Modify { sl: old_sl, tp: old_tp, .. } = ticket.order {
                let cent = 0.006 / (per_unit * held.unwrap_or(0.0)).max(f64::MIN_POSITIVE);
                if in_money && (sl - old_sl).abs() <= cent {
                    sl = old_sl;
                }
                if in_money && (tp - old_tp).abs() <= cent {
                    tp = old_tp;
                }
            }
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
                Order::Pending { symbol, buy, stop, price, .. } => {
                    let volume = if spec.name.is_empty() { ticket.volume } else { spec.clamp(ticket.volume) };
                    Order::Pending { symbol, buy, stop, volume, price, sl, tp }
                }
                order @ (Order::Cancel { .. } | Order::Move { .. }) => order,
            };
            self.send_order(order);
        }
        if confirm || cancel || !open {
            self.trade.shown = Some(ticket);
        } else {
            self.trade.ticket = Some(ticket);
        }
    }

    /// Every action on the open positions; each close button says how many it would touch.
    /// Neutral, but for Close all.
    fn action_bar(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let mut bulk = None;
        // Counted up front, so the buttons below may change the trading state.
        let counts = Bulk::ALL.map(|(kind, ..)| (kind, pick(&self.trade.positions, kind, &self.trade.ticked).len()));
        ui.horizontal_wrapped(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.visuals_mut().widgets.inactive.weak_bg_fill = pal.panel2;
            let mut act = |ui: &mut egui::Ui, kind: Bulk, label: &str, counted: bool, none: &str| {
                let n = counts.iter().find(|x| x.0 == kind).map_or(0, |x| x.1);
                let glyph = Bulk::ALL.iter().find(|x| x.0 == kind).map_or("", |x| x.1);
                let all = kind == Bulk::CloseAll;
                let ink = if all { pal.down } else { ui.visuals().text_color() };
                let mut text = egui::text::LayoutJob::default();
                text.append(glyph, 0.0, egui::TextFormat { font_id: theme::ui_font(14.0), color: ink, valign: Align::Center, ..Default::default() });
                text.append(label, 5.0, egui::TextFormat { font_id: bold(12.5), color: ink, valign: Align::Center, ..Default::default() });
                if counted {
                    text.append(&n.to_string(), 6.0, egui::TextFormat { font_id: mono(12.0), color: if all { ink } else { pal.mute }, valign: Align::Center, ..Default::default() });
                }
                let mut button = egui::Button::new(text).corner_radius(8);
                if all {
                    button = button.fill(pal.down.gamma_multiply(0.14));
                }
                if ui.add_enabled(n > 0, button).on_hover_text(kind.name()).on_disabled_hover_text(none).clicked() {
                    bulk = Some(kind);
                }
            };
            act(ui, Bulk::Stops, "Set SL / TP", false, "No open positions");
            act(ui, Bulk::Breakeven, "Breakeven", true, "No position is in profit yet");
            ui.add_space(8.0);
            ui.label(RichText::new("Close").size(12.0).color(pal.mute));
            act(ui, Bulk::CloseProfit, "Winners", true, "No position is winning right now");
            act(ui, Bulk::CloseLoss, "Losers", true, "No position is losing right now");
            act(ui, Bulk::Half, "Half", false, "No position is large enough to halve");
            act(ui, Bulk::CloseAll, "Close all", true, "No open positions");
            ui.add_space(8.0);
            act(ui, Bulk::Reverse, "Reverse", false, "No open positions");
            let armed = self.trade.rules_on() && (self.trade.prefs.loss_limit > 0.0 || self.trade.prefs.profit_target > 0.0);
            let label = if self.trade.locked() { "Locked today" } else if armed { "Auto close on" } else { "Auto close" };
            let text = RichText::new(format!("{}  {label}", icon::SHIELD_CHECK)).font(bold(12.5));
            let button = egui::Button::new(text).corner_radius(8).selected(armed);
            if ui.add_enabled(self.trade.account.is_some(), button).on_hover_text("Daily loss limit and profit target").clicked() {
                self.trade.guards = true;
                let text = |v: f64| if v > 0.0 && self.trade.rules_on() { openview::core::money(v) } else { String::new() };
                self.trade.typed = [text(self.trade.prefs.loss_limit), text(self.trade.prefs.profit_target)];
            }
            let ticked = self.trade.ticked.len();
            if ticked > 0 {
                ui.label(RichText::new(format!("Only the {ticked} ticked")).size(12.0).color(pal.accent));
            }
        });
        if let Some(kind) = bulk {
            self.open_bulk(kind);
        }
    }

    /// The bottom panel, as MetaTrader's Toolbox: open positions and past deals.
    pub(super) fn trade_panel(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let folded = self.state.folded.trade;
        let account = self.trade.account.clone();
        // Low and tight, so the rows get the height.
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.spacing_mut().interact_size.y = ROW;
        ui.spacing_mut().button_padding = vec2(8.0, 3.0);
        // Line 1: what you are trading and what it is worth now.
        ui.horizontal_wrapped(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            if ui.selectable_label(!self.trade.history, format!("{}  Trade {}", icon::BRIEFCASE, self.trade.positions.len())).clicked() {
                self.trade.history = false;
            }
            if ui.selectable_label(self.trade.history, format!("{}  History", icon::CLOCK_COUNTER_CLOCKWISE)).clicked() {
                self.trade.history = true;
            }
            ui.add_space(10.0);
            let ends = self.head_width();
            let Some(a) = &account else {
                ui.label(RichText::new(if self.trade.prefs.mt5.any() { "MetaTrader 5 not connected" } else { "MetaTrader 5 is off in Settings" }).color(pal.mute));
                ui.add_space((ui.available_size_before_wrap().x - ends).max(0.0));
                self.head_buttons(ui, pal, openview::tiles::Card::Trade);
                return;
            };
            let kind = if a.demo { RichText::new("Demo").size(12.0).color(pal.mute) } else { RichText::new(format!("{}  Real money", icon::SEAL_WARNING)).font(bold(12.0)).color(pal.down) };
            ui.label(kind).on_hover_text(format!("{} on {}", a.login, a.server));
            ui.add_space(6.0);
            let tone = if a.profit.abs() < 0.005 { pal.mute } else if a.profit > 0.0 { pal.up } else { pal.down };
            let (balance, free) = (openview::core::money(a.balance), openview::core::money(a.free));
            let mut all = format!("Balance {balance} {cur}\nFree margin {free} {cur}", cur = a.currency);
            if a.ping > 0.0 {
                all += &format!("\nTime to your broker {:.0} ms", a.ping);
            }
            ui.label(figure(pal, "Profit", &format!("{} {}", money(a.profit), a.currency), tone, 14.0)).on_hover_text(&all);
            ui.add_space(6.0);
            ui.label(figure(pal, "Equity", &openview::core::money(a.equity), pal.ink, 12.5)).on_hover_text(&all);
            let mut on = self.trade.one_click();
            let text = format!("{}  One-click {}", icon::LIGHTNING, if on { "on" } else { "off" });
            let toggle = ui.fonts_mut(|f| f.layout_no_wrap(text.clone(), bold(12.0), pal.ink)).size().x + 16.0 + ends;
            // The rest only where it fits on this line; hovering Profit or Equity always has it.
            let ping = if a.ping > 0.0 { format!("{:.0} ms", a.ping) } else { String::new() };
            for (name, value) in [("Balance", balance), ("Free", free), ("Ping", ping)] {
                if value.is_empty() {
                    continue;
                }
                let job = figure(pal, name, &value, pal.ink, 12.5);
                let wide = ui.fonts_mut(|f| f.layout_job(job.clone())).size().x;
                if wide + toggle + 24.0 <= ui.available_size_before_wrap().x {
                    ui.add_space(6.0);
                    ui.label(job);
                }
            }
            let gap = ui.available_size_before_wrap().x - toggle - 2.0;
            if gap > 0.0 {
                ui.add_space(gap);
            }
            let res = ui.toggle_value(&mut on, RichText::new(text).font(bold(12.0))).on_hover_text("On: every button acts on one press, with no confirmation box. You read a warning first. It switches off when the MetaTrader account changes.");
            if res.changed() {
                self.trade.want_one_click(on);
            }
            self.head_buttons(ui, pal, openview::tiles::Card::Trade);
        });
        if folded {
            return;
        }
        if let Some(why) = account.as_ref().filter(|_| !self.trade.held).and(self.trade.blocked()) {
            egui::Frame::new().fill(AMBER.gamma_multiply(0.14)).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 2)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("{}  {why}", icon::WARNING)).font(bold(12.0)).color(AMBER));
            });
        }
        // Line 2: the actions, or the period and its totals.
        if self.trade.history {
            let before = self.trade.days;
            let (mut sum, mut wins, mut losses, mut lots) = (0.0, 0, 0, 0.0);
            for d in &self.trade.deals {
                let total = d.profit + d.commission + d.swap;
                sum += total;
                lots += d.volume;
                if !d.entry {
                    wins += u32::from(total > 0.0);
                    losses += u32::from(total < 0.0);
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                for (days, label) in [(1, format!("{}  Today", icon::SUN)), (7, format!("{}  Week", icon::CALENDAR_BLANK)), (30, format!("{}  Month", icon::CALENDAR_DOTS)), (365, format!("{}  Year", icon::CALENDAR_STAR))] {
                    ui.selectable_value(&mut self.trade.days, days, label);
                }
                ui.add_space(10.0);
                let color = if sum < 0.0 { pal.down } else { pal.up };
                ui.label(figure(pal, "Total for this period", &money(sum), color, 14.0));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("{} deals · {:.2} lots · {wins} won · {losses} lost", self.trade.deals.len(), lots)).color(pal.mute).size(12.0));
            });
            if before != self.trade.days {
                self.feeds.history(self.trade.days);
            }
        } else {
            self.action_bar(ui, pal);
        }
        ui.add_space(2.0);
        let mut ask = None;
        let mut show = None;
        let mut one = None;
        let mut splitting = None;
        // A narrow card drops the columns that matter least; below this width it scrolls sideways.
        let avail = ui.available_width().max(420.0);
        // Only the rows in view are drawn.
        let table = egui::ScrollArea::vertical().id_salt(("trade-rows", self.trade.history)).auto_shrink([false, false]);
        if self.trade.history {
            let (all, when_too) = (avail > 660.0, avail > 480.0);
            let at = |shown: bool, share: f32| if shown { share } else { 0.0 };
            let w = widths(avail, &[at(when_too, 1.3), 1.1, at(all, 1.1), 0.7, at(all, 0.8), 0.7, 1.0, at(all, 1.0), 1.1]);
            line(ui, 18.0, &w, |ui, k| {
                head(ui, pal, ["Time", "Symbol", "Ticket", "Side", "Deal", "Volume", "Price", "Result", "Profit"][k]);
            });
            let n = self.trade.deals.len();
            table.show_rows(ui, ROW, n, |ui, rows| {
                for i in rows {
                    // Newest first.
                    let d = &self.trade.deals[n - 1 - i];
                    let total = d.profit + d.commission + d.swap;
                    line(ui, ROW, &w, |ui, k| {
                        let number = |ui: &mut egui::Ui, text: String| _ = ui.label(RichText::new(text).font(mono(12.0)));
                        let quiet = |ui: &mut egui::Ui, text: &str| _ = ui.label(RichText::new(text).size(12.0).color(pal.mute));
                        match k {
                            0 => number(ui, when(d.time)),
                            1 => _ = ui.horizontal(|ui| {
                                self.marks.mt5(ui, &self.trade.specs, &d.symbol);
                                ui.label(RichText::new(&d.symbol).font(bold(12.0)));
                            }),
                            2 => _ = ui.label(RichText::new(d.ticket.to_string()).font(mono(12.0)).color(pal.mute)),
                            3 => badge(ui, if d.buy { "BUY" } else { "SELL" }, theme::side_text(d.buy, ui.visuals().dark_mode)),
                            4 => quiet(ui, if d.entry { "Opened" } else { "Closed" }),
                            5 => number(ui, lots(d.volume)),
                            6 => number(ui, price(d.price)),
                            7 => {
                                if !d.entry && total != 0.0 {
                                    quiet(ui, if total > 0.0 { "Win" } else { "Loss" });
                                }
                            }
                            _ => {
                                let color = if total.abs() < 0.005 { pal.mute } else if total < 0.0 { pal.down } else { pal.up };
                                ui.label(RichText::new(money(total)).font(mono(12.0)).color(color));
                            }
                        }
                    });
                }
            });
        } else if self.trade.positions.is_empty() {
            ui.label(RichText::new("No open positions. Pick a MetaTrader symbol and press Buy or Sell on the chart.").color(pal.mute));
        } else {
            // Narrow windows drop the ticket and time first, then the stops, then the prices,
            // and keep three of the five row buttons in a menu. Side, Profit and Close stay.
            let at = |width: f32, share: f32| if avail > width { share } else { 0.0 };
            let every = avail > 720.0;
            let currency = account.as_ref().map_or("", |a| a.currency.as_str());
            let tools = if every { 5.0 * ROW + 16.0 } else { 3.0 * ROW + 8.0 };
            // The tick box, Buy or Sell and the row buttons keep a fixed width; the figures share the rest.
            let side = 44.0;
            let mut w = widths(avail - ROW - side - tools - 16.0, &[1.4, at(1100.0, 1.0), at(1000.0, 1.1), 0.7, at(560.0, 0.9), at(660.0, 1.9), at(660.0, 1.9), at(620.0, 0.9), 1.1]);
            w.insert(0, ROW);
            w.insert(4, side);
            w.push(tools);
            line(ui, 18.0, &w, |ui, k| {
                head(ui, pal, ["", "Symbol", "Ticket", "Time", "Type", "Volume", "Price", "S / L", "T / P", "Current", "Profit", ""][k]);
            });
            table.show_rows(ui, ROW, self.trade.positions.len(), |ui, rows| {
                for i in rows {
                    let p = &self.trade.positions[i];
                    let total = p.profit + p.swap;
                    let per_unit = self.trade.values.get(&p.symbol).copied().unwrap_or(0.0);
                    let spec = self.trade.specs.get(&p.symbol).cloned().unwrap_or_default();
                    let waiting = self.trade.sent.values().any(|s| s.ticket == p.ticket);
                    line(ui, ROW, &w, |ui, k| {
                        let number = |ui: &mut egui::Ui, text: String| ui.label(RichText::new(text).font(mono(12.0)));
                        if waiting {
                            ui.disable();
                        }
                        match k {
                            0 => {
                                let mut on = self.trade.ticked.contains(&p.ticket);
                                let res = ui.checkbox(&mut on, "");
                                res.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, !waiting, on, format!("Select {} {}", p.symbol, p.ticket)));
                                if res.changed() {
                                    if on {
                                        self.trade.ticked.insert(p.ticket);
                                    } else {
                                        self.trade.ticked.remove(&p.ticket);
                                    }
                                }
                            }
                            1 => {
                                ui.horizontal(|ui| {
                                    self.marks.mt5(ui, &self.trade.specs, &p.symbol);
                                    let name = RichText::new(&p.symbol).color(ui.visuals().hyperlink_color);
                                    if ui.add(egui::Button::new(name).frame(false).truncate()).on_hover_text(format!("Show {} on the chart", p.symbol)).clicked() {
                                        show = Some(p.symbol.clone());
                                    }
                                });
                            }
                            2 => _ = number(ui, p.ticket.to_string()),
                            3 => _ = number(ui, when(p.time)),
                            4 => badge(ui, if p.buy { "BUY" } else { "SELL" }, theme::side_text(p.buy, ui.visuals().dark_mode)),
                            5 => _ = number(ui, lots(p.volume)),
                            6 => _ = number(ui, price(p.open)),
                            7 | 8 => {
                                let at = if k == 7 { p.sl } else { p.tp };
                                if at > 0.0 {
                                    // The price, and beside it what the position makes if it hits.
                                    let gain = (per_unit > 0.0).then(|| gain_at(p.open, p.buy, p.volume, per_unit, at));
                                    let text = worth(at, gain, currency);
                                    let font = super::home::fit(ui.painter(), &text, mono(12.0), ui.available_width());
                                    let mut job = egui::text::LayoutJob::default();
                                    let (level, rest) = text.split_once(" · ").map_or((text.as_str(), String::new()), |(a, b)| (a, format!(" · {b}")));
                                    job.append(level, 0.0, egui::TextFormat { font_id: font.clone(), color: ui.visuals().text_color(), ..Default::default() });
                                    job.append(&rest, 0.0, egui::TextFormat { font_id: font, color: if gain.is_some_and(|g| g < 0.0) { pal.down } else { pal.up }, ..Default::default() });
                                    ui.label(job).on_hover_text(format!("{text} if it hits, an estimate"));
                                } else {
                                    number(ui, "-".into());
                                }
                            }
                            9 => _ = number(ui, price(p.now)),
                            10 if waiting => badge(ui, "SENDING", pal.accent),
                            // An amount gets smaller before it is cut.
                            10 => {
                                let text = money(total);
                                let font = super::home::fit(ui.painter(), &text, mono(12.5), ui.available_width());
                                ui.label(RichText::new(text).font(font).color(if total >= 0.0 { pal.up } else { pal.down }));
                            }
                            // Laid out from the right edge, so the last button sits flush against it.
                            _ => _ = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.spacing_mut().button_padding = vec2(4.0, 2.0);
                                if tool(ui, icon::X, "Close position", &p.symbol, true, false) {
                                    ask = Some(Ask::Close(p.ticket));
                                }
                                let armed = self.trade.prefs.splits.contains_key(&p.ticket);
                                let halves = half(p.volume, &spec).is_some();
                                if every {
                                    if tool(ui, icon::STAIRS, "Split take profit", &p.symbol, true, armed) {
                                        splitting = Some(p.ticket);
                                    }
                                    if tool(ui, icon::ARROWS_LEFT_RIGHT, "Reverse", &p.symbol, true, false) {
                                        one = Some((Bulk::Reverse, p.ticket));
                                    }
                                    if tool(ui, icon::DIVIDE, "Close half", &p.symbol, halves, false) {
                                        one = Some((Bulk::Half, p.ticket));
                                    }
                                }
                                if tool(ui, icon::PENCIL_SIMPLE, "Stop loss and take profit", &p.symbol, true, false) {
                                    ask = Some(Ask::Modify { ticket: p.ticket, sl: p.sl, tp: p.tp });
                                }
                                if !every {
                                    let more = ui.menu_button(icon::DOTS_THREE, |ui| {
                                        if ui.button(format!("{}  Split take profit", icon::STAIRS)).clicked() {
                                            splitting = Some(p.ticket);
                                        }
                                        if ui.button(format!("{}  Reverse", icon::ARROWS_LEFT_RIGHT)).clicked() {
                                            one = Some((Bulk::Reverse, p.ticket));
                                        }
                                        if ui.add_enabled(halves, egui::Button::new(format!("{}  Close half", icon::DIVIDE))).clicked() {
                                            one = Some((Bulk::Half, p.ticket));
                                        }
                                    });
                                    named(more.response.on_hover_text("More"), &format!("More for {}", p.symbol));
                                }
                            }),
                        }
                    });
                }
            });
        }
        if let Some(a) = ask {
            // Editing stops always opens the box, one-click or not.
            if let Ask::Modify { ticket, sl, tp } = a {
                let symbol = self.trade.positions.iter().find(|p| p.ticket == ticket).map(|p| p.symbol.clone()).unwrap_or_default();
                let (sl_text, tp_text, in_money) = self.stop_texts(ticket, sl, tp);
                self.trade.ticket = Some(Ticket { order: Order::Modify { ticket, sl, tp }, title: format!("Change stops on {symbol}"), sl: sl_text, tp: tp_text, volume: 0.0, in_money, fixed: false });
            } else {
                let _ = self.request(a);
            }
        }
        if let Some((kind, ticket)) = one {
            self.bulk_or_run(BulkBox { kind, tickets: vec![ticket], symbol: None, side: None, sl: String::new(), tp: String::new(), in_money: self.trade.prefs.in_money });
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
            out += &format!("\n#{} {} {} {} at {} sl {} tp {} profit {:.2}", p.ticket, if p.buy { "buy" } else { "sell" }, p.volume, p.symbol, price(p.open), said(p.sl), said(p.tp), p.profit);
        }
        out += "\nrecent deals:";
        for d in self.trade.deals.iter().rev().take(20) {
            out += &format!("\n{} {} {} {} at {} profit {:.2}", if d.buy { "buy" } else { "sell" }, if d.entry { "in" } else { "out" }, d.volume, d.symbol, price(d.price), d.profit);
        }
        out
    }
}

/// A stop or target for the agent to read: 0 is none.
fn said(v: f64) -> String {
    if v > 0.0 { price(v) } else { "none".into() }
}

/// A stop loss and take profit on the right sides of the price an order would get.
fn check_stops(buy: bool, entry: f64, sl: f64, tp: f64) -> Result<(), String> {
    if entry <= 0.0 {
        return Ok(());
    }
    if sl > 0.0 && if buy { sl >= entry } else { sl <= entry } {
        return Err(format!("the stop loss of a {} must be {} {}", if buy { "buy" } else { "sell" }, if buy { "below" } else { "above" }, price(entry)));
    }
    if tp > 0.0 && if buy { tp <= entry } else { tp >= entry } {
        return Err(format!("the take profit of a {} must be {} {}", if buy { "buy" } else { "sell" }, if buy { "above" } else { "below" }, price(entry)));
    }
    Ok(())
}

/// What the local agent may do with orders. Everything here needs the person's
/// "let it trade" tick, and goes through the same confirmation as their own orders.
impl App {
    fn agent_may_order(&self) -> Result<(), String> {
        if let Some(why) = self.trade.gate().refuses(By::Person) {
            return Err(why.into());
        }
        if !self.trade.prefs.agent_trade {
            return Err("agent trading is off; the person can allow it under Agent in OpenView".into());
        }
        if self.trade.ticket.is_some() || self.trade.bulk.is_some() {
            return Err("an order box is already open in OpenView; the person has to confirm or cancel it first".into());
        }
        Ok(())
    }

    /// The symbol and volume of a new order, within the person's limit.
    fn agent_new_order(&self, a: &Value) -> Result<(String, f64), String> {
        let symbol = a["symbol"].as_str().map(str::to_string).unwrap_or_else(|| self.state.layout.panes[self.active].symbol.name.clone());
        if !self.trade.specs.contains_key(&symbol) {
            return Err(format!("{symbol} is not a MetaTrader symbol"));
        }
        // The agent's volume is for this order only; the person's own default stays.
        let max = self.trade.prefs.agent_max_lots;
        let volume = a["volume"].as_f64().filter(|v| v.is_finite() && *v > 0.0).unwrap_or_else(|| self.trade.volume_for(&symbol).min(max));
        if volume > max + 1e-9 {
            return Err(format!("{volume} lots is above the agent's limit of {max}; the person sets it under Agent in OpenView"));
        }
        Ok((symbol, volume))
    }

    pub(super) fn agent_trade(&mut self, a: &Value) -> Result<String, String> {
        self.agent_may_order()?;
        let ticket = || a["ticket"].as_u64().ok_or("give ticket");
        let level = |k: &str, old: f64| a[k].as_f64().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(old);
        let ask = match a["action"].as_str().unwrap_or("") {
            side @ ("buy" | "sell") => {
                let (symbol, volume) = self.agent_new_order(a)?;
                let buy = side == "buy";
                let (sl, tp) = (level("sl", 0.0), level("tp", 0.0));
                let entry = self.books.get(&Symbol::new(Source::Mt5, &symbol)).map_or(0.0, |&(bid, ask)| if buy { ask } else { bid });
                check_stops(buy, entry, sl, tp)?;
                Ask::Open { symbol, buy, volume: Some(volume), sl, tp }
            }
            "close" => Ask::Close(ticket()?),
            "modify" => {
                let id = ticket()?;
                let p = self.trade.positions.iter().find(|p| p.ticket == id).ok_or("no such position")?;
                Ask::Modify { ticket: id, sl: level("sl", p.sl), tp: level("tp", p.tp) }
            }
            _ => return Err("action is buy, sell, close or modify".into()),
        };
        self.request(ask)
    }

    /// Limit and stop orders: place, list, cancel.
    pub(super) fn agent_pending(&mut self, a: &Value) -> Result<String, String> {
        match a["action"].as_str().unwrap_or("list") {
            "list" => {
                let lines: Vec<String> = self
                    .trade
                    .resting
                    .iter()
                    .map(|o| format!("#{} {} {} {} {} at {} sl {} tp {}", o.ticket, if o.buy { "buy" } else { "sell" }, if o.stop { "stop" } else { "limit" }, o.volume, o.symbol, price(o.price), said(o.sl), said(o.tp)))
                    .collect();
                Ok(if lines.is_empty() { "no waiting orders".into() } else { lines.join("\n") })
            }
            "cancel" => {
                self.agent_may_order()?;
                self.request(Ask::Cancel(a["ticket"].as_u64().ok_or("give ticket")?))
            }
            "place" => {
                self.agent_may_order()?;
                let (symbol, volume) = self.agent_new_order(a)?;
                let buy = match a["side"].as_str() {
                    Some("buy") => true,
                    Some("sell") => false,
                    _ => return Err("give side: buy or sell".into()),
                };
                let at = a["price"].as_f64().filter(|v| v.is_finite() && *v > 0.0).ok_or("give price")?;
                let &(bid, ask) = self.books.get(&Symbol::new(Source::Mt5, &symbol)).ok_or("no price for this symbol yet; put it on a chart first")?;
                let now = if buy { ask } else { bid };
                if at == now {
                    return Err("that is the price now; use trade to buy or sell at market".into());
                }
                // Above the market a buy waits for a breakout (stop); below it, for a pullback (limit).
                let stop = if buy { at > now } else { at < now };
                let level = |k: &str| a[k].as_f64().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0);
                let (sl, tp) = (level("sl"), level("tp"));
                check_stops(buy, at, sl, tp)?;
                self.request(Ask::Pending { symbol, buy, stop, volume, price: at, sl, tp })
            }
            _ => Err("action is place, list or cancel".into()),
        }
    }

    /// Close, halve, reverse or move to breakeven many positions at once.
    pub(super) fn agent_positions(&mut self, a: &Value) -> Result<String, String> {
        let kind = match a["action"].as_str().unwrap_or("list") {
            "list" => return Ok(self.account_text()),
            "close_all" => Bulk::CloseAll,
            "close_profit" => Bulk::CloseProfit,
            "close_loss" => Bulk::CloseLoss,
            "half" => Bulk::Half,
            "reverse" => Bulk::Reverse,
            "breakeven" => Bulk::Breakeven,
            _ => return Err("action is list, close_all, close_profit, close_loss, half, reverse or breakeven".into()),
        };
        self.agent_may_order()?;
        if let Some(why) = self.trade.blocked() {
            return Err(openview::errors::ORDER.report(why));
        }
        let side = match a["side"].as_str() {
            Some("buy") => Some(true),
            Some("sell") => Some(false),
            Some(_) => return Err("side is buy or sell".into()),
            None => None,
        };
        let (symbol, one) = (a["symbol"].as_str(), a["ticket"].as_u64());
        let chosen: Vec<Position> = self
            .trade
            .positions
            .iter()
            .filter(|p| kind.takes(p) && symbol.is_none_or(|s| s.eq_ignore_ascii_case(&p.symbol)) && side.is_none_or(|s| s == p.buy) && one.is_none_or(|t| t == p.ticket))
            .cloned()
            .collect();
        if chosen.is_empty() {
            return Err("no position fits".into());
        }
        if kind == Bulk::Reverse {
            // A reverse opens new orders.
            if self.trade.locked() {
                return Err("the daily loss limit is reached; no new trades today".into());
            }
            let max = self.trade.prefs.agent_max_lots;
            if let Some(p) = chosen.iter().find(|p| p.volume > max + 1e-9) {
                return Err(format!("{} lots is above the agent's limit of {max}", p.volume));
            }
        }
        let n = chosen.len();
        let at_once = self.trade.one_click();
        self.bulk_or_run(BulkBox { kind, tickets: chosen.iter().map(|p| p.ticket).collect(), symbol: None, side: None, sl: String::new(), tp: String::new(), in_money: self.trade.prefs.in_money });
        Ok(if at_once { format!("sent for {n} position(s)") } else { format!("waiting for your confirmation on screen: {n} position(s)") })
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
    fn an_agent_cannot_put_stops_on_the_wrong_side() {
        assert!(check_stops(true, 2000.0, 1990.0, 2010.0).is_ok());
        assert!(check_stops(false, 2000.0, 2010.0, 1990.0).is_ok());
        assert!(check_stops(true, 2000.0, 0.0, 0.0).is_ok());
        assert!(check_stops(true, 2000.0, 2010.0, 0.0).is_err());
        assert!(check_stops(false, 2000.0, 0.0, 2010.0).is_err());
    }

    fn waiting(verb: &'static str, n: u64) -> Trading {
        let mut t = Trading { positions: (1..=n).map(|k| p(k, 1.0, 0.0)).collect(), ..Trading::default() };
        for ticket in 1..=n {
            let name = t.name_of(&Order::Close { ticket, volume: 0.0 });
            t.sent.insert(ticket, Sent { at: Instant::now(), ticket, name });
        }
        t.batches.push(Batch { left: (1..=n).collect(), verb, ..Batch::default() });
        t
    }

    #[test]
    fn no_changes_is_done_and_not_an_error() {
        let mut t = waiting("changed", 12);
        for id in 1..=11 {
            assert!(t.answered(id, true, "").0.is_none());
        }
        assert_eq!(t.answered(12, true, openview::mt5::UNCHANGED).0.unwrap(), "Done: 11 changed, 1 already set");
        assert!(t.batches.is_empty() && t.sent.is_empty());
    }

    #[test]
    fn a_failure_names_its_trade_and_reason() {
        let mut t = waiting("closed", 4);
        t.answered(1, true, "");
        t.answered(2, true, openview::mt5::GONE);
        t.answered(3, false, "The market is closed.");
        let text = t.answered(4, false, "The market is closed.").0.unwrap();
        assert_eq!(text, "Done: 1 closed, 1 already closed, 2 failed\nBuy 0.3  #3, Buy 0.3  #4: The market is closed. [OV-202]");
        // Alone, too.
        t.sent.insert(9, Sent { at: Instant::now(), ticket: 9, name: "Buy 0.1 XAUUSD #9".into() });
        assert!(t.answered(9, false, "No price right now.").0.unwrap().contains("Buy 0.1 XAUUSD #9: No price right now."));
    }

    #[test]
    fn a_reverse_counts_once_and_never_reopens_what_was_gone() {
        let mut t = waiting("reversed", 2);
        let open = || Order::Market { symbol: "XAUUSD".into(), buy: false, volume: 0.3, sl: 0.0, tp: 0.0 };
        t.after.insert(1, open());
        t.after.insert(2, open());
        let (text, next) = t.answered(1, true, "");
        assert!(text.is_none() && next.is_some());
        t.batches[0].left.insert(3);
        t.batches[0].reopening.insert(3);
        let (text, next) = t.answered(2, true, openview::mt5::GONE);
        assert!(text.is_none() && next.is_none());
        assert_eq!(t.answered(3, true, "").0.unwrap(), "Done: 1 reversed, 1 already closed");
    }

    #[test]
    fn two_bulk_actions_at_once_keep_apart() {
        let mut t = waiting("closed", 2);
        t.batches.push(Batch { left: HashSet::from([7]), verb: "changed", small: 1, ..Batch::default() });
        assert_eq!(t.answered(7, true, "").0.unwrap(), "Done: 1 changed, 1 too small to halve");
        t.answered(1, true, "");
        assert_eq!(t.answered(2, true, "").0.unwrap(), "Done: 2 closed");
    }

    #[test]
    fn money_carries_its_sign_and_currency() {
        assert_eq!(worth(3546.0, Some(163.95), "USD"), "3546.00 · +$163.95");
        assert_eq!(worth(3546.0, None, "USD"), "3546.00");
        assert_eq!(cash(-1045.0, "EUR"), "-€1,045.00");
        assert_eq!(cash(-0.001, "USD"), "$0.00");
        assert_eq!(cash(12.0, "AUD"), "+12.00 AUD");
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
    fn stops_typed_as_money_become_prices_and_back() {
        // 0.5 lots at 100 a point: 50 per 1.0 move.
        let at = |t: &str, stop: bool, buy: bool| stop_price(t, true, stop, 2000.0, buy, 0.5, 100.0, 2);
        assert_eq!(at("100", true, true), Some(1998.0));
        assert_eq!(at("100", true, false), Some(2002.0));
        assert_eq!(at("+100", true, true), Some(2002.0));
        assert_eq!(at("100", false, true), Some(2002.0));
        assert_eq!(at("-100", false, true), Some(1998.0));
        assert_eq!(at("0", true, true), Some(2000.0));
        assert_eq!(at("", true, true), Some(0.0));
        assert_eq!(at("abc", true, true), None);
        // A dot for thousands is refused, never read as 1.
        assert_eq!(at("1.000", true, true), None);
        assert_eq!(lots(0.1 + 0.2), "0.3");
        assert_eq!(at("1,000", true, true), Some(1980.0));
        assert_eq!(at("999999", true, true), None);
        for (price, stop) in [(1998.0, true), (2002.0, true), (2000.0, true), (2003.0, false), (1999.0, false)] {
            let text = money_text(gain_at(2000.0, true, 0.5, 100.0, price), stop);
            assert_eq!(at(&text, stop, true), Some(price), "{text}");
        }
        assert_eq!(stop_price("100", true, true, 2000.0, true, 0.5, 0.0, 2), None);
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

#[cfg(test)]
#[path = "order_tests.rs"]
mod order_tests;
