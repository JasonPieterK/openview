//! The dashboard: your accounts, what is at stake now, and what is about to happen.

use super::*;
use openview::mt5::{Deal, Position};

const AMBER: Color32 = Color32::from_rgb(245, 158, 11);
const DAY: i64 = 86_400;

/// A real badge: a filled or tinted capsule with an icon.
pub(super) fn pill(ui: &mut egui::Ui, glyph: &str, text: &str, color: Color32, solid: bool) -> egui::Response {
    let (fill, ink) = if solid { (color, if color.intensity() > 0.5 { Color32::BLACK } else { Color32::WHITE }) } else { (color.gamma_multiply(0.16), color) };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(99)
        .inner_margin(egui::Margin::symmetric(9, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.add(egui::Label::new(RichText::new(glyph).size(13.0).color(ink)).selectable(false));
                ui.add(egui::Label::new(RichText::new(text).font(bold(12.0)).color(ink)).selectable(false));
            });
        })
        .response
}

/// `size`, made smaller when the text would be wider than `room`: an amount is never cut.
pub(super) fn fit(p: &egui::Painter, text: &str, font: egui::FontId, room: f32) -> egui::FontId {
    let wide = p.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x;
    egui::FontId::new(font.size * (room / wide.max(1.0)).min(1.0), font.family)
}

fn signed(v: f64) -> String {
    let text = openview::core::money(v);
    if v >= 0.005 { format!("+{text}") } else { text }
}

/// The open trades of one symbol and side, taken together.
#[derive(Debug, PartialEq)]
struct Held {
    symbol: String,
    buy: bool,
    count: usize,
    lots: f64,
    average: f64,
    now: f64,
    /// The closest stop loss, as a distance in price.
    to_stop: Option<f64>,
    /// Some of these trades have no stop loss.
    open_ended: bool,
    profit: f64,
}

fn held(all: &[Position]) -> Vec<Held> {
    let mut out: Vec<Held> = Vec::new();
    for p in all {
        let k = out.iter().position(|h| h.symbol == p.symbol && h.buy == p.buy).unwrap_or_else(|| {
            out.push(Held { symbol: p.symbol.clone(), buy: p.buy, count: 0, lots: 0.0, average: 0.0, now: p.now, to_stop: None, open_ended: false, profit: 0.0 });
            out.len() - 1
        });
        let h = &mut out[k];
        h.average = (h.average * h.lots + p.open * p.volume) / (h.lots + p.volume).max(1e-9);
        h.lots += p.volume;
        h.count += 1;
        h.profit += p.profit + p.swap;
        if p.sl > 0.0 {
            let away = (p.now - p.sl).abs();
            h.to_stop = Some(h.to_stop.map_or(away, |a| a.min(away)));
        } else {
            h.open_ended = true;
        }
    }
    out
}

/// What the stop losses would leave as a result, counted from the entry prices, and how many
/// trades it leaves out: those with no stop or no known value of a price step.
fn at_stops(all: &[Position], per_unit: impl Fn(&str) -> Option<f64>) -> (f64, usize) {
    let (mut sum, mut left_out) = (0.0, 0);
    for p in all {
        match per_unit(&p.symbol).filter(|_| p.sl > 0.0) {
            Some(u) => sum += (p.sl - p.open) * if p.buy { 1.0 } else { -1.0 } * p.volume * u,
            None => left_out += 1,
        }
    }
    (sum, left_out)
}

/// The balance after each deal since `from`, ending at `balance`, and what they made.
fn run_up(deals: &[Deal], from: i64, balance: f64) -> (Vec<f64>, f64) {
    let results: Vec<f64> = deals.iter().filter(|d| d.time >= from).map(|d| d.profit + d.commission + d.swap).collect();
    let made: f64 = results.iter().sum();
    let mut at = balance - made;
    let mut line = vec![at];
    for r in results {
        at += r;
        line.push(at);
    }
    (line, made)
}

fn caption(ui: &mut egui::Ui, pal: Palette, glyph: &str, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        ui.label(RichText::new(glyph).size(15.0).color(pal.mute));
        ui.label(RichText::new(text).size(13.0).color(pal.mute));
    });
}

fn quiet(ui: &mut egui::Ui, pal: Palette, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(pal.mute));
}

fn hairline(ui: &mut egui::Ui, pal: Palette) {
    ui.add_space(14.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, pal.mute.gamma_multiply(0.22));
    ui.add_space(14.0);
}

/// A row of the open trades table: name on the left, then cells set right at shares of the width.
fn table_row(ui: &mut egui::Ui, height: f32, name: &str, font: egui::FontId, ink: Color32, cells: &[(f32, String, Color32)]) -> egui::Response {
    let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let p = ui.painter();
    p.text(rect.left_center(), Align2::LEFT_CENTER, name, fit(p, name, font, rect.width() * cells.first().map_or(1.0, |c| c.0) - 56.0), ink);
    for (share, text, color) in cells {
        p.text(pos2(rect.left() + rect.width() * share, rect.center().y), Align2::RIGHT_CENTER, text, mono(12.5), *color);
    }
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}, {}", cells.iter().map(|c| c.1.as_str()).collect::<Vec<_>>().join(", "))));
    res
}

impl App {
    pub(super) fn home_page(&mut self, ui: &mut egui::Ui, pal: Palette) {
        self.refresh_news(ui.ctx());
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 8)).show(ui, |ui| {
                if ui.available_width() < 760.0 {
                    self.today(ui, pal);
                    hairline(ui, pal);
                    self.account_rail(ui, pal);
                } else {
                    let tall = ui.available_height();
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(vec2(232.0, tall), Layout::top_down(Align::Min), |ui| {
                            ui.set_width(232.0);
                            self.account_rail(ui, pal);
                        });
                        ui.add_space(20.0);
                        let (line, _) = ui.allocate_exact_size(vec2(1.0, tall), Sense::hover());
                        ui.painter().rect_filled(line, 0.0, pal.mute.gamma_multiply(0.22));
                        ui.add_space(20.0);
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width().min(980.0));
                            self.today(ui, pal);
                        });
                    });
                }
            });
        });
    }

    /// Every account OpenView can switch to, with what it last showed.
    fn account_rail(&mut self, ui: &mut egui::Ui, pal: Palette) {
        caption(ui, pal, icon::USERS, "Accounts");
        ui.add_space(6.0);
        let (now, all) = self.listed_accounts();
        if all.is_empty() {
            quiet(ui, pal, "Accounts show here once MetaTrader 5 has logged in to them.");
        }
        let today = chrono::Utc::now().timestamp() / DAY;
        let waiting = self.switching.waiting || self.switching.pending.is_some();
        let mut go = None;
        for (login, server, name) in &all {
            let mine = *login == now;
            let live = self.trade.account.as_ref().filter(|a| mine && a.login == *login);
            let known = self.trade.prefs.accounts.iter().find(|k| k.login == *login && k.server == *server).filter(|k| k.seen > 0);
            let fill = if mine { pal.panel2 } else { Color32::TRANSPARENT };
            egui::Frame::new().fill(fill).corner_radius(10).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if mine { icon::USER_CIRCLE_CHECK } else { icon::USER_CIRCLE }).size(17.0).color(if mine { pal.up } else { pal.mute }));
                    ui.label(RichText::new(login.to_string()).font(bold(14.0)));
                    if !mine {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let swap = ui.add_enabled(!waiting, egui::Button::new(RichText::new(icon::ARROWS_LEFT_RIGHT).size(15.0)).frame_when_inactive(false));
                            if swap.on_hover_text(format!("Switch to {login}")).clicked() {
                                go = Some((*login, server.clone()));
                            }
                        });
                    }
                });
                let who = if name.is_empty() { server.clone() } else { format!("{name} · {server}") };
                ui.add(egui::Label::new(RichText::new(who).size(11.5).color(pal.mute)).truncate());
                let shown = live.map(|a| (a.balance, a.currency.as_str(), a.day_closed, today)).or_else(|| known.map(|k| (k.balance, k.currency.as_str(), k.today, k.seen)));
                let Some((balance, currency, made, day)) = shown else { return };
                ui.label(RichText::new(format!("{} {currency}", openview::core::money(balance))).font(mono(14.0)));
                if day == today {
                    let color = if made > 0.005 { pal.up } else if made < -0.005 { pal.down } else { pal.mute };
                    ui.label(RichText::new(format!("today {}", signed(made))).size(11.5).color(color));
                } else if let Some(date) = chrono::DateTime::from_timestamp(day * DAY, 0) {
                    quiet(ui, pal, &format!("as of {}", date.format("%-d %b")));
                }
            });
            ui.add_space(2.0);
        }
        if let Some((login, server)) = go {
            self.pick_account(login, &server);
        }
        if let Some(rate) = self.trade.account.as_ref().and_then(|a| openview::convert::also(1.0, &a.currency).map(|r| (a.currency.clone(), r))) {
            ui.add_space(10.0);
            caption(ui, pal, icon::COINS, &format!("1 {} {}", rate.0, rate.1));
        }
    }

    /// The account in use: equity, what is at stake, the open trades and the alerts.
    fn today(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let Some(a) = self.trade.account.clone() else {
            caption(ui, pal, icon::PLUGS, "No account yet");
            let why = if cfg!(target_os = "android") { "Your account shows here while OpenView runs on your PC with Send my money and trades on." } else { "Open MetaTrader 5 and log in to see your account here." };
            quiet(ui, pal, why);
            hairline(ui, pal);
            self.news_stat(ui, pal);
            hairline(ui, pal);
            self.alerts_near(ui, pal);
            return;
        };
        let wide = ui.available_width() >= 600.0;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    caption(ui, pal, icon::WALLET, "Equity");
                    let (color, glyph, kind) = if a.demo { (pal.mute, icon::GRADUATION_CAP, "DEMO") } else { (pal.down, icon::SEAL_WARNING, "REAL MONEY") };
                    pill(ui, glyph, kind, color, false);
                });
                let text = format!("{} {}", openview::core::money(a.equity), a.currency);
                let room = if wide { ui.available_width() * 0.55 } else { ui.available_width() };
                let font = fit(ui.painter(), &text, bold(42.0), room);
                ui.label(RichText::new(text).font(font));
                if let Some(more) = openview::convert::also(a.equity, &a.currency) {
                    ui.label(RichText::new(more).font(mono(14.0)).color(pal.mute));
                }
                quiet(ui, pal, &format!("Balance {}  ·  free margin {}", openview::core::money(a.balance), openview::core::money(a.free)));
            });
            if wide {
                ui.add_space(24.0);
                ui.vertical(|ui| self.week(ui, pal, a.balance));
            }
        });
        if !wide {
            ui.add_space(8.0);
            self.week(ui, pal, a.balance);
        }
        hairline(ui, pal);
        if wide {
            ui.columns(3, |c| {
                self.risk_stat(&mut c[0], pal, &a.currency);
                self.limit_stat(&mut c[1], pal, &a);
                self.news_stat(&mut c[2], pal);
            });
        } else {
            self.risk_stat(ui, pal, &a.currency);
            ui.add_space(12.0);
            self.limit_stat(ui, pal, &a);
            ui.add_space(12.0);
            self.news_stat(ui, pal);
        }
        hairline(ui, pal);
        self.held_table(ui, pal);
        hairline(ui, pal);
        self.alerts_near(ui, pal);
    }

    /// The last seven days of closed results, as a balance line.
    fn week(&mut self, ui: &mut egui::Ui, pal: Palette, balance: f64) {
        let (line, made) = run_up(&self.trade.deals, chrono::Utc::now().timestamp() - 7 * DAY, balance);
        if line.len() < 2 {
            caption(ui, pal, icon::CHART_LINE_UP, "This week");
            quiet(ui, pal, "No closed trades in the last 7 days.");
            return;
        }
        let color = if made >= 0.0 { pal.up } else { pal.down };
        ui.horizontal(|ui| {
            caption(ui, pal, icon::CHART_LINE_UP, "Closed, last 7 days");
            ui.label(RichText::new(signed(made)).font(mono(13.0)).color(color));
        });
        let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), 76.0), Sense::hover());
        let (lo, hi) = line.iter().fold((f64::MAX, f64::MIN), |a, b| (a.0.min(*b), a.1.max(*b)));
        let span = (hi - lo).max(1e-9);
        let points = line.iter().enumerate().map(|(i, v)| pos2(rect.left() + rect.width() * i as f32 / (line.len() - 1) as f32, rect.bottom() - 4.0 - (rect.height() - 8.0) * ((v - lo) / span) as f32)).collect();
        ui.painter().add(egui::Shape::line(points, Stroke::new(1.8, color)));
        res.on_hover_text(format!("Balance from {} to {}", openview::core::money(line[0]), openview::core::money(balance)));
    }

    fn risk_stat(&mut self, ui: &mut egui::Ui, pal: Palette, currency: &str) {
        caption(ui, pal, icon::SHIELD_WARNING, "At the stops");
        let open = &self.trade.positions;
        let (sum, left_out) = at_stops(open, |s| self.trade.values.get(s).copied().filter(|v| *v > 0.0));
        if open.is_empty() {
            ui.label(RichText::new("No trades").font(bold(24.0)).color(pal.mute));
            quiet(ui, pal, "Nothing is at risk.");
        } else if left_out == open.len() {
            let none = open.iter().all(|p| p.sl <= 0.0);
            ui.label(RichText::new(if none { "No stops" } else { "Unknown" }).font(bold(24.0)).color(AMBER));
            let why = if none { "No trade has a stop loss." } else if cfg!(target_os = "android") { "Worked out on your PC." } else { "Waiting for the symbol values." };
            quiet(ui, pal, why);
        } else {
            let color = if sum < -0.005 { AMBER } else { pal.up };
            ui.label(RichText::new(format!("{} {currency}", signed(sum))).font(bold(24.0)).color(color));
            if left_out == 0 {
                quiet(ui, pal, "Result if every stop is hit.");
            } else {
                ui.label(RichText::new(format!("{}  {left_out} more without a stop", icon::WARNING)).size(12.5).color(pal.down));
            }
        }
    }

    fn limit_stat(&mut self, ui: &mut egui::Ui, pal: Palette, a: &openview::mt5::Account) {
        caption(ui, pal, icon::GAUGE, "Room to loss limit");
        if cfg!(target_os = "android") {
            ui.label(RichText::new("On your PC").font(bold(24.0)).color(pal.mute));
            quiet(ui, pal, "The limit is kept and watched there.");
            return;
        }
        let loss = self.loss_limit();
        if loss <= 0.0 {
            ui.label(RichText::new("No limit").font(bold(24.0)).color(pal.mute));
            if ui.link("Set a daily limit").clicked() {
                self.edit_guards();
            }
            return;
        }
        let lost = -(a.day_closed + a.profit);
        let room = (loss - lost).max(0.0);
        ui.label(RichText::new(format!("{} {}", openview::core::money(room), a.currency)).font(bold(24.0)));
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width().min(220.0), 6.0), Sense::hover());
        ui.painter().rect_filled(bar, 3.0, pal.mute.gamma_multiply(0.22));
        let used = (lost / loss).clamp(0.0, 1.0) as f32;
        if used > 0.0 {
            ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * used, bar.height())), 3.0, pal.down);
        }
        quiet(ui, pal, &format!("Daily limit {}", openview::core::money(loss)));
    }

    fn news_stat(&mut self, ui: &mut egui::Ui, pal: Palette) {
        caption(ui, pal, icon::NEWSPAPER, "Next big release");
        let now = chrono::Utc::now().timestamp();
        let next = self.news.with(|list| list.iter().filter(|e| e.weight() == 3 && !e.all_day() && e.at() > now).min_by_key(|e| e.at()).map(|e| (e.at() - now, format!("{} {}", e.country_code, e.name))));
        match next {
            Some(Some((away, what))) => {
                let text = match away / 60 {
                    m if m < 60 => format!("in {} min", m.max(1)),
                    m if m < 48 * 60 => format!("in {} h {} min", m / 60, m % 60),
                    m => format!("in {} days", m / (24 * 60)),
                };
                ui.label(RichText::new(text).font(bold(24.0)));
                if ui.add(egui::Label::new(RichText::new(what).size(12.5).color(AMBER)).truncate().sense(Sense::click())).clicked() {
                    self.news_open = true;
                }
            }
            Some(None) => quiet(ui, pal, "No high impact release on the calendar."),
            None => quiet(ui, pal, "The news calendar has not answered yet."),
        }
    }

    fn held_table(&mut self, ui: &mut egui::Ui, pal: Palette) {
        caption(ui, pal, icon::BRIEFCASE, "Open trades");
        let rows = held(&self.trade.positions);
        if rows.is_empty() {
            quiet(ui, pal, "Nothing open.");
            return;
        }
        let narrow = ui.available_width() < 560.0;
        let shares: &[f32] = if narrow { &[0.74, 1.0] } else { &[0.38, 0.52, 0.66, 0.79, 1.0] };
        let pick = |all: [String; 5]| -> Vec<String> { if narrow { all.into_iter().skip(3).collect() } else { all.into_iter().collect() } };
        let heads = pick(["Lot", "Average", "Now", "To stop", "P/L"].map(String::from));
        let cells: Vec<(f32, String, Color32)> = shares.iter().zip(heads).map(|(s, t)| (*s, t, pal.mute)).collect();
        table_row(ui, 22.0, "", bold(12.0), pal.mute, &cells);
        let mut show = None;
        for h in rows {
            let away = |d: f64| format!("{d:.*}", crate::chart::decimals(h.now));
            let (stop, stop_ink) = match h.to_stop {
                Some(d) if !h.open_ended => (away(d), pal.ink),
                Some(d) => (format!("{} + none", away(d)), pal.down),
                None => ("no stop".to_string(), pal.down),
            };
            let profit_ink = if h.profit >= 0.0 { pal.up } else { pal.down };
            let inks = [pal.ink, pal.ink, pal.ink, stop_ink, profit_ink];
            let inks: Vec<Color32> = if narrow { inks[3..].to_vec() } else { inks.to_vec() };
            let text = pick([super::trade::lots(h.lots), price(h.average), price(h.now), stop, signed(h.profit)]);
            let cells: Vec<(f32, String, Color32)> = shares.iter().zip(text).zip(inks).map(|((s, t), c)| (*s, t, c)).collect();
            let side = if h.buy { "buy" } else { "sell" };
            let name = format!("{}  {}  {} {side}{}", if h.buy { icon::ARROW_UP } else { icon::ARROW_DOWN }, h.symbol, h.count, if h.count > 1 { "s" } else { "" });
            let res = table_row(ui, if crate::kit::finger() { 44.0 } else { 32.0 }, &name, bold(13.5), pal.ink, &cells);
            if res.on_hover_text("Open the chart").clicked() {
                show = Some(h.symbol.clone());
            }
        }
        if let Some(name) = show {
            self.set_symbol(Symbol::new(Source::Mt5, &name));
            self.home = false;
        }
    }

    /// The alerts whose price is closest to firing.
    fn alerts_near(&mut self, ui: &mut egui::Ui, pal: Palette) {
        caption(ui, pal, icon::BELL_RINGING, "Alerts close to firing");
        let mut near: Vec<(f64, Symbol, bool, f64, Option<f64>)> = self
            .state
            .alerts
            .iter()
            .filter(|a| !a.fired)
            .map(|a| {
                let away = self.quotes.get(&a.symbol).map(|q| (q.0 - a.price).abs());
                let rank = away.map_or(f64::MAX, |d| d / a.price.abs().max(1e-9));
                (rank, a.symbol.clone(), a.above, a.price, away)
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        if near.is_empty() {
            quiet(ui, pal, "No alerts waiting.");
        }
        let mut show = None;
        for (_, symbol, above, level, away) in near.into_iter().take(4) {
            let name = format!("{} {} {}", symbol.name, if above { "above" } else { "below" }, price(level));
            let away = away.map_or_else(|| "no price yet".to_string(), |d| format!("{d:.*} away", crate::chart::decimals(level)));
            let share = if ui.available_width() < 560.0 { 1.0 } else { 0.66 };
            if table_row(ui, if crate::kit::finger() { 44.0 } else { 28.0 }, &name, theme::ui_font(13.5), pal.ink, &[(share, away, pal.mute)]).clicked() {
                show = Some(symbol);
            }
        }
        if let Some(s) = show {
            self.set_symbol(s);
            self.home = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trade(symbol: &str, buy: bool, volume: f64, open: f64, now: f64, sl: f64) -> Position {
        Position { symbol: symbol.into(), buy, volume, open, now, sl, profit: 1.0, ..Default::default() }
    }

    #[test]
    fn one_row_per_symbol_and_side() {
        let rows = held(&[trade("X", true, 1.0, 10.0, 12.0, 9.0), trade("X", true, 3.0, 14.0, 12.0, 0.0), trade("X", false, 1.0, 10.0, 12.0, 0.0)]);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].count, rows[0].lots, rows[0].average, rows[0].to_stop, rows[0].open_ended, rows[0].profit), (2, 4.0, 13.0, Some(3.0), true, 2.0));
    }

    #[test]
    fn risk_counts_only_what_has_a_stop() {
        let all = [trade("X", true, 2.0, 10.0, 12.0, 9.0), trade("X", false, 1.0, 10.0, 12.0, 13.0), trade("X", true, 1.0, 10.0, 12.0, 0.0)];
        assert_eq!(at_stops(&all, |_| Some(100.0)), (-500.0, 1));
        assert_eq!(at_stops(&all, |_| None), (0.0, 3));
    }

    #[test]
    fn the_week_ends_at_the_balance() {
        let deal = |time, profit| Deal { time, profit, ..Default::default() };
        assert_eq!(run_up(&[deal(1, 9.0), deal(10, 5.0), deal(11, -2.0)], 5, 100.0), (vec![97.0, 102.0, 100.0], 3.0));
    }
}
