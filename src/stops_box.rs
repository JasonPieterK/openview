//! The box that sets take profit and stop loss for one position, or for every position of a
//! symbol and side at once, with what each is worth in money and as a share of the balance.

use super::*;
use crate::form::{self, Field};
use openview::sides::{self, Basis, Level, Unit};

/// One of the two figures.
#[derive(Clone)]
struct Stop {
    text: String,
    /// Typed or stepped here; else every position keeps its own.
    touched: bool,
}

pub(super) struct StopsBox {
    tickets: Vec<u64>,
    /// Take profit, stop loss.
    stops: [Stop; 2],
}

/// The new stop and target of each position, those that would not change left out.
fn changes(all: &[&Position], tp: Option<f64>, sl: Option<f64>) -> Vec<(u64, f64, f64)> {
    all.iter().map(|p| (p, sl.unwrap_or(p.sl), tp.unwrap_or(p.tp))).filter(|(p, sl, tp)| (*sl, *tp) != (p.sl, p.tp)).map(|(p, sl, tp)| (p.ticket, sl, tp)).collect()
}

impl App {
    /// What a position's stops are measured from, and in what.
    fn basis(&self, g: &sides::Group) -> Basis {
        Basis {
            entry: g.open,
            buy: g.buy,
            lots: g.lots,
            per_unit: self.trade.values.get(&g.symbol).copied().unwrap_or(0.0),
            digits: self.digits(&g.symbol, g.now),
            balance: self.trade.account.as_ref().map_or(0.0, |a| a.balance),
        }
    }

    /// The broker's decimals for a symbol, or those of its price while it has not said.
    pub(super) fn digits(&self, symbol: &str, like: f64) -> u8 {
        self.trade.specs.get(symbol).map_or_else(|| crate::chart::decimals(like).min(8) as u8, |s| s.digits)
    }

    /// Open the box. `sl` and `tp` are prices asked for already, 0 for none.
    pub(super) fn edit_stops(&mut self, tickets: Vec<u64>, sl: Option<f64>, tp: Option<f64>) {
        let all: Vec<&Position> = self.trade.positions.iter().filter(|p| tickets.contains(&p.ticket)).collect();
        if all.is_empty() {
            return;
        }
        let g = sides::joined(&all);
        let (b, unit) = (self.basis(&g), self.trade.prefs.stop_unit);
        let one = |asked: Option<f64>, now: Level, stop: bool| {
            let at = asked.or(if let Level::One(v) = now { Some(v) } else { None }).unwrap_or(0.0);
            Stop { text: b.text(at, unit, stop), touched: asked.is_some() }
        };
        let mut stops = [one(tp, g.tp, false), one(sl, g.sl, true)];
        // An amount cannot always be written; the price can.
        if stops.iter().zip([tp, sl]).any(|(s, asked)| s.text.is_empty() && asked.is_some_and(|v| v > 0.0)) {
            self.trade.prefs.stop_unit = Unit::Price;
            for (k, (s, asked)) in stops.iter_mut().zip([tp, sl]).enumerate() {
                let now = if k == 0 { g.tp } else { g.sl };
                let at = asked.or(if let Level::One(v) = now { Some(v) } else { None }).unwrap_or(0.0);
                s.text = b.text(at, Unit::Price, k == 1);
            }
        }
        self.trade.edit = Some(StopsBox { tickets, stops });
    }

    /// Close the box without sending. What was dragged or typed is not at the broker, and
    /// the person is told, or the line going back looks like a fault.
    pub(in crate::app) fn drop_edit(&mut self) {
        let Some(b) = self.trade.edit.take() else { return };
        if b.stops.iter().any(|s| s.touched) {
            let at = std::time::Instant::now();
            self.toast = Some(("Stop loss / take profit not changed: the box was closed before Modify. With One-click on, a dragged line is sent at once.".into(), at));
            self.sticky = Some(at);
        }
    }

    pub(in crate::app) fn stops_window(&mut self, ctx: &egui::Context, pal: Palette) {
        // Its positions closed meanwhile: there is nothing left to change.
        let held = |b: &StopsBox| self.trade.positions.iter().any(|p| b.tickets.contains(&p.ticket));
        if self.trade.edit.as_ref().is_some_and(|b| !held(b)) {
            self.trade.edit = None;
        }
        let Some(t) = dialog_open(ctx, "stops", self.trade.edit.is_some()) else { return };
        let Some(mut b) = self.trade.edit.take() else { return };
        let positions = self.trade.positions.clone();
        let all: Vec<&Position> = positions.iter().filter(|p| b.tickets.contains(&p.ticket)).collect();
        let g = sides::joined(&all);
        let basis = self.basis(&g);
        let account = self.trade.account.clone().unwrap_or_default();
        let mut unit = self.trade.prefs.stop_unit;
        let path = self.trade.specs.get(&g.symbol).map_or(String::new(), |s| s.path.clone());
        let units: Vec<String> = Unit::ALL.iter().map(|u| u.name(&account.currency)).collect();
        let (mut open, mut send) = (true, false);
        let mut to = [None, None];
        let marks = &mut self.marks;
        let mut shut = false;
        dialog(ctx, "", "stops", t, &mut open, |ui| {
            kit::width(ui, 330.0);
            let ink = theme::side_text(g.buy, ui.visuals().dark_mode);
            ui.horizontal(|ui| {
                marks.inline(ui, &Symbol::new(Source::Mt5, &g.symbol), &path);
                ui.label(RichText::new(&g.symbol).font(bold(15.0)));
                if g.tickets.len() > 1 {
                    positions::chip(ui, pal, &sides::badge(g.tickets.len()));
                }
                ui.label(RichText::new(format!("{} lots", lots(g.lots))).color(pal.mute));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    shut = named(ui.add(egui::Button::new(RichText::new(icon::X).size(15.0)).frame_when_inactive(false)), "Close").clicked();
                });
            });
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                ui.label(RichText::new(if g.buy { "Buy" } else { "Sell" }).color(ink));
                let near = if g.tickets.len() > 1 { "≈ " } else { "" };
                ui.label(RichText::new(format!("at {near}{:.*}", usize::from(basis.digits), g.open)).color(pal.mute));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(30.0);
                    ui.label(RichText::new(format!("{:.*}", usize::from(basis.digits), g.now)).color(pal.mute));
                });
            });
            // A line of its own: in two currencies it is too long to share one.
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                ui.label(RichText::new(openview::convert::both(format!("{} {}", money(g.profit), account.currency), g.profit, &account.currency)).color(if g.profit < 0.0 { pal.down } else { pal.up }));
            });
            ui.add_space(10.0);
            let mut usable = true;
            for (k, (stop, name)) in b.stops.iter_mut().zip(["Take Profit", "Stop Loss"]).enumerate() {
                let is_stop = k == 1;
                let now = if is_stop { g.sl } else { g.tp };
                let id = egui::Id::unique(("stops", k));
                let price = basis.price(&stop.text, unit, is_stop);
                let fits = price.is_some_and(|at| sides::beyond(g.buy, is_stop, g.now, at));
                let wrong = stop.touched && !fits;
                let help = if is_stop { "Closes at this price to stop the loss. Without a sign an amount is a loss; with + it locks in a profit." } else { "Closes at this price to take the profit." };
                let hint = if now == Level::Mixed && !stop.touched { "Different" } else { "Not set" };
                let hit = form::field(ui, pal, id, Field { name, help, hint, units: &units, unit: Unit::ALL.iter().position(|u| *u == unit).unwrap_or(0), wrong, ..Field::default() }, &mut stop.text);
                stop.touched |= hit.changed;
                if hit.step != 0.0 {
                    stop.touched = true;
                    stop.text = stepped(&basis, &stop.text, unit, is_stop, g.now, hit.step);
                }
                if let Some(new) = hit.unit {
                    to[k] = Some(Unit::ALL[new]);
                }
                let at = basis.price(&stop.text, unit, is_stop);
                // What it brings: typed here, or as each position has it now.
                let gain = match (stop.touched, at) {
                    (true, Some(at)) if at > 0.0 => Some(basis.gain(at)),
                    (true, _) => None,
                    (false, _) => {
                        let own = |p: &&&Position| if is_stop { p.sl } else { p.tp } > 0.0;
                        let sum = all.iter().filter(own).map(|p| gain_at(p.open, p.buy, p.volume, basis.per_unit, if is_stop { p.sl } else { p.tp })).sum();
                        all.iter().any(|p| own(&p)).then_some(sum)
                    }
                };
                match gain.filter(|_| basis.per_unit > 0.0 && !wrong) {
                    Some(v) => worth_line(ui, pal, v, &account),
                    None if wrong => {
                        let why = match at {
                            Some(_) => format!("Must be {} the price now, {:.*}.", if g.buy == is_stop { "below" } else { "above" }, usize::from(basis.digits), g.now),
                            None if unit != Unit::Price && basis.per_unit <= 0.0 => "Waiting for MetaTrader to value this symbol.".to_string(),
                            None => openview::core::PRICE_HELP.to_string(),
                        };
                        form::under(ui, &why, pal.down);
                    }
                    None => form::under(ui, " ", pal.mute),
                }
                usable &= !wrong;
                ui.add_space(4.0);
            }
            ui.add_space(4.0);
            let ok = usable && b.stops.iter().any(|s| s.touched);
            let label = if g.tickets.len() > 1 { format!("Modify all {} positions", g.symbol) } else { format!("Modify {} position", g.symbol) };
            send = kit::primary(ui, ok, &label);
        });
        if let Some(new) = to.into_iter().flatten().next() {
            // Both boxes carry over to the new way of saying it; one that cannot stays as it is.
            let at: Vec<Option<f64>> = b.stops.iter().enumerate().map(|(k, s)| basis.price(&s.text, unit, k == 1)).collect();
            let text: Vec<String> = at.iter().enumerate().map(|(k, at)| basis.text(at.unwrap_or(0.0), new, k == 1)).collect();
            if at.iter().zip(&text).all(|(at, text)| at.is_some_and(|at| at <= 0.0 || !text.is_empty())) {
                b.stops.iter_mut().zip(text).for_each(|(s, text)| s.text = text);
                unit = new;
            }
        }
        self.trade.prefs.stop_unit = unit;
        if send {
            let new = |k: usize| b.stops[k].touched.then(|| basis.price(&b.stops[k].text, unit, k == 1)).flatten();
            let stops = changes(&all, new(0), new(1));
            if !stops.is_empty() {
                self.send_stops(&stops);
            }
        } else {
            self.trade.edit = Some(b);
            if !open || shut {
                self.drop_edit();
            }
        }
    }
}

/// "+17,487.76 USD | +10.55 %"
pub(super) fn worth_line(ui: &mut egui::Ui, pal: Palette, gain: f64, account: &Account) {
    let color = if gain < 0.0 { pal.down } else { pal.up };
    ui.horizontal(|ui| {
        ui.label(RichText::new(openview::convert::both(format!("{} {}", money(gain), account.currency), gain, &account.currency)).size(12.0).color(color)).on_hover_text("An estimate. Spread, commission and slippage can change it.");
        if let Some(p) = sides::percent(gain, account.balance) {
            let (r, _) = ui.allocate_exact_size(vec2(5.0, 14.0), Sense::hover());
            ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, pal.line));
            ui.label(RichText::new(format!("{p:+.2} %")).size(12.0).color(color)).on_hover_text("Of your balance");
        }
    });
}

/// The text of a box after `by` presses of + (or, below 0, −). An empty one starts at the price now.
pub(super) fn stepped(b: &Basis, text: &str, unit: Unit, stop: bool, now: f64, by: f64) -> String {
    if unit == Unit::Price {
        let from = match b.price(text, unit, stop) {
            Some(v) if v > 0.0 => v,
            _ => now,
        };
        return format!("{:.*}", usize::from(b.digits), (from + by * sides::pip(b.digits)).max(0.0));
    }
    let bare = text.trim();
    let minus = bare.starts_with('-');
    let plus = bare.starts_with('+');
    let was = openview::core::parse_price(bare.trim_start_matches(['+', '-'])).unwrap_or(0.0) * if minus { -1.0 } else { 1.0 };
    let size = if unit == Unit::Percent { 0.1 } else { 1.0 };
    let v = ((was + by * size) * 100.0).round() / 100.0;
    // A stop without its + is a loss, which only grows or shrinks to nothing.
    let v = if stop { v.max(0.0) } else { v };
    let body = openview::core::money(v.abs());
    let body = body.strip_suffix(".00").unwrap_or(&body);
    format!("{}{body}", if v < 0.0 { "-" } else if plus { "+" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modify_all_touches_only_what_changes() {
        let p = |ticket, sl, tp| Position { ticket, sl, tp, ..Position::default() };
        let (a, b, c) = (p(1, 10.0, 20.0), p(2, 0.0, 30.0), p(3, 11.0, 30.0));
        let all = [&a, &b, &c];
        // Only the target is set: each keeps its own stop.
        assert_eq!(changes(&all, Some(30.0), None), [(1, 10.0, 30.0)]);
        assert_eq!(changes(&all, None, Some(0.0)), [(1, 0.0, 20.0), (3, 0.0, 30.0)]);
        assert!(changes(&all, None, None).is_empty());
    }

    #[test]
    fn plus_and_minus_step_each_unit() {
        let b = Basis { entry: 2000.0, buy: true, lots: 0.1, per_unit: 100.0, digits: 3, balance: 1000.0 };
        let step = |text, unit, by| stepped(&b, text, unit, true, 1999.0, by);
        assert_eq!(step("", Unit::Price, 1.0), "1999.010");
        assert_eq!(step("1998.500", Unit::Price, -3.0), "1998.470");
        assert_eq!(step("", Unit::Pips, 1.0), "1");
        assert_eq!(step("1,000", Unit::Money, 1.0), "1,001");
        assert_eq!(step("0.5", Unit::Percent, -1.0), "0.40");
        assert_eq!(step("0", Unit::Money, -1.0), "0");
        assert_eq!(stepped(&b, "0", Unit::Money, false, 1999.0, -2.0), "-2");
    }
}
