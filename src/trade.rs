//! Trading through MetaTrader 5: the order box, positions, history and the safety switches.

use super::*;
use serde_json::Value;
use std::collections::HashSet;
use openview::mt5::{Account, By, Deal, Gate, Order, Position, Resting, Spec, Switches, MAGIC};
use serde::{Deserialize, Serialize};

#[path = "order_card.rs"]
mod order_card;
pub(crate) use order_card::Draft;
#[path = "positions.rs"]
mod positions;
#[path = "stops_box.rs"]
mod stops_box;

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
    /// What stops are typed in, in the box that changes them.
    stop_unit: openview::sides::Unit,
    /// The order ticket beside the chart is open. It shows once MetaTrader was ever there.
    pub order: bool,
    pub seen: bool,
    ticket: order_card::Choices,
    /// Accounts the terminal has been on, for switching: numbers and servers, no passwords.
    pub(super) accounts: Vec<super::accounts::Known>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
struct Split {
    volume: f64,
    levels: Vec<f64>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { one_click_login: 0, agent_trade: false, lots: 0.01, panel: true, rules_login: 0, loss_limit: 0.0, profit_target: 0.0, locked_day: 0, splits: BTreeMap::new(), risk: 0.0, in_money: true, agent_max_lots: 0.1, per_position: false, mt5: Switches::default(), stop_unit: Default::default(), order: true, seen: false, ticket: Default::default(), accounts: Vec::new() }
    }
}

/// What a chart or a row asks for.
pub(crate) enum Ask {
    /// `volume` is given only by the agent. `sl` and `tp` are prices, 0 for none.
    Open { symbol: String, buy: bool, volume: Option<f64>, sl: f64, tp: f64, deviation: Option<u32> },
    Pending { symbol: String, buy: bool, stop: bool, volume: f64, price: f64, sl: f64, tp: f64 },
    Cancel(u64),
    /// Another price for a waiting order, which may turn from a limit into a stop order.
    Move { ticket: u64, price: f64, stop: bool },
    Close(u64),
    /// All of these at once.
    CloseMany(Vec<u64>),
    /// Close them and open the same volume the other way.
    Reverse(Vec<u64>),
    /// Open the box with their stop and target.
    Edit(Vec<u64>),
    /// Take the stop loss (or the take profit) off them.
    Drop { tickets: Vec<u64>, stop: bool },
    Modify { ticket: u64, sl: f64, tp: f64 },
    /// Chart lines for every trade, or for the average of each side.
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
    /// Asked for from one row or tag: just these, so there is nothing to choose.
    set: bool,
}

impl BulkBox {
    /// One action on these very positions.
    fn of(kind: Bulk, tickets: Vec<u64>, all: &[Position]) -> BulkBox {
        let first = all.iter().find(|p| tickets.contains(&p.ticket));
        let one = |f: &dyn Fn(&Position) -> bool| all.iter().filter(|p| tickets.contains(&p.ticket)).all(f);
        let symbol = first.filter(|f| one(&|p| p.symbol == f.symbol)).map(|p| p.symbol.clone());
        let side = first.filter(|f| one(&|p| p.buy == f.buy)).map(|p| p.buy);
        BulkBox { kind, tickets, symbol, side, sl: String::new(), tp: String::new(), in_money: false, set: true }
    }

    /// "Close all XAUUSD sells".
    fn title(&self) -> String {
        let name = self.kind.name();
        if !self.set {
            return name.into();
        }
        let many = self.tickets.len() > 1;
        let side = self.side.map_or(if many { "positions" } else { "position" }, |b| match (b, many) {
            (true, true) => "buys",
            (true, false) => "buy",
            (false, true) => "sells",
            (false, false) => "sell",
        });
        let all = (many && self.kind != Bulk::CloseAll).then_some("all");
        let name = if many { name } else { name.trim_end_matches(" all") };
        let words = [Some(name), all, self.symbol.as_deref(), Some(side)];
        words.into_iter().flatten().collect::<Vec<_>>().join(" ")
    }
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
    /// The person unfolded the positions panel while it was empty.
    pub peek: bool,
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
    bulk: Option<BulkBox>,
    /// The box that sets stop and target.
    edit: Option<stops_box::StopsBox>,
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
    tab: positions::Tab,
    days: u32,
    pub ask_one_click: bool,
    /// The terminal's last answer on what an order would take.
    pub cost: Option<openview::mt5::Cost>,
    form: order_card::Form,
    /// The ticket's order on the chart of this symbol.
    pub draft: (String, Vec<Draft>),
    /// The ticket is open as a sheet, on a phone.
    pub sheet: bool,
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
        let mut mark = motion::Choice::new(ui);
        let a = mark.value(ui, in_money, true, format!("{}  Profit / loss", icon::CURRENCY_DOLLAR)).changed();
        let b = mark.value(ui, in_money, false, format!("{}  Price", icon::TAG)).changed();
        mark.end(ui, "stop-mode");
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
        Some(v) => format!("{} · {}", price(at), openview::convert::both(cash(v, currency), v, currency)),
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

    /// An order is on its way, or one waits for another to finish.
    pub fn busy(&self) -> bool {
        !self.sent.is_empty() || !self.after.is_empty()
    }

    /// A stop or target is in its box, or on its way.
    pub fn waiting_stops(&self) -> bool {
        self.edit.is_some() || !self.sent.is_empty()
    }

    pub fn has_ticket(&self) -> bool {
        self.ticket.is_some()
    }
    /// How many orders one press, a rule or the agent could send at once now. `near`: the
    /// pointer is in the window.
    pub fn hands(&self, near: bool, agent: bool) -> usize {
        let one_after_the_other = !near && self.bulk.is_none() && self.edit.is_none() && !self.rules_on() && !(agent && self.prefs.agent_trade);
        if one_after_the_other { 1 } else { self.positions.len() }
    }

    pub fn has_bulk(&self) -> bool {
        self.bulk.is_some()
    }
    pub fn has_split(&self) -> bool {
        self.split.is_some()
    }
    pub fn has_edit(&self) -> bool {
        self.edit.is_some()
    }
    pub fn close(&mut self, ticket: bool, bulk: bool, guards: bool, split: bool, edit: bool) {
        if edit {
            self.edit = None;
        }
        if ticket {
            self.ticket = None;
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
        // Not while locked, where the gate would refuse what it sends anyway.
        self.ask_one_click = on && !self.held;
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
        // The account shown now; with none the helper refuses the order.
        let of = self.trade.account.as_ref().map_or_else(Default::default, |a| (a.login, a.server.clone()));
        let id = self.feeds.order(order, by, of)?;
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
            let refused = text.contains("[OV-") || text.contains(" failed");
            self.cue(if refused { Cue::Rejected } else { Cue::Filled });
            if refused || !self.state.chart.trading.only_rejections {
                self.say(text);
                // A refusal stays until it is closed: its reason is the point.
                self.sticky = self.toast.as_ref().filter(|_| refused).map(|t| t.1);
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
        // Only how the chart looks: nothing goes to the broker.
        if let Some(why) = self.trade.blocked() {
            if why == openview::mt5::LOCKED {
                self.ask_unlock();
            }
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
        let waits = "sent, or waiting for your confirmation on screen".to_string();
        let ask = match ask {
            Ask::Reverse(tickets) => {
                self.bulk_or_run(BulkBox::of(Bulk::Reverse, tickets, &self.trade.positions));
                return Ok(waits);
            }
            Ask::CloseMany(tickets) => {
                self.bulk_or_run(BulkBox::of(Bulk::CloseAll, tickets, &self.trade.positions));
                return Ok(waits);
            }
            Ask::Edit(tickets) => {
                self.edit_stops(tickets, None, None);
                return Ok(waits);
            }
            Ask::Drop { tickets, stop } => {
                let of = |p: &Position| if stop { (p.ticket, 0.0, p.tp) } else { (p.ticket, p.sl, 0.0) };
                let stops: Vec<_> = self.trade.positions.iter().filter(|p| tickets.contains(&p.ticket)).map(of).collect();
                self.send_stops(&stops);
                return Ok("sent".into());
            }
            Ask::Modify { ticket, sl, tp } => {
                find(ticket)?;
                Ask::Stops { tickets: vec![ticket], sl: Some(sl), tp: Some(tp) }
            }
            other => other,
        };
        if let Ask::Stops { tickets, sl, tp } = ask {
            if self.trade.one_click() {
                let stops: Vec<(u64, f64, f64)> = self.trade.positions.iter().filter(|p| tickets.contains(&p.ticket)).map(|p| (p.ticket, sl.unwrap_or(p.sl), tp.unwrap_or(p.tp))).collect();
                self.send_stops(&stops);
                return Ok("sent".into());
            }
            self.edit_stops(tickets, sl, tp);
            return Ok("waiting for your confirmation on screen".into());
        }
        let fixed = matches!(ask, Ask::Open { volume: Some(_), .. } | Ask::Pending { .. });
        let (order, title, volume, sl, tp) = match ask {
            Ask::Open { symbol, buy, volume, sl, tp, deviation } => {
                let v = volume.unwrap_or_else(|| self.trade.volume_for(&symbol));
                let title = format!("{} {symbol} at market", if buy { "Buy" } else { "Sell" });
                (Order::Market { symbol, buy, volume: v, sl, tp, deviation }, title, v, sl, tp)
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
            // Answered above.
            Ask::Stops { .. } | Ask::Reverse(_) | Ask::CloseMany(_) | Ask::Edit(_) | Ask::Drop { .. } | Ask::Modify { .. } => return Ok(String::new()),
        };
        if self.trade.one_click() {
            return Ok(self.send_order(order));
        }
        let (sl, tp, in_money) = match &order {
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

    fn open_bulk(&mut self, kind: Bulk) {
        let tickets = pick(&self.trade.positions, kind, &self.trade.ticked);
        // Stop prices belong to one symbol.
        let shown = self.state.layout.panes[self.active].symbol.name.clone();
        let symbol = (kind == Bulk::Stops)
            .then(|| self.trade.positions.iter().find(|p| p.symbol == shown).or(self.trade.positions.first()).map(|p| p.symbol.clone()))
            .flatten();
        self.bulk_or_run(BulkBox { kind, tickets, symbol, side: None, sl: String::new(), tp: String::new(), in_money: self.trade.prefs.in_money, set: false });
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
        let Some(t) = dialog_open(ctx, "one-click", self.trade.ask_one_click) else { return };
        let demo = self.trade.account.as_ref().is_some_and(|a| a.demo);
        let (mut open, mut yes, mut no) = (true, false, false);
        dialog(ctx, "Turn on one-click trading?", "one-click", t, &mut open, |ui| {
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
        let Some(t) = dialog_open(ctx, "bulk", self.trade.bulk.is_some()) else { return };
        let Some(mut b) = self.trade.bulk.take() else { return };
        let title = b.title();
        let account = self.trade.account.clone().unwrap_or_default();
        let positions = self.trade.positions.clone();
        let (mut open, mut confirm, mut cancel) = (true, false, false);
        let mut chosen: Vec<Position> = Vec::new();
        let (mut in_money, mut each) = (b.in_money, self.trade.prefs.per_position);
        let mut switched = false;
        let per_unit = b.symbol.as_ref().and_then(|s| self.trade.values.get(s)).copied().unwrap_or(0.0);
        let digits = b.symbol.as_ref().and_then(|s| self.trade.specs.get(s)).map_or(0, |s| s.digits);
        let mut stops: Vec<(u64, f64, f64)> = Vec::new();
        dialog(ctx, &title, "bulk", t, &mut open, |ui| {
            kit::width(ui, 340.0);
            let kind = if account.demo { "Demo account" } else { "REAL ACCOUNT: real money" };
            ui.label(RichText::new(format!("{}  {kind}", icon::WARNING_CIRCLE)).color(if account.demo { pal.mute } else { pal.down }).font(bold(12.0)));
            if !b.set {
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
                    let mut mark = motion::Choice::new(ui);
                    for (side, label) in [(None, format!("{}  Both", icon::ARROWS_DOWN_UP)), (Some(true), format!("{}  Buys", icon::ARROW_UP)), (Some(false), format!("{}  Sells", icon::ARROW_DOWN))] {
                        mark.value(ui, &mut b.side, side, label);
                    }
                    mark.end(ui, "bulk-side");
                });
            }
            if b.kind == Bulk::Stops {
                if mode_row(ui, &mut in_money) {
                    b.sl.clear();
                    b.tp.clear();
                    switched = true;
                }
                motion::reveal(ui, "bulk-each", in_money, |ui| {
                    ui.horizontal(|ui| {
                        let mut mark = motion::Choice::new(ui);
                        mark.value(ui, &mut each, false, format!("{}  All together", icon::STACK));
                        mark.value(ui, &mut each, true, format!("{}  Each position", icon::LIST_BULLETS));
                        mark.end(ui, "bulk-each");
                    });
                });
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
                let together: f64 = chosen.iter().map(|p| p.volume).sum();
                let (mut at_stop, mut at_target) = (0.0, 0.0);
                for p in &chosen {
                    // All together, every position shares the same price distance.
                    let volume = if each { p.volume } else { together };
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
                        ui.label(RichText::new(format!("If stops hit: {}  (first at {})", openview::convert::both(cash(at_stop, cur), at_stop, cur), price(sl))).color(pal.down).size(12.0));
                    }
                    if tp > 0.0 {
                        ui.label(RichText::new(format!("If targets hit: {}  (first at {})", openview::convert::both(cash(at_target, cur), at_target, cur), price(tp))).color(pal.up).size(12.0));
                    }
                }
                if !usable {
                    ui.label(RichText::new(if !in_money { openview::core::PRICE_HELP } else if per_unit > 0.0 { "That amount puts the price below zero or is not a number. Type it like 10,312.90 or 50.5." } else { "Waiting for MetaTrader to value this symbol." }).color(pal.down).size(12.0));
                }
            }
            let volume: f64 = chosen.iter().map(|p| p.volume).sum();
            let many = if chosen.len() == 1 { "position" } else { "positions" };
            ui.label(RichText::new(openview::convert::both(format!("{} {many}, {} lots, now {} {}", chosen.len(), lots(volume), money(total), account.currency), total, &account.currency)).font(bold(13.0)));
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
            if why == openview::mt5::LOCKED {
                self.ask_unlock();
            }
            self.say(openview::errors::ORDER.report(why));
            return;
        }
        let mut refused = None;
        let ids: HashSet<u64> = stops.iter().filter_map(|&(ticket, sl, tp)| self.post(Order::Modify { ticket, sl, tp }).map_err(|why| refused = Some(why)).ok()).collect();
        match refused {
            Some(why) => self.say(openview::errors::ORDER.report(why)),
            None => self.say(format!("{} request(s) sent to MetaTrader", ids.len())),
        }
        if !ids.is_empty() {
            self.trade.batches.push(Batch { left: ids, verb: "changed", ..Batch::default() });
        }
    }

    fn send_bulk(&mut self, chosen: &[Position], kind: Bulk) {
        if let Some(why) = self.trade.blocked() {
            if why == openview::mt5::LOCKED {
                self.ask_unlock();
            }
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
                    self.trade.after.insert(id, Order::Market { symbol: p.symbol.clone(), buy: !p.buy, volume: p.volume, sl: 0.0, tp: 0.0, deviation: None });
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

    /// Open the window for the daily loss limit and profit target.
    pub(super) fn edit_guards(&mut self) {
        let text = |v: f64| if v > 0.0 && self.trade.rules_on() { openview::core::money(v) } else { String::new() };
        self.trade.typed = [text(self.trade.prefs.loss_limit), text(self.trade.prefs.profit_target)];
        self.trade.guards = true;
    }

    /// Daily loss limit and profit target.
    pub(super) fn guard_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(t) = dialog_open(ctx, "guards", self.trade.guards) else { return };
        let account = self.trade.account.clone().unwrap_or_default();
        let on = self.trade.rules_on();
        // Limits that would close trades are not for whoever the lock holds off.
        let (loss, target, locked) = (self.trade.prefs.loss_limit, self.trade.prefs.profit_target, self.trade.locked() || self.trade.held);
        let typed = &mut self.trade.typed;
        let (mut open, mut set, mut off) = (true, false, false);
        dialog(ctx, "Auto close", "guards", t, &mut open, |ui| {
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
        let Some(t) = dialog_open(ctx, "split", self.trade.split.is_some()) else { return };
        let Some((ticket, mut text)) = self.trade.split.take() else { return };
        let Some(p) = self.trade.positions.iter().find(|p| p.ticket == ticket).cloned() else { return };
        let armed = self.trade.prefs.splits.get(&ticket).map_or(0, |s| s.levels.len());
        let (mut open, mut set, mut off) = (true, false, false);
        let mut levels = Vec::new();
        let currency = self.trade.account.as_ref().map_or("", |a| a.currency.as_str());
        dialog(ctx, &format!("Split take profit on {}", p.symbol), "split", t, &mut open, |ui| {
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
        let Some(t) = dialog_open(ctx, "ticket", self.trade.ticket.is_some()) else { return };
        let Some(mut ticket) = self.trade.ticket.take() else { return };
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
        // What the stops are measured from: the price an order would get now.
        let (entry, buy) = match &ticket.order {
            Order::Market { buy, .. } => (quote.map_or(0.0, |(bid, ask)| if *buy { ask } else { bid }), *buy),
            Order::Pending { buy, price, .. } => (*price, *buy),
            _ => (0.0, true),
        };
        let mut in_money = ticket.in_money;
        let mut stops = None;
        let mut switched = false;
        let risk = &mut self.trade.prefs.risk;
        let marks = &mut self.marks;
        dialog(ctx, &ticket.title, "ticket", t, &mut open, |ui| {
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
            if !matches!(ticket.order, Order::Cancel { .. } | Order::Move { .. }) {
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
                let volume = ticket.volume;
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
            let [sl, tp] = stops.unwrap_or_default();
            let order = match ticket.order.clone() {
                Order::Market { symbol, buy, deviation, .. } => {
                    let volume = if spec.name.is_empty() { ticket.volume } else { spec.clamp(ticket.volume) };
                    self.trade.prefs.lots = volume;
                    Order::Market { symbol, buy, volume, sl, tp, deviation }
                }
                // The whole position unless a smaller volume was typed.
                Order::Close { ticket: id, .. } => {
                    let held = self.trade.positions.iter().find(|p| p.ticket == id).map_or(0.0, |p| p.volume);
                    Order::Close { ticket: id, volume: if ticket.volume < held { ticket.volume } else { 0.0 } }
                }
                Order::Pending { symbol, buy, stop, price, .. } => {
                    let volume = if spec.name.is_empty() { ticket.volume } else { spec.clamp(ticket.volume) };
                    Order::Pending { symbol, buy, stop, volume, price, sl, tp }
                }
                order @ (Order::Cancel { .. } | Order::Move { .. } | Order::Modify { .. }) => order,
            };
            self.send_order(order);
        }
        if !confirm && !cancel && open {
            self.trade.ticket = Some(ticket);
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
        if self.trade.ticket.is_some() || self.trade.bulk.is_some() || self.trade.edit.is_some() {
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
                Ask::Open { symbol, buy, volume: Some(volume), sl, tp, deviation: None }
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
            if why == openview::mt5::LOCKED {
                self.ask_unlock();
            }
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
        self.bulk_or_run(BulkBox { kind, tickets: chosen.iter().map(|p| p.ticket).collect(), symbol: None, side: None, sl: String::new(), tp: String::new(), in_money: self.trade.prefs.in_money, set: false });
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
        let open = || Order::Market { symbol: "XAUUSD".into(), buy: false, volume: 0.3, sl: 0.0, tp: 0.0, deviation: None };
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
    fn helpers_are_ready_wherever_many_orders_can_start() {
        let mut t = waiting("closed", 0);
        t.positions = vec![p(1, 5.0, 0.0), p(2, 1.0, -3.0), p(3, 0.0, 0.0)];
        assert_eq!(t.hands(false, false), 1);
        assert_eq!(t.hands(true, false), 3);
        t.prefs.agent_trade = true;
        assert_eq!((t.hands(false, false), t.hands(false, true)), (1, 3));
        t.prefs.agent_trade = false;
        t.account = Some(Account { login: 7, ..Account::default() });
        t.prefs.rules_login = 7;
        t.prefs.loss_limit = 100.0;
        assert_eq!(t.hands(false, false), 3, "auto close does not wait for the pointer");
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
    fn a_question_says_what_it_is_about() {
        let all = [Position { symbol: "XAUUSD".into(), ..p(1, 0.0, 0.0) }, Position { symbol: "XAUUSD".into(), ..p(2, 0.0, 0.0) }, Position { symbol: "EURUSD".into(), buy: false, ..p(3, 0.0, 0.0) }];
        let say = |kind, tickets: &[u64]| BulkBox::of(kind, tickets.to_vec(), &all).title();
        assert_eq!(say(Bulk::CloseAll, &[1, 2]), "Close all XAUUSD buys");
        assert_eq!(say(Bulk::Reverse, &[1, 2]), "Reverse all XAUUSD buys");
        assert_eq!(say(Bulk::Half, &[3]), "Close half EURUSD sell");
        assert_eq!(say(Bulk::Breakeven, &[1, 3]), "Breakeven all positions");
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
