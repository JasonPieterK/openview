//! The order ticket at the right of the chart, in three forms: regular (pick a side, fill it
//! in, confirm), one-click, and risk calculator (what may be lost and the stop give the lots).

use super::stops_box::{stepped, worth_line};
use super::*;
use crate::form::{self, Field, Side};
use openview::sides::{self, Basis, Unit};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) enum Kind {
    #[default]
    Regular,
    OneClick,
    Risk,
}

impl Kind {
    const ALL: [(Kind, &'static str); 3] = [(Kind::Regular, "Regular form"), (Kind::OneClick, "One-click form"), (Kind::Risk, "Risk calculator form")];
}

/// The person's choices in the ticket, kept in `trade.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Choices {
    kind: Kind,
    /// Take profit and stop loss in the regular form, then in the risk form.
    units: [Unit; 4],
    /// The risk is a share of the balance, not money.
    risk_percent: bool,
    /// In pips, as typed; empty is the standard.
    deviation: String,
    more: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Choices { kind: Kind::Regular, units: [Unit::Price, Unit::Price, Unit::Pips, Unit::Pips], risk_percent: false, deviation: String::new(), more: false }
    }
}

/// What is typed for the order at hand.
#[derive(Default)]
pub(super) struct Form {
    symbol: String,
    side: Option<bool>,
    pending: bool,
    price: String,
    /// The price was typed, so picking the other side does not move it.
    placed: bool,
    volume: String,
    /// The shared volume `volume` was last written from.
    lots: f64,
    risk: String,
    /// Take profit, stop loss.
    stops: [String; 2],
    /// What the terminal was last asked to work out, and when.
    asked: Option<(String, bool, f64, f64, Instant)>,
}

/// A line on the chart for an order not sent yet.
#[derive(Clone)]
pub(crate) struct Draft {
    pub at: f64,
    pub name: &'static str,
    pub color: Color32,
}

/// Limit or stop, for an order that waits at `at` while it would be done at `now`.
fn waits(buy: bool, at: f64, now: f64) -> &'static str {
    if (at > now) == buy { "Stop" } else { "Limit" }
}

/// Where a new waiting order is offered: a little better than the price now.
fn offered(buy: bool, bid: f64, ask: f64, digits: u8) -> f64 {
    let far = (sides::pip(digits) * 10.0).max((ask - bid) * 2.0);
    if buy { ask - far } else { bid + far }
}

/// The volume typed, when the broker takes it.
fn volume_of(text: &str, spec: &Spec) -> Result<f64, String> {
    let v = openview::core::parse_price(text).filter(|v| *v > 0.0).ok_or("Type a volume, like 0.01.")?;
    if v < spec.min - 1e-9 {
        return Err(format!("The smallest volume is {} lots.", lots(spec.min)));
    }
    if spec.max > 0.0 && v > spec.max + 1e-9 {
        return Err(format!("The largest volume is {} lots.", lots(spec.max)));
    }
    Ok(if spec.name.is_empty() { v } else { spec.clamp(v) })
}

/// The deviation typed in pips, as the points sent with the order.
fn deviation_of(text: &str, digits: u8) -> Result<Option<u32>, &'static str> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    openview::core::parse_price(text).map(|v| Some(sides::points(v, digits))).ok_or("Type the deviation in pips, like 2.")
}

/// A name at the left and its figure at the right.
fn fact(ui: &mut egui::Ui, pal: Palette, name: &str, value: &str, help: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).size(12.0).color(pal.mute));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (r, res) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
            if !help.is_empty() {
                ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::QUESTION, theme::ui_font(13.0), pal.mute);
                res.on_hover_text(help);
            }
            ui.label(RichText::new(value).size(12.0));
        });
    });
}

fn wide_button(ui: &mut egui::Ui, enabled: bool, text: &str, fill: Color32, ink: Color32) -> bool {
    let b = egui::Button::new(RichText::new(text).font(bold(13.5)).color(ink)).fill(fill).corner_radius(4).min_size(vec2(ui.available_width(), if kit::finger() { 46.0 } else { 36.0 }));
    // Centred: egui sets a button's words by the layout around it.
    ui.vertical_centered_justified(|ui| ui.add_enabled(enabled, b)).inner.clicked()
}

impl App {
    /// The symbol the ticket is for: the active chart's, when MetaTrader has it.
    fn ticket_symbol(&self) -> Option<String> {
        let s = &self.state.layout.panes[self.active].symbol;
        (s.src == Source::Mt5).then(|| s.name.clone())
    }

    /// The folded ticket: open it again, or go straight to a side.
    pub(in crate::app) fn order_strip(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        for (buy, name, tip) in [(false, "S", "New Sell order"), (true, "B", "New Buy order")] {
            let fill = theme::side(buy);
            let side = if kit::finger() { 44.0 } else { 28.0 };
            let (r, res) = ui.allocate_exact_size(vec2(side, side), Sense::click());
            ui.painter().rect_filled(r, 4.0, if res.hovered() { fill.lerp_to_gamma(Color32::WHITE, 0.12) } else { fill });
            ui.painter().text(r.center(), Align2::CENTER_CENTER, name, bold(13.0), crate::canvas::ink_on(fill));
            kit::ring(ui, &res, r, 4);
            if named(res.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip), tip).clicked() {
                self.state.folded.order = false;
                self.trade.form.side = Some(buy);
            }
        }
    }

    /// The same ticket as a sheet, on a phone.
    pub(in crate::app) fn order_sheet(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(t) = dialog_open(ctx, "order", self.trade.sheet) else { return };
        let mut open = true;
        dialog(ctx, "", "order", t, &mut open, |ui| {
            kit::width(ui, 300.0);
            self.order_card(ui, pal, true);
        });
        self.trade.sheet &= open;
    }

    pub(in crate::app) fn order_card(&mut self, ui: &mut egui::Ui, pal: Palette, sheet: bool) {
        let symbol = self.ticket_symbol();
        let account = self.trade.account.clone().unwrap_or_default();
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.allocate_ui_with_layout(vec2(ui.available_width(), if kit::finger() || sheet { 44.0 } else { 26.0 }), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if !sheet {
                self.fold_button(ui, pal, Card::Order, crate::app::dock::head_size());
            } else if named(ui.add(egui::Button::new(RichText::new(icon::X).size(16.0)).frame_when_inactive(false).min_size(vec2(44.0, 44.0))), "Close").clicked() {
                self.trade.sheet = false;
            }
            if self.trade.account.is_some() {
                let (word, ink) = if account.demo { ("Demo", pal.mute) } else { ("Real", pal.down) };
                ui.label(RichText::new(word).size(11.5).color(ink)).on_hover_text(format!("{} on {}", account.login, account.server));
                ui.add_space(4.0);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| match &symbol {
                Some(s) => {
                    self.marks.mt5(ui, &self.trade.specs, s);
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(s).font(bold(14.0))).truncate());
                }
                None => _ = ui.label(RichText::new("Order ticket").font(bold(13.0))),
            });
        });
        let quote = symbol.as_ref().and_then(|s| self.books.get(&Symbol::new(Source::Mt5, s)).copied()).filter(|q| q.0 > 0.0 && q.1 > 0.0);
        let (Some(symbol), Some(quote)) = (symbol, quote) else {
            let why = if self.trade.account.is_none() {
                "MetaTrader 5 is not connected. Open it and log in; the ticket fills in by itself."
            } else if self.ticket_symbol().is_none() {
                "This chart's prices come from Binance. Pick a MetaTrader symbol to trade."
            } else {
                "Waiting for a price from MetaTrader."
            };
            ui.add(egui::Label::new(RichText::new(why).color(pal.mute)).wrap());
            return;
        };
        if self.trade.form.symbol != symbol {
            self.trade.form = Form { symbol: symbol.clone(), risk: std::mem::take(&mut self.trade.form.risk), side: self.trade.form.side.filter(|_| self.trade.form.symbol.is_empty()), ..Form::default() };
        }
        egui::ScrollArea::vertical().id_salt("order-form").auto_shrink([false, sheet]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            // Clear of the scroll bar, so that it lies over nothing.
            ui.set_max_width(ui.available_width() - 5.0);
            self.ticket_form(ui, pal, &symbol, quote, &account);
        });
    }

    fn ticket_form(&mut self, ui: &mut egui::Ui, pal: Palette, symbol: &str, (bid, ask): (f64, f64), account: &Account) {
        let id = egui::Id::unique("order-card");
        let digits = self.digits(symbol, bid);
        let spec = self.trade.specs.get(symbol).cloned().unwrap_or_default();
        let per_unit = self.trade.values.get(symbol).copied().unwrap_or(0.0);
        if self.trade.held && ui.add(egui::Button::new(format!("{}  Unlock trading", icon::LOCK_SIMPLE)).min_size(vec2(ui.available_width(), 36.0))).clicked() {
            self.ask_unlock();
        }
        let blocked = self.trade.blocked().map(str::to_string).or_else(|| self.trade.locked().then(|| "The daily loss limit is reached; no new trades today.".into()));
        let one_click_on = self.trade.one_click();
        // The volume is shared with orders from the chart and the agent; a change there shows here.
        let shared = self.trade.volume_for(symbol);
        let mut choices = self.trade.prefs.ticket.clone();
        let mut form = std::mem::take(&mut self.trade.form);
        if form.lots != shared {
            form.volume = lots(shared);
            form.lots = shared;
        }
        // The one-click form is one-click itself. Switched off elsewhere, or by a change of
        // account, the ticket goes back to the form that asks.
        if choices.kind == Kind::OneClick && self.trade.account.is_some() && !one_click_on && !self.trade.ask_one_click {
            choices.kind = Kind::Regular;
        }

        let shown = Kind::ALL.iter().find(|k| k.0 == choices.kind).map_or("", |k| k.1);
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = if kit::finger() { 46.0 } else { 34.0 };
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, pal.line);
            let radius = egui::CornerRadius::same(4);
            let w = &mut ui.visuals_mut().widgets;
            for w in [&mut w.inactive, &mut w.hovered, &mut w.open] {
                w.corner_radius = radius;
            }
            let was = choices.kind;
            egui::ComboBox::from_id_salt("order-kind").width(ui.available_width()).selected_text(RichText::new(shown).size(13.5)).show_ui(ui, |ui| {
                for (kind, name) in Kind::ALL {
                    ui.selectable_value(&mut choices.kind, kind, name);
                }
            });
            if was != choices.kind {
                form.side = None;
                // Picking it shows the warning first; leaving it asks for every order again.
                if choices.kind == Kind::OneClick && !one_click_on {
                    self.ask_unlock();
                    self.trade.want_one_click(true);
                } else if was == Kind::OneClick {
                    self.trade.want_one_click(false);
                }
            }
        });
        let kind = choices.kind;
        let turn = motion::Page::start(ui, "order-kind", Kind::ALL.iter().position(|k| k.0 == kind).unwrap_or(0));

        // The spread in the currency of the price, when the symbol's name says which that is.
        let spread = format!("{:.*} {}", usize::from(digits.min(if digits == 3 || digits == 5 { digits - 1 } else { digits })), ask - bid, sides::quoted_in(symbol).unwrap_or(""));
        let price = openview::core::parse_price(&form.price).filter(|v| *v > 0.0);
        let mut pressed = None;
        if kind != Kind::OneClick {
            let sides = [false, true].map(|buy| Side {
                name: if buy { "Buy" } else { "Sell" },
                price: sides::pipette(if buy { ask } else { bid }, digits),
                below: "",
                color: theme::side(buy),
                full: form.side == Some(buy),
                enabled: true,
                tip: if buy { "New Buy order" } else { "New Sell order" },
            });
            pressed = form::pair(ui, pal, id.with("pair"), sides, spread.trim_end());
        }
        if let Some(k) = form::halves(ui, pal, id.with("when"), usize::from(form.pending), ["Market", if kind == Kind::OneClick { "Limit" } else { "Pending" }]) {
            form.pending = k == 1;
            form.placed = false;
            form.price.clear();
        }
        if let Some(k) = pressed {
            let buy = k == 1;
            if form.side != Some(buy) {
                form.side = Some(buy);
                if !form.placed {
                    form.price.clear();
                }
            }
        }
        if form.pending && form.price.is_empty() && !form.placed {
            form.price = format!("{:.*}", usize::from(digits), offered(form.side.unwrap_or(true), bid, ask, digits));
        }
        let units = [Unit::Price.name("")];
        motion::reveal(ui, "order-price", form.pending, |ui| {
            let toward = form.side.unwrap_or(true);
            let now = if toward { ask } else { bid };
            let chip = match (kind, form.side, price) {
                (Kind::OneClick, ..) => "",
                (_, Some(buy), Some(at)) => waits(buy, at, now),
                _ => "",
            };
            let wrong = form.placed && price.is_none();
            let hit = form::field(ui, pal, id.with("price"), Field { name: "Open price", help: "The order waits until the market reaches this price. Better than the price now it is a limit order, worse than it a stop order.", units: &units, chip, clears: false, wrong, ..Field::default() }, &mut form.price);
            if hit.step != 0.0 {
                form.price = format!("{:.*}", usize::from(digits), (price.unwrap_or(now) + hit.step * sides::pip(digits)).max(0.0));
            }
            form.placed |= hit.changed || hit.step != 0.0;
            if let Some(at) = price {
                form::under(ui, &format!("{:+.1} pips", (at - now) / sides::pip(digits)), pal.mute);
            }
        });
        let price = openview::core::parse_price(&form.price).filter(|v| *v > 0.0);

        let deviation = deviation_of(&choices.deviation, digits);
        let mut volume = volume_of(&form.volume, &spec);
        if kind != Kind::Risk {
            let units = ["Lots".to_string()];
            let mut hit = form::field(ui, pal, id.with("volume"), Field { name: "Volume", units: &units, clears: false, wrong: volume.is_err(), ..Field::default() }, &mut form.volume);
            // Usual volumes, one press away.
            ui.horizontal(|ui| {
                for quick in [0.1, 0.5, 1.0] {
                    let now = volume.as_ref().is_ok_and(|v| (v - quick).abs() < 1e-9);
                    let wide = (ui.available_width() / if quick < 0.5 { 3.0 } else if quick < 1.0 { 2.0 } else { 1.0 } - 6.0).max(0.0);
                    if ui.add_sized([wide, 26.0], egui::Button::new(lots(quick)).selected(now).frame_when_inactive(true).stroke(Stroke::new(1.0, pal.line))).clicked() {
                        form.volume = lots(spec.clamp(quick));
                        hit.changed = true;
                    }
                }
            });
            if hit.step != 0.0 {
                let step = if spec.step > 0.0 { spec.step } else { 0.01 };
                let v = volume.as_ref().copied().unwrap_or(spec.min);
                form.volume = lots(spec.clamp(((v / step).round() + hit.step).max(1.0) * step));
            }
            if hit.changed || hit.step != 0.0 {
                volume = volume_of(&form.volume, &spec);
                if let Ok(v) = volume {
                    self.trade.prefs.lots = v;
                    form.lots = self.trade.volume_for(symbol);
                }
            }
        }

        // What the stops are measured from.
        let entry = |buy: bool| if form.pending { price.unwrap_or(0.0) } else if buy { ask } else { bid };
        let mut basis = form.side.map(|buy| Basis { entry: entry(buy), buy, lots: *volume.as_ref().unwrap_or(&0.0), per_unit, digits, balance: account.balance });
        let mut why: Option<String> = None;
        let mut risked = None;
        if kind == Kind::Risk {
            let units = [Unit::Money.name(&account.currency), Unit::Percent.name("")];
            let amount = openview::core::parse_money(&form.risk).filter(|v| *v > 0.0);
            let hit = form::field(ui, pal, id.with("risk"), Field { name: "Risk", help: "The most this trade may lose if the stop loss is hit. With the stop loss it gives the lots, rounded down. Slippage and commission can add to the loss.", units: &units, unit: usize::from(choices.risk_percent), wrong: !form.risk.is_empty() && amount.is_none(), ..Field::default() }, &mut form.risk);
            if hit.step != 0.0 {
                let v = (amount.unwrap_or(0.0) + hit.step * if choices.risk_percent { 0.1 } else { 1.0 }).max(0.0);
                let text = openview::core::money(v);
                form.risk = text.strip_suffix(".00").unwrap_or(&text).to_string();
            }
            if let Some(k) = hit.unit.filter(|k| *k != usize::from(choices.risk_percent)) {
                choices.risk_percent = k == 1;
                // The same amount, said the other way.
                let other = amount.and_then(|v| if k == 1 { sides::percent(v, account.balance) } else { Some(v * account.balance / 100.0) });
                form.risk = other.map_or_else(String::new, openview::core::money);
            }
            let amount = openview::core::parse_money(&form.risk).filter(|v| *v > 0.0);
            risked = amount.map(|v| if choices.risk_percent { v * account.balance / 100.0 } else { v });
            if let Some(v) = risked {
                let other = if choices.risk_percent { openview::convert::both(format!("{} {}", openview::core::money(v), account.currency), v, &account.currency) } else { sides::percent(v, account.balance).map_or(String::new(), |p| format!("{p:.2} % of your balance")) };
                form::under(ui, &other, pal.mute);
            }
        }
        let mut stops = [0.0; 2];
        if kind != Kind::OneClick {
            // The stop loss first where the lots come from it.
            let order = if kind == Kind::Risk { [1, 0] } else { [0, 1] };
            for k in order {
                let is_stop = k == 1;
                // A stop typed as money needs the lots, which here need the stop.
                let offer: &[Unit] = if kind == Kind::Risk && is_stop { &Unit::ALL[..2] } else { &Unit::ALL };
                let names: Vec<String> = offer.iter().map(|u| u.name(&account.currency)).collect();
                let slot = &mut choices.units[k + if kind == Kind::Risk { 2 } else { 0 }];
                let unit = *slot;
                // Without a side a price still reads, and the rest waits for it.
                let read = |text: &str, unit: Unit, b: &Option<Basis>| match b {
                    Some(b) => b.price(text, unit, is_stop),
                    None => openview::core::parse_price(text.trim().trim_start_matches(['+', '-'])).or(text.trim().is_empty().then_some(0.0)).map(|_| 0.0),
                };
                let text = &mut form.stops[k];
                let wrong = read(text, unit, &basis).is_none();
                let help = if is_stop { "The trade closes at this price to stop the loss." } else { "The trade closes at this price to take the profit." };
                let hit = form::field(ui, pal, id.with(("stop", k)), Field { name: if is_stop { "Stop Loss" } else { "Take Profit" }, help, units: &names, unit: offer.iter().position(|u| *u == unit).unwrap_or(0), wrong, ..Field::default() }, text);
                if hit.step != 0.0 {
                    let b = basis.unwrap_or(Basis { entry: entry(true), buy: true, lots: 0.0, per_unit, digits, balance: account.balance });
                    *text = stepped(&b, text, unit, is_stop, b.entry, hit.step);
                }
                if let Some(new) = hit.unit.map(|n| offer[n]) {
                    let at = read(text, unit, &basis).unwrap_or(0.0);
                    *text = basis.map_or_else(String::new, |b| b.text(at, new, is_stop));
                    *slot = new;
                }
                let unit = *slot;
                let at = read(&form.stops[k], unit, &basis);
                stops[k] = at.unwrap_or(0.0);
                if at.is_none() {
                    let blind = matches!(unit, Unit::Money | Unit::Percent) && per_unit <= 0.0;
                    form::under(ui, if blind { "Waiting for MetaTrader to value this symbol." } else { "Not a usable figure." }, pal.down);
                    why = why.or(Some(String::new()));
                }
                if kind == Kind::Risk && is_stop {
                    if let (Some(b), Some(money)) = (&mut basis, risked) {
                        let far = b.entry - stops[1];
                        let losing = stops[1] > 0.0 && (far > 0.0) == b.buy;
                        volume = match sides::risk_lots(money, far, per_unit, &spec) {
                            _ if !losing => Err(String::new()),
                            Some(v) => Ok(v),
                            None if per_unit <= 0.0 => Err("Waiting for MetaTrader to value this symbol.".into()),
                            None => Err(format!("Too little: the smallest volume, {} lots, would lose {}.", lots(spec.min), cash(spec.min * far.abs() * per_unit, &account.currency).trim_start_matches(['+', '-']))),
                        };
                        b.lots = *volume.as_ref().unwrap_or(&0.0);
                    } else {
                        volume = Err(String::new());
                    }
                }
                // What it would bring; money goes without saying where it was typed.
                if let Some(b) = basis.filter(|b| stops[k] > 0.0 && b.lots > 0.0 && per_unit > 0.0 && b.entry > 0.0) {
                    worth_line(ui, pal, b.gain(stops[k]), account);
                }
            }
        }
        motion::reveal(ui, "order-deviation", !form.pending, |ui| {
            let units = [Unit::Pips.name("")];
            let hit = form::field(ui, pal, id.with("deviation"), Field { name: "Deviation", help: "The most the price may move against you between the press and the broker's fill; past it the order is refused. Not set is 20 points, the usual. Brokers with market execution fill at any price and ignore it.", units: &units, wrong: deviation.is_err(), ..Field::default() }, &mut choices.deviation);
            if hit.step != 0.0 {
                choices.deviation = lots((openview::core::parse_price(&choices.deviation).unwrap_or(0.0) + hit.step).max(0.0));
            }
        });
        let deviation = deviation_of(&choices.deviation, digits);

        let mut ask_for: Option<(bool, bool)> = None;
        if kind == Kind::OneClick {
            let ready = blocked.is_none() && volume.is_ok() && (form.pending || deviation.is_ok());
            let below = price.filter(|_| form.pending).map_or(String::new(), |at| format!("{at:.*}", usize::from(digits)));
            let sides = [false, true].map(|buy| {
                // Only the side that waits for a better price is a limit order.
                let fits = !form.pending || price.is_some_and(|at| waits(buy, at, if buy { ask } else { bid }) == "Limit");
                Side {
                    name: match (buy, form.pending) {
                        (false, false) => "Sell",
                        (true, false) => "Buy",
                        (false, true) => "Sell Limit",
                        (true, true) => "Buy Limit",
                    },
                    price: sides::pipette(if buy { ask } else { bid }, digits),
                    below: &below,
                    color: theme::side(buy),
                    full: true,
                    enabled: ready && fits && one_click_on,
                    tip: match (fits, buy) {
                        (true, _) => "Sent at once",
                        (false, true) => "A buy limit waits below the price. For a stop order use Pending in the regular form",
                        (false, false) => "A sell limit waits above the price. For a stop order use Pending in the regular form",
                    },
                }
            });
            ask_for = form::pair(ui, pal, id.with("send"), sides, spread.trim_end()).map(|k| (k == 1, false));
            if let Err(text) = &volume {
                form::under(ui, text, pal.down);
            }
        }
        let send = form.side.filter(|_| kind != Kind::OneClick);
        let mut clear = false;
        motion::reveal(ui, "order-send", send.is_some(), |ui| {
            let Some(buy) = send else { return };
            let side = if buy { "Buy" } else { "Sell" };
            let now = entry(buy);
            let ready = kind != Kind::Risk || (risked.is_some() && stops[1] > 0.0);
            if form.pending && price.is_none() {
                why = Some(openview::core::PRICE_HELP.into());
            }
            if why.is_none() {
                why = check_stops(buy, now, stops[1], stops[0]).err().map(|e| format!("{}{}.", e[..1].to_uppercase(), &e[1..]));
            }
            why = why.or(volume.as_ref().err().filter(|_| ready).cloned()).or(deviation.err().filter(|_| !form.pending).map(String::from));
            if let Some(text) = why.as_ref().or(blocked.as_ref()).filter(|t| !t.is_empty()) {
                form::under(ui, text, pal.down);
            }
            let ok = ready && why.is_none() && blocked.is_none() && volume.is_ok();
            let word = if form.pending { format!(" {}", waits(buy, now, if buy { ask } else { bid })) } else { String::new() };
            let label = if ready { format!("Confirm {side}{word} {} lots", volume.as_ref().map_or_else(|_| "—".into(), |v| lots(*v))) } else { "Set SL and Risk".into() };
            let fill = theme::side(buy);
            let (fill, ink) = if ready { (fill, crate::canvas::ink_on(fill)) } else { (Color32::TRANSPARENT, pal.mute) };
            ui.add_space(4.0);
            let at = ui.cursor().min;
            if wide_button(ui, ok, &label, fill, ink) {
                ask_for = Some((buy, true));
            }
            if !ready {
                let r = Rect::from_min_size(at, vec2(ui.available_width(), if kit::finger() { 46.0 } else { 36.0 }));
                ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
            }
            if wide_button(ui, true, "Cancel", pal.line, pal.ink) {
                clear = true;
            }
        });
        if clear {
            form = Form { symbol: symbol.into(), lots: form.lots, volume: std::mem::take(&mut form.volume), pending: form.pending, asked: form.asked.take(), ..Form::default() };
        }

        // What it costs, once there is an order to speak of.
        if kind == Kind::OneClick || form.side.is_some() {
            let buy = form.side.filter(|_| kind != Kind::OneClick).unwrap_or(true);
            let known = volume.as_ref().ok().copied();
            let at = if form.pending { price.unwrap_or(0.0) } else { 0.0 };
            let mut margin = None;
            if let Some(v) = known {
                margin = self.trade.cost.as_ref().filter(|c| c.symbol == symbol && c.buy == buy && c.volume == v).and_then(|c| c.margin);
                let same = form.asked.as_ref().is_some_and(|a| a.0 == symbol && (a.1, a.2, a.3) == (buy, v, at));
                let age = form.asked.as_ref().map_or(99.0, |a| a.4.elapsed().as_secs_f32());
                if age > if same { 3.0 } else { 0.15 } {
                    self.feeds.cost(symbol, buy, v, at);
                    form.asked = Some((symbol.into(), buy, v, at, Instant::now()));
                }
                ui.ctx().request_repaint_after(Duration::from_millis(if same { 3000 } else { 160 }));
            }
            let cur = &account.currency;
            let said = |v: Option<f64>, near: &str| v.map_or("—".to_string(), |v| format!("{near}{} {cur}", openview::core::money(v)));
            let valued = known.filter(|_| per_unit > 0.0);
            ui.add_space(4.0);
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.spacing_mut().interact_size.y = 17.0;
                fact(ui, pal, "Fees:", &said(valued.map(|v| (ask - bid) * per_unit * v), "≈ "), "The spread at this volume, from the prices now. MetaTrader does not tell a broker's commission before the trade.");
                fact(ui, pal, "Leverage:", &if account.leverage > 0 { format!("1:{}", account.leverage) } else { "—".into() }, "Your account's. Some symbols have their own; the margin below counts it in.");
                fact(ui, pal, "Margin:", &said(margin, ""), "Worked out by MetaTrader for this order");
                let more = egui::Button::new(RichText::new(format!("More {}", if choices.more { icon::CARET_UP } else { icon::CARET_DOWN })).size(12.0).color(pal.mute).underline()).frame(false);
                if ui.add(more).clicked() {
                    choices.more = !choices.more;
                }
                motion::reveal(ui, "order-more", choices.more, |ui| {
                    fact(ui, pal, "Pip value:", &said(valued.map(|v| sides::pip(digits) * per_unit * v), ""), "What one pip is worth at this volume");
                    fact(ui, pal, "Spread:", &format!("{} pips", format!("{:.1}", (ask - bid) / sides::pip(digits)).trim_end_matches(".0")), "");
                    fact(ui, pal, "Free margin:", &said(Some(account.free), ""), "");
                    let range = if spec.name.is_empty() { "—".into() } else { format!("{} to {} lots", lots(spec.min), lots(spec.max)) };
                    fact(ui, pal, "Volume:", &range, "What the broker takes in one order");
                });
            });
        }
        if let (Some(why), None) = (&blocked, form.side.filter(|_| kind != Kind::OneClick)) {
            form::under(ui, why, AMBER);
        }

        turn.end(ui);
        // Its lines on the chart, while it is being filled in.
        if let Some(buy) = form.side.filter(|_| kind != Kind::OneClick) {
            let mut draft = Vec::new();
            if let Some(at) = price.filter(|_| form.pending) {
                let stop = waits(buy, at, if buy { ask } else { bid }) == "Stop";
                draft.push(Draft { at, name: match (buy, stop) { (true, true) => "Buy Stop", (true, false) => "Buy Limit", (false, true) => "Sell Stop", (false, false) => "Sell Limit" }, color: theme::side(buy) });
            }
            for (at, name, color) in [(stops[0], "TP", pal.up), (stops[1], "SL", Color32::from_rgb(0xE6, 0x7E, 0x00))] {
                if at > 0.0 {
                    draft.push(Draft { at, name, color });
                }
            }
            self.trade.draft = (symbol.into(), draft);
        }

        if let (Some((buy, confirmed)), Ok(volume)) = (ask_for, volume) {
            let deviation = deviation.unwrap_or(None);
            let [tp, sl] = stops;
            let at = price.unwrap_or(0.0);
            let stop = waits(buy, at, if buy { ask } else { bid }) == "Stop";
            if confirmed {
                // The filled-in form and this press are the question and its answer.
                let order = if form.pending { Order::Pending { symbol: symbol.into(), buy, stop, volume, price: at, sl, tp } } else { Order::Market { symbol: symbol.into(), buy, volume, sl, tp, deviation } };
                self.send_order(order);
                form = Form { symbol: symbol.into(), risk: std::mem::take(&mut form.risk), pending: form.pending, ..Form::default() };
            } else {
                // Sent at once with one-click on; else it asks first.
                let ask = if form.pending { Ask::Pending { symbol: symbol.into(), buy, stop, volume, price: at, sl: 0.0, tp: 0.0 } } else { Ask::Open { symbol: symbol.into(), buy, volume: Some(volume), sl: 0.0, tp: 0.0, deviation } };
                let _ = self.request(ask);
            }
        }
        self.trade.form = form;
        self.trade.prefs.ticket = choices;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_orders_are_limits_on_the_better_side() {
        assert_eq!((waits(true, 99.0, 100.0), waits(true, 101.0, 100.0)), ("Limit", "Stop"));
        assert_eq!((waits(false, 99.0, 100.0), waits(false, 101.0, 100.0)), ("Stop", "Limit"));
        // What is offered at first is a limit order either way, clear of the spread.
        for (bid, ask, digits) in [(3532.2, 3532.34, 3), (1.10345, 1.10352, 5), (39510.0, 39512.0, 0)] {
            assert_eq!(waits(true, offered(true, bid, ask, digits), ask), "Limit");
            assert_eq!(waits(false, offered(false, bid, ask, digits), bid), "Limit");
        }
    }

    #[test]
    fn volumes_the_broker_refuses_are_named() {
        let spec = Spec { name: "XAUUSD".into(), min: 0.01, max: 50.0, step: 0.01, ..Spec::default() };
        assert_eq!(volume_of("0.123", &spec), Ok(0.12));
        assert_eq!(volume_of("0.001", &spec).unwrap_err(), "The smallest volume is 0.01 lots.");
        assert_eq!(volume_of("51", &spec).unwrap_err(), "The largest volume is 50 lots.");
        assert!(volume_of("", &spec).is_err() && volume_of("abc", &spec).is_err() && volume_of("0", &spec).is_err());
    }

    #[test]
    fn the_deviation_goes_out_in_points() {
        assert_eq!(deviation_of("10", 3), Ok(Some(100)));
        assert_eq!(deviation_of("2.5", 5), Ok(Some(25)));
        assert_eq!(deviation_of("0", 2), Ok(Some(0)));
        assert_eq!(deviation_of("  ", 2), Ok(None));
        assert!(deviation_of("x", 2).is_err());
    }
}
