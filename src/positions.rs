//! The bottom panel: open positions (one row for each symbol and side, or every trade),
//! waiting orders and past deals.

use super::*;
use openview::sides::{self, Group, Level};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Tab {
    #[default]
    Open,
    Pending,
    Closed,
}

/// Height of a table row.
const HIGH: f32 = 30.0;
/// Below this width the table scrolls sideways.
const LEAST: f32 = 420.0;

/// A figure with the second currency under it, in one row of a table.
fn stacked(ui: &mut egui::Ui, main: &str, under: &str, color: Color32, mute: Color32) {
    let mut job = egui::text::LayoutJob { halign: Align::RIGHT, ..Default::default() };
    job.append(main, 0.0, egui::TextFormat { font_id: mono(12.0), color, ..Default::default() });
    job.append(&format!("\n{under}"), 0.0, egui::TextFormat { font_id: mono(10.0), color: mute, ..Default::default() });
    ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
}

/// A small count.
pub(super) fn chip(ui: &mut egui::Ui, pal: Palette, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_string(), bold(11.0), pal.ink);
    let (r, _) = ui.allocate_exact_size(g.size() + vec2(13.0, 4.0), Sense::hover());
    ui.painter().rect_filled(r, 9.0, pal.line);
    ui.painter().galley(r.center() - g.size() / 2.0, g, pal.ink);
}

/// One line of a table. `right` says which columns end at their right edge, as figures do.
fn cells(ui: &mut egui::Ui, high: f32, widths: &[f32], right: &[bool], mut cell: impl FnMut(&mut egui::Ui, usize)) {
    let (r, _) = ui.allocate_exact_size(vec2(widths.iter().filter(|w| **w > 0.0).map(|w| w + 8.0).sum(), high), Sense::hover());
    let mut x = r.left();
    for (k, &w) in widths.iter().enumerate().filter(|w| *w.1 > 0.0) {
        let at = Rect::from_min_size(pos2(x, r.top()), vec2(w, high));
        x += w + 8.0;
        let way = if right[k] { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(k).max_rect(at).layout(way));
        ui.set_clip_rect(at.expand(2.0).intersect(ui.clip_rect()));
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        cell(&mut ui, k);
    }
}

/// The names over a table, between two hairlines.
fn heads(ui: &mut egui::Ui, pal: Palette, widths: &[f32], right: &[bool], names: &[String]) {
    cells(ui, 22.0, widths, right, |ui, k| _ = ui.label(RichText::new(&names[k]).size(12.0).color(pal.mute)));
    let y = ui.min_rect().bottom();
    let across = ui.clip_rect().x_range();
    ui.painter().hline(across, y - 22.0, Stroke::new(1.0, pal.line));
    ui.painter().hline(across, y, Stroke::new(1.0, pal.line));
}

/// "● Sell", in the side's colour.
fn side(ui: &mut egui::Ui, buy: bool, more: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 3.5, theme::side(buy));
    ui.label(format!("{}{more}", if buy { "Buy" } else { "Sell" }));
}

fn result(pal: Palette, v: f64) -> Color32 {
    if v.abs() < 0.005 { pal.mute } else if v > 0.0 { pal.up } else { pal.down }
}

/// With the seconds where there is room for them.
fn long_time(t: i64, room: f32) -> String {
    chrono::DateTime::from_timestamp(t, 0).map(|t| t.format(if room > 148.0 { "%b %-d, %-I:%M:%S %p" } else { "%b %-d, %-I:%M %p" }).to_string()).unwrap_or_default()
}

/// A word that is pressed: underlined, as a link.
fn link(ui: &mut egui::Ui, text: &str, color: Color32, name: &str) -> bool {
    let res = ui.add(egui::Button::new(RichText::new(text).underline().color(color)).frame(false));
    named(res, name).clicked()
}

/// One thin sheet, or a pile of them.
fn sheets(ui: &mut egui::Ui, pal: Palette, count: usize, on: bool, name: &str) -> bool {
    let finger = kit::finger();
    let (r, res) = ui.allocate_exact_size(if finger { vec2(44.0, 44.0) } else { vec2(28.0, 24.0) }, Sense::click());
    let lit = motion::presence(ui.ctx(), res.id, on);
    if lit > 0.0 {
        ui.painter().rect(r, 4.0, pal.line.gamma_multiply(lit), Stroke::new(1.0, pal.mute.gamma_multiply(0.7 * lit)), egui::StrokeKind::Inside);
    }
    let ink = pal.mute.lerp_to_gamma(pal.ink, lit.max(motion::hover(&res)));
    let line = Stroke::new(1.1, ink);
    let (wide, high) = (6.5, 3.2);
    let top = r.center().y - if count > 2 { 3.6 } else { 1.6 };
    let c = pos2(r.center().x, top);
    ui.painter().add(egui::Shape::closed_line(vec![c - vec2(0.0, high), c + vec2(wide, 0.0), c + vec2(0.0, high), c - vec2(wide, 0.0)], line));
    for k in 1..count {
        let d = vec2(0.0, k as f32 * 2.7);
        ui.painter().add(egui::Shape::line(vec![c + vec2(-wide, 0.0) + d, c + vec2(0.0, high) + d, c + vec2(wide, 0.0) + d], line));
    }
    kit::ring(ui, &res, r, 4);
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    res.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(name).clicked()
}

fn print(what: &impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    what.hash(&mut h);
    h.finish()
}

/// What a press in a row asks for.
/// One trade as a person counts it: its opening and closing deals together.
#[derive(Debug, PartialEq)]
struct Closed {
    position: u64,
    symbol: String,
    buy: bool,
    /// How much has been closed.
    lots: f64,
    /// None when it was opened before the period asked for.
    open: Option<f64>,
    close: f64,
    opened: Option<i64>,
    closed: i64,
    swap: f64,
    commission: f64,
    profit: f64,
    /// Some of it is still open.
    partial: bool,
}

impl Closed {
    fn net(&self) -> f64 {
        self.profit + self.commission + self.swap
    }
}

/// The period's deals as trades, the latest closed first.
fn closed_trades(deals: &[openview::mt5::Deal]) -> Vec<Closed> {
    let mut by: std::collections::BTreeMap<u64, Vec<&openview::mt5::Deal>> = Default::default();
    for d in deals {
        // A terminal that names no position: each deal is its own.
        by.entry(if d.position == 0 { d.ticket } else { d.position }).or_default().push(d);
    }
    let average = |of: &[&openview::mt5::Deal]| of.iter().map(|d| d.price * d.volume).sum::<f64>() / of.iter().map(|d| d.volume).sum::<f64>().max(1e-9);
    let mut out: Vec<Closed> = by
        .into_iter()
        .filter_map(|(position, group)| {
            let (ins, outs): (Vec<_>, Vec<_>) = group.iter().copied().partition(|d| d.entry);
            let last = outs.iter().max_by_key(|d| d.time)?;
            let lots: f64 = outs.iter().map(|d| d.volume).sum();
            Some(Closed {
                position,
                symbol: last.symbol.clone(),
                buy: ins.first().map_or(!last.buy, |d| d.buy),
                lots,
                open: (!ins.is_empty()).then(|| average(&ins)),
                close: average(&outs),
                opened: ins.iter().map(|d| d.time).min(),
                closed: last.time,
                swap: group.iter().map(|d| d.swap).sum(),
                commission: group.iter().map(|d| d.commission).sum(),
                profit: group.iter().map(|d| d.profit).sum(),
                partial: ins.iter().map(|d| d.volume).sum::<f64>() > lots + 1e-9,
            })
        })
        .collect();
    out.sort_by_key(|t| std::cmp::Reverse((t.closed, t.position)));
    out
}

#[cfg(test)]
mod closed_tests {
    use super::*;
    use openview::mt5::Deal;

    #[test]
    fn deals_become_one_row_a_trade() {
        let d = |ticket, position, buy, entry, volume, price, profit, time| Deal { ticket, position, symbol: "XAUUSD".into(), buy, entry, volume, price, profit, commission: -1.0, swap: 0.0, time, reason: 0 };
        // Bought 0.3, closed in two parts; another still half open; one opened before the period.
        let deals = [d(1, 10, true, true, 0.3, 2000.0, 0.0, 100), d(2, 10, false, false, 0.1, 2003.0, 3.0, 200), d(3, 10, false, false, 0.2, 2006.0, 12.0, 300), d(4, 11, true, true, 0.2, 2000.0, 0.0, 150), d(5, 11, false, false, 0.1, 1999.0, -1.0, 250), d(6, 12, true, false, 0.1, 1990.0, 5.0, 50), d(7, 13, true, true, 0.1, 2000.0, 0.0, 400)];
        let got = closed_trades(&deals);
        assert_eq!(got.iter().map(|t| t.position).collect::<Vec<_>>(), [10, 11, 12], "the one still open is not listed");
        let first = &got[0];
        assert!(first.buy && !first.partial && (first.lots - 0.3).abs() < 1e-9 && (first.close - 2005.0).abs() < 1e-9 && first.open == Some(2000.0));
        assert_eq!((first.profit, first.commission), (15.0, -3.0));
        assert!(got[1].partial);
        assert!(got[2].open.is_none() && !got[2].buy, "a buy closed it, so it was a sell");
    }
}

enum Do {
    /// A video of closed trades, with this position picked.
    Replay(Option<u64>),
    Ask(Ask),
    Edit(Vec<u64>),
    Bulk(Bulk, Vec<u64>),
    Split(u64),
    Show(String),
}

/// Seconds for the tint behind a figure that changed to clear.
const FLASH: f32 = 0.6;

/// A live figure as painted last: its words, the words before, when they changed, whether it
/// went up, its value, and the frame.
#[derive(Clone)]
struct Figure {
    text: String,
    before: String,
    since: f64,
    up: bool,
    value: f64,
    pass: u64,
}

/// Note a live figure and tint its cell while a change is fresh. The real figure shows at
/// once; only what leads to it moves.
fn flashed(ui: &egui::Ui, id: egui::Id, text: &str, value: f64, pal: Palette) -> Figure {
    let ctx = ui.ctx();
    let (now, dt, pass) = (ctx.input(|i| i.time), f64::from(ctx.input(|i| i.predicted_dt)), ctx.cumulative_pass_nr());
    // A row that was out of sight has nothing to move from.
    let kept = ctx.data(|d| d.get_temp::<Figure>(id)).filter(|k| k.pass + 1 >= pass);
    let mut f = kept.unwrap_or(Figure { text: text.to_string(), before: String::new(), since: f64::MIN, up: true, value, pass });
    if f.text != text {
        f.before = std::mem::replace(&mut f.text, text.to_string());
        (f.since, f.up) = (now - dt, value >= f.value);
    }
    (f.value, f.pass) = (value, pass);
    ctx.data_mut(|d| d.insert_temp(id, f.clone()));
    let age = (now - f.since) as f32;
    if age < FLASH && ui.style().animation_time > 0.0 {
        let tint = if f.up { pal.up } else { pal.down };
        let left = 1.0 - motion::entered(ctx, age, FLASH);
        ui.painter().rect_filled(ui.max_rect().shrink2(vec2(0.0, 3.0)), 4.0, tint.gamma_multiply(0.22 * left));
    }
    f
}

/// A live figure whose changed digits roll in, up for a rise and down for a fall.
fn rolled(ui: &mut egui::Ui, id: egui::Id, text: &str, value: f64, pal: Palette, ink: Color32, font: egui::FontId) {
    let f = flashed(ui, id, text, value, pal);
    let whole = ui.painter().layout_no_wrap(text.to_string(), font.clone(), ink);
    let (rect, res) = ui.allocate_exact_size(whole.size(), Sense::hover());
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    let age = (ui.input(|i| i.time) - f.since) as f32;
    let t = if age < motion::TIME && ui.style().animation_time > 0.0 { motion::entered(ui.ctx(), age, motion::TIME) } else { 1.0 };
    if t >= 1.0 {
        ui.painter().galley(rect.min, whole, ink);
        return;
    }
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
    let way = if f.up { 1.0 } else { -1.0 };
    let old: Vec<char> = f.before.chars().rev().collect();
    let count = text.chars().count();
    // Digits line up from the right, where the units and decimals are.
    let mut right = rect.right();
    for (k, c) in text.chars().rev().enumerate().take(count) {
        let new = painter.layout_no_wrap(c.to_string(), font.clone(), ink);
        right -= new.size().x;
        let at = pos2(right, rect.top());
        if old.get(k) == Some(&c) {
            painter.galley(at, new, ink);
            continue;
        }
        painter.galley(at + vec2(0.0, way * rect.height() * (1.0 - t)), new, ink);
        if let Some(&was) = old.get(k) {
            let gone = ink.gamma_multiply(1.0 - t);
            painter.galley(at - vec2(0.0, way * rect.height() * t), painter.layout_no_wrap(was.to_string(), font.clone(), gone), gone);
        }
    }
}

/// Why the Closed list is empty.
fn nothing_closed(days: u32, connected: bool, on: bool) -> &'static str {
    match (connected, days) {
        (false, _) if !on => "No closed trades to show: MetaTrader 5 is off in Settings.",
        (false, _) => "No closed trades to show: MetaTrader 5 is not connected.",
        (true, 0..=1) => "No trade closed today. Pick a longer period above.",
        (true, 2..=7) => "No trade closed in the last 7 days. Pick a longer period above.",
        (true, 8..=30) => "No trade closed in the last 30 days. Pick a longer period above.",
        (true, _) => "No trade closed in the last year.",
    }
}

/// A row of a right-click menu; the menu goes away with the press.
fn entry(ui: &mut egui::Ui, glyph: &str, text: &str) -> bool {
    let hit = ui.button(format!("{glyph}  {text}")).clicked();
    if hit {
        ui.close();
    }
    hit
}

impl App {
    /// What can be done with an open row. Every one goes the way its button does, so
    /// confirmations, one-click and the lock hold here too.
    fn open_menu(&mut self, ui: &mut egui::Ui, g: &Group) -> Option<Do> {
        let mut act = None;
        let many = g.tickets.len() > 1;
        let all = &self.trade.positions;
        let tickets = |kind: Bulk, symbol: Option<&str>| all.iter().filter(|p| kind.takes(p) && symbol.is_none_or(|s| p.symbol == s)).map(|p| p.ticket).collect::<Vec<_>>();
        if entry(ui, icon::X, if many { "Close all of these" } else { "Close position" }) {
            act = Some(Do::Ask(if many { Ask::CloseMany(g.tickets.clone()) } else { Ask::Close(g.tickets[0]) }));
        }
        for (kind, symbol, glyph, text) in [
            (Bulk::CloseAll, Some(g.symbol.as_str()), icon::X_CIRCLE, format!("Close all {}", g.symbol)),
            (Bulk::CloseProfit, None, icon::TREND_UP, "Close all profitable".to_string()),
            (Bulk::CloseLoss, None, icon::TREND_DOWN, "Close all losing".to_string()),
            (Bulk::CloseAll, None, icon::X_CIRCLE, "Close all".to_string()),
        ] {
            let fit = tickets(kind, symbol);
            if ui.add_enabled(!fit.is_empty(), egui::Button::new(format!("{glyph}  {text}"))).clicked() {
                ui.close();
                act = Some(Do::Bulk(kind, fit));
            }
        }
        ui.separator();
        if entry(ui, icon::NOTE_PENCIL, "Set take profit and stop loss") {
            act = Some(Do::Edit(g.tickets.clone()));
        }
        for (set, text, sl, tp) in [(g.sl != Level::None, "Remove stop loss", Some(0.0), None), (g.tp != Level::None, "Remove take profit", None, Some(0.0))] {
            if ui.add_enabled(set, egui::Button::new(format!("{}  {text}", icon::ERASER))).clicked() {
                ui.close();
                act = Some(Do::Ask(Ask::Stops { tickets: g.tickets.clone(), sl, tp }));
            }
        }
        let fit = all.iter().filter(|p| g.tickets.contains(&p.ticket) && Bulk::Breakeven.takes(p)).map(|p| p.ticket).collect::<Vec<_>>();
        if ui.add_enabled(!fit.is_empty(), egui::Button::new(format!("{}  Breakeven", icon::EQUALS))).clicked() {
            ui.close();
            act = Some(Do::Bulk(Bulk::Breakeven, fit));
        }
        ui.separator();
        if entry(ui, icon::CHART_LINE_UP, "Show on chart") {
            act = Some(Do::Show(g.symbol.clone()));
        }
        if entry(ui, icon::COPY, if many { "Copy tickets" } else { "Copy ticket" }) {
            ui.ctx().copy_text(g.tickets.iter().map(u64::to_string).collect::<Vec<_>>().join(", "));
        }
        act
    }

    /// The top bar's pair: every trade on its own, or each side's average. It rules the
    /// chart's lines and the table of open positions alike.
    pub(in crate::app) fn every_switch(&mut self, ui: &mut egui::Ui, pal: Palette) {
        egui::Frame::new().stroke(Stroke::new(1.0, pal.line)).corner_radius(6).inner_margin(2).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let every = &mut self.state.chart.trading.all_lines;
            if sheets(ui, pal, 2, !*every, "Average: one line and one row for each symbol and side") {
                *every = false;
            }
            if sheets(ui, pal, 4, *every, "All: every trade on its own") {
                *every = true;
            }
        });
    }

    /// Open, Pending, Closed, each with its count and the chosen one underlined.
    fn trade_tabs(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let start = ui.cursor().min;
        for (tab, name, count) in [(Tab::Open, "Open", self.trade.positions.len()), (Tab::Pending, "Pending", self.trade.resting.len()), (Tab::Closed, "Closed", 0)] {
            let on = self.trade.tab == tab;
            let font = if on { bold(13.5) } else { theme::ui_font(13.5) };
            let ink = if on { pal.ink } else { pal.mute };
            let text = ui.painter().layout_no_wrap(name.to_string(), font, ink);
            let badge = (count > 0).then(|| ui.painter().layout_no_wrap(sides::badge(count), bold(11.0), pal.ink));
            let wide = text.size().x + badge.as_ref().map_or(0.0, |b| b.size().x + 20.0) + 14.0;
            let (r, res) = ui.allocate_exact_size(vec2(wide, if kit::finger() { 44.0 } else { 26.0 }), Sense::click());
            let y = r.center().y - 1.0;
            ui.painter().galley(pos2(r.left() + 7.0, y - text.size().y / 2.0), text.clone(), ink);
            if let Some(b) = badge {
                let at = Rect::from_center_size(pos2(r.right() - 7.0 - b.size().x / 2.0 - 7.0, y), b.size() + vec2(14.0, 3.0));
                ui.painter().rect_filled(at, 9.0, if on { pal.mute.gamma_multiply(0.55) } else { pal.line });
                ui.painter().galley(at.center() - b.size() / 2.0, b, pal.ink);
            }
            if on {
                let line = motion::mark(ui, "trade-tab", tab as usize, r, start);
                ui.painter().hline(line.x_range(), r.bottom() - 1.0, Stroke::new(2.0, pal.ink));
            }
            kit::ring(ui, &res, r, 3);
            res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, format!("{name} {count}")));
            if res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.trade.tab = tab;
            }
        }
    }

    /// Everything that can be done to many positions at once, behind the three dots.
    fn many_menu(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let mut bulk = None;
        let mut guards = false;
        let counts = Bulk::ALL.map(|(kind, ..)| (kind, pick(&self.trade.positions, kind, &self.trade.ticked).len()));
        let ticked = self.trade.positions.iter().filter(|p| self.trade.ticked.contains(&p.ticket)).count();
        let (locked, connected) = (self.trade.locked(), self.trade.account.is_some());
        let armed = self.trade.rules_on() && (self.trade.prefs.loss_limit > 0.0 || self.trade.prefs.profit_target > 0.0);
        let bare = self.trade.positions.is_empty();
        let button = egui::Button::new(RichText::new(icon::DOTS_THREE_VERTICAL).size(16.0)).frame_when_inactive(false).min_size(if kit::finger() { vec2(44.0, 44.0) } else { vec2(24.0, 24.0) });
        let (res, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
            ui.set_min_width(210.0);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            if bare {
                ui.label(RichText::new("No open positions").color(pal.mute));
                // Auto close is set up before a trade too.
                if !connected {
                    return;
                }
            } else {
                ui.label(RichText::new(if ticked > 0 { format!("The {ticked} ticked") } else { "All positions".into() }).size(12.0).color(if ticked > 0 { pal.accent } else { pal.mute }));
                for (kind, glyph, name) in Bulk::ALL {
                    let n = counts.iter().find(|x| x.0 == kind).map_or(0, |x| x.1);
                    let all = kind == Bulk::CloseAll;
                    let text = RichText::new(format!("{glyph}  {name}  {n}")).color(if all && n > 0 { pal.down } else { ui.visuals().text_color() });
                    if ui.add_enabled(n > 0, egui::Button::new(text)).clicked() {
                        bulk = Some(kind);
                    }
                }
            }
            ui.separator();
            let label = if locked { "Auto close: locked today" } else if armed { "Auto close: on" } else { "Auto close" };
            if ui.add_enabled(connected, egui::Button::new(format!("{}  {label}", icon::SHIELD_CHECK))).on_hover_text("Daily loss limit and profit target").clicked() {
                guards = true;
            }
        });
        if armed || locked {
            ui.painter().circle_filled(res.rect.right_top() + vec2(-6.0, 6.0), 3.0, if locked { pal.down } else { pal.accent });
        }
        let tip = if locked { "More. The daily loss limit was reached: no new trades today" } else if armed { "More. Auto close is on" } else { "More: actions on many positions" };
        named(res.on_hover_text(tip), "Actions on many positions");
        if guards {
            self.edit_guards();
        }
        if let Some(kind) = bulk {
            self.open_bulk(kind);
        }
    }

    /// The tab on show holds nothing and no warning needs the room. Closed keeps its room: it
    /// has the period to pick and says why it is empty.
    fn trade_empty(&self) -> bool {
        let t = &self.trade;
        let bare = match t.tab {
            Tab::Open => t.positions.is_empty(),
            Tab::Pending => t.resting.is_empty(),
            Tab::Closed => false,
        };
        bare && !t.held && (t.account.is_none() || t.blocked().is_none())
    }

    /// The positions panel shows only its tab row: folded by hand, or with nothing to show.
    pub(in crate::app) fn trade_shut(&self) -> bool {
        self.state.folded.trade || !self.trade.peek && self.trade_empty()
    }

    /// The panel along the bottom.
    pub(in crate::app) fn trade_panel(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let account = self.trade.account.clone();
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().interact_size.y = ROW;
        ui.spacing_mut().button_padding = vec2(8.0, 3.0);
        let high = if kit::finger() { 44.0 } else { 28.0 };
        ui.allocate_ui_with_layout(vec2(ui.available_width(), high), Layout::right_to_left(Align::Center), |ui| {
            self.fold_button(ui, pal, openview::tiles::Card::Trade, crate::app::dock::head_size());
            self.many_menu(ui, pal);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                self.trade_tabs(ui, pal);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.account_line(ui, pal, account.as_ref()));
            });
        });
        if !self.trade_empty() {
            self.trade.peek = false;
        }
        // While it folds, the table is covered and not gone at once.
        if self.trade_shut() && motion::presence(ui.ctx(), egui::Id::unique(("fold", "Trade")), true) >= 1.0 {
            return;
        }
        if let Some(why) = account.as_ref().filter(|_| !self.trade.held).and(self.trade.blocked()) {
            egui::Frame::new().fill(AMBER.gamma_multiply(0.14)).inner_margin(egui::Margin::symmetric(10, 2)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("{}  {why}", icon::WARNING)).font(bold(12.0)).color(AMBER));
            });
        }
        if self.trade.held {
            egui::Frame::new().fill(AMBER.gamma_multiply(0.14)).inner_margin(egui::Margin::symmetric(10, 2)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}  Trading is locked", icon::LOCK_SIMPLE)).font(bold(12.0)).color(AMBER));
                    if ui.small_button("Unlock").clicked() {
                        self.ask_unlock();
                    }
                });
            });
        }
        let turn = motion::Page::start(ui, "trade-tab", match self.trade.tab {
            Tab::Open => usize::from(self.state.chart.trading.all_lines),
            Tab::Pending => 2,
            Tab::Closed => 3,
        });
        let act = match self.trade.tab {
            Tab::Open => self.open_table(ui, pal, account.as_ref()),
            Tab::Pending => self.pending_table(ui, pal),
            Tab::Closed => self.closed_table(ui, pal),
        };
        turn.end(ui);
        match act {
            Some(Do::Ask(a)) => _ = self.request(a),
            Some(Do::Edit(tickets)) => self.edit_stops(tickets, None, None),
            Some(Do::Bulk(kind, tickets)) => self.bulk_or_run(BulkBox::of(kind, tickets, &self.trade.positions)),
            Some(Do::Split(ticket)) => self.trade.split = Some((ticket, Default::default())),
            Some(Do::Show(s)) => self.set_symbol(Symbol::new(Source::Mt5, &s)),
            Some(Do::Replay(position)) => {
                let ctx = ui.ctx().clone();
                self.open_replay(&ctx, position);
            }
            None => {}
        }
    }

    /// What the account is worth and the one-click switch, from the right; what does not fit
    /// is left out, and hovering the profit always has it.
    fn account_line(&mut self, ui: &mut egui::Ui, pal: Palette, account: Option<&Account>) {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        // Which account, and the way to another one.
        let login = account.map_or(String::new(), |a| format!(" {}", a.login));
        let switch = ui.button(RichText::new(format!("{}{login}", icon::ARROWS_LEFT_RIGHT)).size(12.0)).on_hover_text("Change the MetaTrader account");
        if named(switch, "Change account").clicked() {
            self.switching.open = true;
        }
        let Some(a) = account else {
            ui.label(RichText::new(if self.trade.prefs.mt5.any() { "MetaTrader 5 not connected" } else { "MetaTrader 5 is off in Settings" }).color(pal.mute));
            return;
        };
        let mut on = self.trade.one_click();
        let text = format!("{}  One-click {}", icon::LIGHTNING, if on { "on" } else { "off" });
        let fits = |ui: &egui::Ui, wide: f32| ui.available_width() > wide;
        if fits(ui, 110.0) {
            ui.add_space(6.0);
            let res = ui.toggle_value(&mut on, RichText::new(text).size(12.0)).on_hover_text("On: every button acts on one press, with no confirmation box. You read a warning first. It switches off when the MetaTrader account changes.");
            if res.changed() {
                if on {
                    self.ask_unlock();
                }
                self.trade.want_one_click(on);
            }
        }
        let both = |v: f64, text: String| openview::convert::both(text, v, &a.currency);
        let (balance, free) = (both(a.balance, openview::core::money(a.balance)), both(a.free, openview::core::money(a.free)));
        let mut all = format!("Balance {balance} {cur}\nEquity {} {cur}\nFree margin {free} {cur}", both(a.equity, openview::core::money(a.equity)), cur = a.currency);
        if a.ping > 0.0 {
            all += &format!("\nTime to your broker {:.0} ms", a.ping);
        }
        let ping = if a.ping > 0.0 { format!("{:.0} ms", a.ping) } else { String::new() };
        let mut left = ui.available_width() - 12.0;
        let mut shown = Vec::new();
        let kind = if a.demo { figure(pal, "Demo", "", pal.mute, 12.0) } else { figure(pal, "", &format!("{}  Real money", icon::SEAL_WARNING), pal.down, 12.0) };
        for (order, job) in [
            (1, figure(pal, "Profit", &both(a.profit, format!("{} {}", money(a.profit), a.currency)), result(pal, a.profit), 13.0)),
            (0, kind),
            (2, figure(pal, "Equity", &both(a.equity, openview::core::money(a.equity)), pal.ink, 12.5)),
            (3, figure(pal, "Balance", &balance, pal.ink, 12.5)),
            (4, figure(pal, "Free", &free, pal.ink, 12.5)),
            (5, figure(pal, "Ping", &ping, pal.ink, 12.5)),
        ] {
            let wide = ui.fonts_mut(|f| f.layout_job(job.clone())).size().x + 16.0;
            if order == 5 && ping.is_empty() || wide > left {
                continue;
            }
            left -= wide;
            shown.push((order, job));
        }
        shown.sort_by_key(|s| std::cmp::Reverse(s.0));
        for (_, job) in shown {
            ui.label(job).on_hover_text(format!("{} on {}\n{all}", a.login, a.server));
            ui.add_space(10.0);
        }
    }

    fn open_table(&mut self, ui: &mut egui::Ui, pal: Palette, account: Option<&Account>) -> Option<Do> {
        if self.trade.positions.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new("No open positions. Pick a MetaTrader symbol and press Buy or Sell.").color(pal.mute));
            return None;
        }
        let every = self.state.chart.trading.all_lines;
        let rows: Vec<Group> = if every { self.trade.positions.iter().map(|p| sides::joined(&[p])).collect() } else { sides::groups(&self.trade.positions) };
        let currency = account.map_or("", |a| a.currency.as_str());
        // What matters least goes first where there is little width; symbol, side, profit and
        // the row's buttons stay.
        let avail = ui.available_width().max(LEAST);
        let at = |width: f32, share: f32| if avail > width { share } else { 0.0 };
        let tools = 3.0 * 26.0 + 8.0;
        let tick = if every { 20.0 } else { 0.0 };
        let stops = if avail > 1250.0 { 1.7 } else { 0.9 };
        let mut w = widths(avail - tools - tick - 16.0, &[1.5, 0.75, 0.75, at(560.0, 1.0), at(760.0, 1.0), at(640.0, stops), at(640.0, stops), at(1050.0, 0.8), at(940.0, 1.5), at(860.0, 0.8), 1.1]);
        w.insert(0, tick);
        w.push(tools);
        let right = [false, false, false, true, true, true, true, true, true, false, true, true, true];
        let of = |name: &str| if currency.is_empty() { name.to_string() } else { format!("{name}, {currency}") };
        let names = ["".into(), "Symbol".into(), "Type".into(), "Volume, lot".into(), "Open price".into(), "Current price".into(), "T/P".into(), "S/L".into(), "Position".into(), "Open time".into(), of("Swap"), of("P/L"), "".into()];
        // Room before the time, which starts at its left while the ticket ends at its right.
        heads(ui, pal, &w, &right, &names.map(|n: String| if n == "Open time" { format!("   {n}") } else { n }));
        let mut act = None;
        let key = |g: &Group| if every { g.tickets[0] } else { print(&(&g.symbol, g.buy)) };
        let moves = motion::Rows::new(ui, ("open", every), &rows.iter().map(key).collect::<Vec<_>>(), HIGH);
        egui::ScrollArea::vertical().id_salt(("open-rows", every)).auto_shrink([false, false]).show_rows(ui, HIGH, rows.len(), |ui, seen| {
            for i in seen {
                let g = &rows[i];
                let many = g.tickets.len() > 1;
                let per_unit = self.trade.values.get(&g.symbol).copied().unwrap_or(0.0);
                let digits = usize::from(self.digits(&g.symbol, g.now));
                let waiting = self.trade.sent.values().any(|s| g.tickets.contains(&s.ticket));
                let what = format!("{} {} {}", if g.buy { "buy" } else { "sell" }, lots(g.lots), g.symbol);
                moves.show(ui, key(g), |ui| {
                let line = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), HIGH));
                let over = motion::over(ui.ctx(), egui::Id::unique(("open-row", key(g))), ui.rect_contains_pointer(line), motion::CLOSE, motion::CLOSE);
                if over > 0.0 {
                    ui.painter().rect_filled(line, 0.0, pal.panel2.gamma_multiply(over));
                }
                // Under the cells, so that their own buttons stay on top.
                let row = ui.interact(line, egui::Id::unique(("open-menu", key(g))), Sense::click());
                row.context_menu(|ui| {
                    if let Some(picked) = self.open_menu(ui, g) {
                        act = Some(picked);
                    }
                });
                ui.push_id(g.tickets[0], |ui| cells(ui, HIGH, &w, &right, |ui, k| {
                    if waiting {
                        ui.disable();
                    }
                    match k {
                        0 => {
                            let ticket = g.tickets[0];
                            let mut on = self.trade.ticked.contains(&ticket);
                            let res = motion::check(ui, &mut on, "");
                            res.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, !waiting, on, format!("Select {} {ticket}", g.symbol)));
                            if res.changed() {
                                if on {
                                    self.trade.ticked.insert(ticket);
                                } else {
                                    self.trade.ticked.remove(&ticket);
                                }
                            }
                        }
                        1 => {
                            self.marks.mt5(ui, &self.trade.specs, &g.symbol);
                            let name = egui::Button::new(RichText::new(&g.symbol).font(bold(13.0))).frame(false);
                            if ui.add(name).on_hover_text(format!("Show {} on the chart", g.symbol)).clicked() {
                                act = Some(Do::Show(g.symbol.clone()));
                            }
                            if many {
                                chip(ui, pal, &sides::badge(g.tickets.len()));
                            }
                        }
                        2 => side(ui, g.buy, ""),
                        3 => _ = ui.label(lots(g.lots)),
                        4 => _ = ui.label(format!("{}{:.digits$}", if many { "≈ " } else { "" }, g.open)),
                        5 => {
                            let font = egui::TextStyle::Body.resolve(ui.style());
                            let ink = ui.visuals().text_color();
                            rolled(ui, egui::Id::unique(("live-price", key(g))), &format!("{:.digits$}", g.now), g.now, pal, ink, font);
                        }
                        6 | 7 => {
                            let level = if k == 6 { g.tp } else { g.sl };
                            let name = if k == 6 { "Take profit" } else { "Stop loss" };
                            let text = match level {
                                Level::None => "Add".to_string(),
                                Level::Mixed => "Different".to_string(),
                                Level::One(v) => format!("{v:.digits$}"),
                            };
                            let ink = if level == Level::None { pal.mute } else { pal.ink };
                            // The price, then what it brings; laid out from the right.
                            let gain = match level {
                                Level::One(v) if per_unit > 0.0 => Some(gain_at(g.open, g.buy, g.lots, per_unit, v)),
                                _ => None,
                            };
                            if let Some(gain) = gain.filter(|_| stops > 1.0) {
                                ui.label(RichText::new(cash(gain, currency)).size(12.0).color(result(pal, gain))).on_hover_text("If it hits, an estimate");
                            }
                            if link(ui, &text, ink, &format!("{name} of {what}: {text}")) {
                                act = Some(Do::Edit(g.tickets.clone()));
                            }
                            if let Some(gain) = gain.filter(|_| stops <= 1.0) {
                                ui.response().on_hover_text(format!("{} if it hits, an estimate", cash(gain, currency)));
                            }
                        }
                        8 => {
                            if !many {
                                ui.label(RichText::new(g.tickets[0].to_string()).color(pal.mute));
                            }
                        }
                        9 => {
                            ui.label(format!("   {}", long_time(g.time, ui.available_width())));
                        }
                        10 => _ = ui.label(if g.swap.abs() < 0.005 { "0".into() } else { money(g.swap) }),
                        11 if waiting => badge(ui, "SENDING", pal.accent),
                        11 => {
                            let text = money(g.profit);
                            let id = egui::Id::unique(("live-profit", key(g)));
                            if let Some(more) = openview::convert::also(g.profit, currency) {
                                flashed(ui, id, &text, g.profit, pal);
                                stacked(ui, &text, &more, result(pal, g.profit), pal.mute);
                                return;
                            }
                            let font = super::super::pill::fit(ui.painter(), &text, theme::ui_font(13.5), ui.available_width());
                            rolled(ui, id, &text, g.profit, pal, result(pal, g.profit), font);
                        }
                        _ => {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.spacing_mut().button_padding = vec2(3.0, 2.0);
                            if tool(ui, icon::X, if many { "Close all of these" } else { "Close position" }, &g.symbol, true, false) {
                                act = Some(Do::Ask(if many { Ask::CloseMany(g.tickets.clone()) } else { Ask::Close(g.tickets[0]) }));
                            }
                            if tool(ui, icon::NOTE_PENCIL, "Take profit and stop loss", &g.symbol, true, false) {
                                act = Some(Do::Edit(g.tickets.clone()));
                            }
                            let spec = self.trade.specs.get(&g.symbol).cloned().unwrap_or_default();
                            let armed = !many && self.trade.prefs.splits.contains_key(&g.tickets[0]);
                            let more = ui.menu_button(RichText::new(icon::DOTS_THREE).color(if armed { pal.accent } else { ui.visuals().text_color() }), |ui| {
                                let mine: Vec<&Position> = self.trade.positions.iter().filter(|p| g.tickets.contains(&p.ticket)).collect();
                                for (kind, glyph, name) in [(Bulk::Breakeven, icon::EQUALS, "Breakeven"), (Bulk::Half, icon::DIVIDE, "Close half"), (Bulk::Reverse, icon::ARROWS_LEFT_RIGHT, "Reverse")] {
                                    let fit: Vec<u64> = mine.iter().filter(|p| kind.takes(p) && (kind != Bulk::Half || half(p.volume, &spec).is_some())).map(|p| p.ticket).collect();
                                    if ui.add_enabled(!fit.is_empty(), egui::Button::new(format!("{glyph}  {name}"))).clicked() {
                                        act = Some(Do::Bulk(kind, fit));
                                    }
                                }
                                if !many && ui.button(format!("{}  Split take profit{}", icon::STAIRS, if armed { ": on" } else { "" })).clicked() {
                                    act = Some(Do::Split(g.tickets[0]));
                                }
                            });
                            named(more.response.on_hover_text("More"), &format!("More for {what}"));
                        }
                    }
                }));
                });
            }
            moves.end(ui);
        });
        act
    }

    fn pending_table(&mut self, ui: &mut egui::Ui, pal: Palette) -> Option<Do> {
        if self.trade.resting.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new("No waiting orders. Choose Pending in the order ticket to place one.").color(pal.mute));
            return None;
        }
        let avail = ui.available_width().max(LEAST);
        let at = |width: f32, share: f32| if avail > width { share } else { 0.0 };
        let w = widths(avail, &[1.5, 1.0, 0.8, 1.0, at(560.0, 1.0), at(640.0, 1.0), at(640.0, 1.0), at(860.0, 0.9), at(760.0, 1.5), 0.4]);
        let right = [false, false, true, true, true, true, true, true, false, true];
        heads(ui, pal, &w, &right, &["Symbol", "Type", "Volume, lot", "Open price", "Current price", "T/P", "S/L", "Order", "   Placed", ""].map(String::from));
        let mut act = None;
        let moves = motion::Rows::new(ui, "pending", &self.trade.resting.iter().map(|o| o.ticket).collect::<Vec<_>>(), HIGH);
        egui::ScrollArea::vertical().id_salt("pending-rows").auto_shrink([false, false]).show_rows(ui, HIGH, self.trade.resting.len(), |ui, seen| {
            for i in seen {
                let o = &self.trade.resting[i];
                let digits = usize::from(self.digits(&o.symbol, o.price));
                let now = self.books.get(&Symbol::new(Source::Mt5, &o.symbol)).map(|&(bid, ask)| if o.buy { ask } else { bid });
                let waiting = self.trade.sent.values().any(|s| s.ticket == o.ticket);
                moves.show(ui, o.ticket, |ui| {
                let line = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), HIGH));
                ui.interact(line, egui::Id::unique(("pending-menu", o.ticket)), Sense::click()).context_menu(|ui| {
                    if entry(ui, icon::X, "Cancel order") {
                        act = Some(Do::Ask(Ask::Cancel(o.ticket)));
                    }
                    if entry(ui, icon::CHART_LINE_UP, "Show on chart") {
                        act = Some(Do::Show(o.symbol.clone()));
                    }
                    if entry(ui, icon::COPY, "Copy ticket") {
                        ui.ctx().copy_text(o.ticket.to_string());
                    }
                });
                ui.push_id(o.ticket, |ui| cells(ui, HIGH, &w, &right, |ui, k| {
                    if waiting {
                        ui.disable();
                    }
                    let level = |ui: &mut egui::Ui, v: f64| _ = if v > 0.0 { ui.label(format!("{v:.digits$}")) } else { ui.label(RichText::new("—").color(pal.mute)) };
                    match k {
                        0 => {
                            self.marks.mt5(ui, &self.trade.specs, &o.symbol);
                            let name = egui::Button::new(RichText::new(&o.symbol).font(bold(13.0))).frame(false);
                            if ui.add(name).on_hover_text(format!("Show {} on the chart", o.symbol)).clicked() {
                                act = Some(Do::Show(o.symbol.clone()));
                            }
                        }
                        1 => side(ui, o.buy, if o.stop { " Stop" } else { " Limit" }),
                        2 => _ = ui.label(lots(o.volume)),
                        3 => level(ui, o.price),
                        4 => level(ui, now.unwrap_or(0.0)),
                        5 => level(ui, o.tp),
                        6 => level(ui, o.sl),
                        7 => _ = ui.label(RichText::new(o.ticket.to_string()).color(pal.mute)),
                        8 => {
                            if o.time > 0 {
                                ui.label(format!("   {}", long_time(o.time, ui.available_width())));
                            }
                        }
                        _ => {
                            if tool(ui, icon::X, "Cancel order", &o.symbol, true, false) {
                                act = Some(Do::Ask(Ask::Cancel(o.ticket)));
                            }
                        }
                    }
                }));
                });
            }
            moves.end(ui);
        });
        act
    }

    fn closed_table(&mut self, ui: &mut egui::Ui, pal: Palette) -> Option<Do> {
        let mut act = None;
        let before = self.trade.days;
        let trades = closed_trades(&self.trade.deals);
        // Every deal's money, so that the commission of a trade still open counts too.
        let sum: f64 = self.trade.deals.iter().map(|d| d.profit + d.commission + d.swap).sum();
        let (wins, losses) = (trades.iter().filter(|t| t.net() > 0.0).count(), trades.iter().filter(|t| t.net() < 0.0).count());
        let volume: f64 = trades.iter().map(|t| t.lots).sum();
        let picked = trades.iter().filter(|t| self.replay.chosen.contains(&t.position)).count();
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            let mut mark = motion::Choice::new(ui);
            for (days, label) in [(1, "Today"), (7, "Week"), (30, "Month"), (365, "Year")] {
                mark.value(ui, &mut self.trade.days, days, label);
            }
            mark.end(ui, "closed-days");
            let label = if picked > 0 { format!("Replay video ({picked})") } else { "Replay video".to_string() };
            if cfg!(not(target_os = "android")) {
                let button = egui::Button::new(format!("{}  {label}", egui_phosphor::regular::FILM_STRIP));
                if ui.add_enabled(!trades.is_empty(), button).on_disabled_hover_text("A video needs a closed trade").clicked() {
                    act = Some(Do::Replay(None));
                }
            }
            if trades.is_empty() && sum == 0.0 {
                return;
            }
            ui.add_space(10.0);
            let cur = self.trade.account.as_ref().map_or("", |a| a.currency.as_str());
            ui.label(figure(pal, "Total for this period", &openview::convert::both(money(sum), sum, cur), result(pal, sum), 13.5));
            ui.add_space(10.0);
            ui.label(RichText::new(format!("{} trades · {volume:.2} lots · {wins} won · {losses} lost", trades.len())).color(pal.mute).size(12.0));
        });
        ui.add_space(2.0);
        if before != self.trade.days {
            self.feeds.history(self.trade.days);
        }
        if trades.is_empty() {
            ui.add_space(8.0);
            let why = nothing_closed(self.trade.days, self.trade.account.is_some(), self.trade.prefs.mt5.any());
            ui.label(RichText::new(why).color(pal.mute));
            return act;
        }
        let avail = ui.available_width().max(LEAST);
        let at = |width: f32, share: f32| if avail > width { share } else { 0.0 };
        let w = widths(avail, &[0.3, 1.5, 0.8, 0.8, 1.0, 1.0, at(640.0, 1.5), at(640.0, 1.5), at(860.0, 0.8), at(940.0, 0.9), 1.1]);
        let right = [false, false, false, true, true, true, true, true, true, true, true];
        let cur = self.trade.account.as_ref().map_or(String::new(), |a| format!(", {}", a.currency));
        let names = ["", "Symbol", "Type", "Volume, lot", "Open price", "Close price", "Opened", "Closed", "Swap", "Commission", &format!("P/L{cur}")].map(String::from);
        let mut all = !trades.is_empty() && picked == trades.len();
        cells(ui, 22.0, &w, &right, |ui, k| match k {
            0 => {
                if motion::check(ui, &mut all, "").on_hover_text("Pick all").changed() {
                    for t in &trades {
                        if all {
                            self.replay.chosen.insert(t.position);
                        } else {
                            self.replay.chosen.remove(&t.position);
                        }
                    }
                }
            }
            _ => _ = ui.label(RichText::new(&names[k]).size(12.0).color(pal.mute)),
        });
        egui::ScrollArea::vertical().id_salt("closed-rows").auto_shrink([false, false]).show_rows(ui, HIGH, trades.len(), |ui, seen| {
            for t in &trades[seen] {
                let total = t.net();
                let digits = usize::from(self.digits(&t.symbol, t.close));
                let line = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), HIGH));
                ui.interact(line, egui::Id::unique(("closed-menu", t.position)), Sense::click()).context_menu(|ui| {
                    if cfg!(not(target_os = "android")) && entry(ui, egui_phosphor::regular::FILM_STRIP, "Replay video") {
                        act = Some(Do::Replay(Some(t.position)));
                    }
                    if entry(ui, icon::CHART_LINE_UP, "Show on chart") {
                        act = Some(Do::Show(t.symbol.clone()));
                    }
                    if entry(ui, icon::COPY, "Copy position number") {
                        ui.ctx().copy_text(t.position.to_string());
                    }
                });
                let price = |v: Option<f64>| v.map_or("—".to_string(), |v| format!("{v:.digits$}"));
                let small = |v: f64| if v.abs() < 0.005 { "0".into() } else { money(v) };
                ui.push_id(t.position, |ui| cells(ui, HIGH, &w, &right, |ui, k| match k {
                    0 => {
                        let mut on = self.replay.chosen.contains(&t.position);
                        if motion::check(ui, &mut on, "").changed() {
                            if on {
                                self.replay.chosen.insert(t.position);
                            } else {
                                self.replay.chosen.remove(&t.position);
                            }
                        }
                    }
                    1 => {
                        self.marks.mt5(ui, &self.trade.specs, &t.symbol);
                        ui.label(RichText::new(&t.symbol).font(bold(13.0)));
                    }
                    2 => side(ui, t.buy, if t.partial { ", part" } else { "" }),
                    3 => _ = ui.label(lots(t.lots)),
                    4 => _ = ui.label(price(t.open)),
                    5 => _ = ui.label(price(Some(t.close))),
                    6 => _ = ui.label(t.opened.map_or("earlier".to_string(), |o| long_time(o, ui.available_width()))),
                    7 => _ = ui.label(long_time(t.closed, ui.available_width())),
                    8 => _ = ui.label(small(t.swap)),
                    9 => _ = ui.label(small(t.commission)),
                    _ => {
                        let cur = self.trade.account.as_ref().map_or("", |a| a.currency.as_str());
                        if let Some(more) = openview::convert::also(total, cur).filter(|_| total != 0.0) {
                            stacked(ui, &money(total), &more, result(pal, total), pal.mute);
                            return;
                        }
                        ui.label(RichText::new(money(total)).color(result(pal, total)));
                    }
                }));
            }
        });
        act
    }
}
