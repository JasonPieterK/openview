//! The dashboard: your account and markets at a glance, one press from the chart.

use super::*;

/// Timeframe of the little price lines (1 hour).
pub(super) const SPARK_TF: usize = 5;

/// Decorative tiles: neutral, readable on light and dark.
const GRAY: Color32 = Color32::from_rgb(115, 115, 115);
const AMBER: Color32 = Color32::from_rgb(245, 158, 11);

/// A round tinted spot with an icon in it.
pub(super) fn icon_spot(p: &egui::Painter, center: egui::Pos2, radius: f32, glyph: &str, color: Color32) {
    p.circle_filled(center, radius, color.gamma_multiply(0.18));
    p.text(center, Align2::CENTER_CENTER, glyph, theme::ui_font(radius * 1.1), color);
}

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

/// A card with a coloured title.
fn card(ui: &mut egui::Ui, pal: Palette, glyph: &str, title: &str, color: Color32, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(pal.panel2).corner_radius(14).inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (spot, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            icon_spot(ui.painter(), spot.center(), 14.0, glyph, color);
            ui.label(RichText::new(title).font(bold(14.5)));
        });
        ui.add_space(8.0);
        body(ui);
    });
}

/// How far block number `k` has faded in since the dashboard was opened.
fn arrived(ctx: &egui::Context, k: usize) -> f32 {
    let id = egui::Id::unique("home-since");
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let (since, seen) = ctx.data(|d| d.get_temp::<(f64, u64)>(id)).unwrap_or((now, frame));
    let since = if frame > seen + 1 { now } else { since };
    ctx.data_mut(|d| d.insert_temp(id, (since, frame)));
    motion::entered(ctx, ((now - since) as f32 - 0.03 * k as f32).max(0.0), motion::TIME)
}

fn block(ui: &mut egui::Ui, k: usize, body: impl FnOnce(&mut egui::Ui)) {
    let t = arrived(ui.ctx(), k);
    // Each block rises into place as it fades in.
    ui.add_space(14.0 * (1.0 - t));
    ui.scope(|ui| {
        // Visible from the first frame.
        ui.set_opacity(0.4 + 0.6 * t);
        body(ui);
    });
    ui.add_space((12.0 - 14.0 * (1.0 - t)).max(0.0));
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

impl App {
    /// Symbols the dashboard draws, so that their history is asked for.
    pub(super) fn home_symbols(&self) -> Vec<Symbol> {
        self.watch_rows().into_iter().filter(|s| self.available(s)).take(16).collect()
    }

    pub(super) fn home_page(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let mut open = None;
        let mut layout = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 8)).show(ui, |ui| {
                let narrow = ui.available_width() < 640.0;
                block(ui, 0, |ui| self.account_hero(ui, pal));
                block(ui, 1, |ui| self.quick_actions(ui, pal));
                block(ui, 2, |ui| {
                    card(ui, pal, icon::STAR, "Watchlist", AMBER, |ui| open = self.market_cards(ui, pal));
                });
                block(ui, 3, |ui| {
                    ui.columns(if narrow { 1 } else { 2 }, |cols| {
                        let n = cols.len();
                        self.positions_card(&mut cols[0], pal);
                        if n == 1 {
                            cols[0].add_space(12.0);
                        }
                        self.closed_card(&mut cols[n - 1], pal);
                    });
                });
                block(ui, 4, |ui| {
                    ui.columns(if narrow { 1 } else { 2 }, |cols| {
                        let n = cols.len();
                        let symbols = self.home_symbols();
                        card(&mut cols[0], pal, icon::FIRE, "Biggest moves today", GRAY, |ui| {
                            let mut movers: Vec<(&Symbol, f64)> = symbols.iter().filter_map(|s| Some((s, self.quotes.get(s)?.1))).collect();
                            movers.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
                            let top = movers.first().map_or(1.0, |m| m.1.abs().max(0.01));
                            for (s, change) in movers.into_iter().take(6) {
                                let path = self.path_of(s).to_string();
                                let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), if crate::kit::finger() { 44.0 } else { 30.0 }), Sense::click());
                                let color = if change >= 0.0 { pal.up } else { pal.down };
                                let grow = motion::follow(ui.ctx(), res.id, change.abs() / top, 8.0) as f32;
                                let p = ui.painter();
                                let bar = Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(rect.width() * grow, rect.height() - 4.0));
                                p.rect_filled(bar, 8.0, color.gamma_multiply(0.15 + 0.13 * motion::hover(&res)));
                                let glyph = if change >= 0.0 { icon::TREND_UP } else { icon::TREND_DOWN };
                                self.marks.paint(p, rect.left_center() + vec2(16.0, 0.0), s, &path);
                                let named = p.text(rect.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, format!("{glyph}  {}", s.name), bold(13.0), pal.ink);
                                p.text(pos2(named.right() + 8.0, rect.center().y), Align2::LEFT_CENTER, src_name(s.src), theme::ui_font(12.0), pal.mute);
                                p.text(rect.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, format!("{change:+.2}%"), mono(12.5), color);
                                res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}, {change:+.2}%", s.name, src_name(s.src))));
                                if res.clicked() {
                                    open = Some(s.clone());
                                }
                            }
                        });
                        if n == 1 {
                            cols[0].add_space(12.0);
                        }
                        card(&mut cols[n - 1], pal, icon::SQUARES_FOUR, "Saved layouts", GRAY, |ui| {
                            if self.state.saved.is_empty() {
                                ui.label(RichText::new("Save one from the layout button above the chart.").color(pal.mute));
                            }
                            for name in self.state.saved.keys() {
                                if ui.button(format!("{}  {name}", icon::LAYOUT)).clicked() {
                                    layout = Some(name.clone());
                                }
                            }
                        });
                    });
                });
            });
        });
        if let Some(s) = open {
            self.set_symbol(s);
            self.home = false;
        }
        if layout.is_some_and(|n| self.state.open_layout(&n)) {
            self.active = 0;
            self.views.iter_mut().for_each(View::reset);
            self.home = false;
        }
    }

    /// Balance first and biggest, with a badge saying whose money it is.
    fn account_hero(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let Some(a) = self.trade.account.clone() else {
            card(ui, pal, icon::PLUGS, "Your account", GRAY, |ui| {
                let why = if cfg!(target_os = "android") { "Your account shows here while OpenView runs on your PC with Send my money and trades on. Trading is on the computer." } else { "Open MetaTrader 5 and log in to see your account here." };
                ui.label(RichText::new(why).color(pal.mute));
            });
            return;
        };
        let (color, glyph, kind) = if a.demo { (GRAY, icon::GRADUATION_CAP, "DEMO ACCOUNT") } else { (pal.down, icon::SEAL_WARNING, "REAL MONEY") };
        let (pair, ink) = crate::theme::soft(if ui.visuals().dark_mode { 0.0 } else { 1.0 });
        let behind = ui.painter().add(egui::Shape::Noop);
        let hero = egui::Frame::new().inner_margin(20).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let narrow = ui.available_width() < 460.0;
            let server = format!("{} · {}", a.login, a.server);
            ui.horizontal(|ui| {
                let (spot, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                icon_spot(ui.painter(), spot.center(), 18.0, icon::WALLET, ink);
                ui.label(RichText::new("Balance").font(bold(13.0)).color(ink));
                // On the gradient the account kind needs a solid ground.
                pill(ui, glyph, kind, color, true);
                if !narrow {
                    pill(ui, icon::BANK, &server, ink, false);
                }
            });
            // A long server name gets its own line on a phone.
            if narrow {
                pill(ui, icon::BANK, &server, ink, false);
            }
            let text = format!("{} {}", openview::core::money(a.balance), a.currency);
            let font = fit(ui.painter(), &text, bold(44.0), ui.available_width());
            ui.label(RichText::new(text).font(font).color(ink));
            if let Some(more) = openview::convert::also(a.balance, &a.currency) {
                let font = fit(ui.painter(), &more, bold(22.0), ui.available_width());
                ui.label(RichText::new(more).font(font).color(ink));
            }
        });
        ui.painter().set(behind, crate::kit::gradient(hero.response.rect, 18.0, pair));
        ui.add_space(10.0);
        let tone = |v: f64| if v.abs() < 0.005 { pal.mute } else if v > 0.0 { pal.up } else { pal.down };
        let tiles = [
            (icon::SCALES, "Equity", openview::core::money(a.equity), pal.ink, GRAY),
            (icon::PULSE, "Open profit", signed(a.profit), tone(a.profit), GRAY),
            (icon::CALENDAR_CHECK, "Closed today", signed(a.day_closed), tone(a.day_closed), AMBER),
            (icon::PIGGY_BANK, "Free margin", openview::core::money(a.free), pal.ink, GRAY),
        ];
        let per = if ui.available_width() < 640.0 { 2 } else { 4 };
        for row in tiles.chunks(per) {
            ui.columns(per, |c| {
                for (k, (glyph, name, value, ink, color)) in row.iter().enumerate() {
                    let (rect, res) = c[k].allocate_exact_size(vec2(c[k].available_width(), 78.0), Sense::hover());
                    let lift = motion::presence(c[k].ctx(), res.id, res.hovered());
                    let rect = rect.translate(vec2(0.0, -3.0 * lift));
                    let p = c[k].painter();
                    p.rect(rect, 14.0, color.gamma_multiply(0.10 + 0.06 * lift), Stroke::NONE, egui::StrokeKind::Inside);
                    icon_spot(p, rect.right_top() + vec2(-24.0, 24.0), 14.0 + 2.0 * lift, glyph, *color);
                    p.text(rect.left_top() + vec2(14.0, 16.0), Align2::LEFT_CENTER, *name, bold(12.0), pal.mute);
                    let amount = [a.equity, a.profit, a.day_closed, a.free][tiles.iter().position(|t| t.1 == *name).unwrap_or(0)];
                    let more = openview::convert::also(amount, &a.currency);
                    let y = if more.is_some() { 42.0 } else { 50.0 };
                    p.text(rect.left_top() + vec2(14.0, y), Align2::LEFT_CENTER, value, fit(p, value, mono(20.0), rect.width() - 24.0), *ink);
                    if let Some(more) = more {
                        p.text(rect.left_top() + vec2(14.0, 64.0), Align2::LEFT_CENTER, &more, fit(p, &more, mono(12.0), rect.width() - 24.0), pal.mute);
                    }
                }
            });
            ui.add_space(6.0);
        }
    }

    fn quick_actions(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let actions = [
            (icon::CHART_LINE_UP, "Chart", GRAY),
            (icon::FUNCTION, "Indicators", GRAY),
            (icon::PLUS_CIRCLE, "Add symbol", GRAY),
            (icon::BELL_RINGING, "Price alert", AMBER),
            (icon::GEAR_SIX, "Settings", GRAY),
        ];
        let per = if ui.available_width() < 640.0 { 3 } else { 5 };
        let mut pressed = None;
        for (row, chunk) in actions.chunks(per).enumerate() {
            ui.columns(per, |c| {
                for (k, (glyph, name, color)) in chunk.iter().enumerate() {
                    let (rect, res) = c[k].allocate_exact_size(vec2(c[k].available_width(), 66.0), Sense::click());
                    let lift = motion::presence(c[k].ctx(), res.id, res.hovered());
                    let rect = rect.translate(vec2(0.0, -3.0 * lift)).shrink(2.5 * motion::over(c[k].ctx(), res.id.with("down"), res.is_pointer_button_down_on(), 0.06, motion::CLOSE));
                    let p = c[k].painter();
                    p.rect_filled(rect, 14.0, color.gamma_multiply(0.14 + 0.12 * lift));
                    p.text(rect.center() - vec2(0.0, 11.0), Align2::CENTER_CENTER, *glyph, theme::ui_font(22.0 + 4.0 * lift), *color);
                    p.text(rect.center() + vec2(0.0, 18.0), Align2::CENTER_CENTER, *name, bold(12.0), pal.ink);
                    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *name));
                    if res.clicked() {
                        pressed = Some(row * per + k);
                    }
                }
            });
            ui.add_space(6.0);
        }
        match pressed {
            Some(0) => self.home = false,
            Some(1) => {
                self.home = false;
                self.indicators_open = true;
                self.query.clear();
            }
            Some(2) => {
                self.picking = Some(Picking::Watch);
                self.query.clear();
            }
            Some(3) => {
                self.home = false;
                self.alert_open = true;
                let key = self.key(self.active);
                self.alert_price = self.bars.get(&key).and_then(|b| b.last()).map(|b| price(b.c)).unwrap_or_default();
            }
            Some(_) => self.settings = Some(self.settings_page),
            None => {}
        }
    }

    /// A card per watched symbol, with its last two days as a line.
    fn market_cards(&mut self, ui: &mut egui::Ui, pal: Palette) -> Option<Symbol> {
        let mut open = None;
        let symbols = self.home_symbols();
        let wide = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            for s in &symbols {
                // As many to a row as fit, stretched to the full width.
                let per = ((wide + 6.0) / 200.0).floor().max(1.0);
                let (rect, res) = ui.allocate_exact_size(vec2((wide - 6.0 * (per - 1.0)) / per - 0.5, 108.0), Sense::click());
                let path = self.path_of(s).to_string();
                let lift = motion::presence(ui.ctx(), res.id, res.hovered());
                let rect = rect.translate(vec2(0.0, -3.0 * lift));
                let quote = self.quotes.get(s).copied();
                let color = quote.map_or(pal.mute, |q| if q.1 >= 0.0 { pal.up } else { pal.down });
                let p = ui.painter();
                p.rect(rect, 12.0, color.gamma_multiply(0.07 + 0.07 * lift), Stroke::NONE, egui::StrokeKind::Inside);
                self.marks.paint(p, rect.left_top() + vec2(20.0, 20.0), s, &path);
                let mut name = egui::text::LayoutJob::simple_singleline(s.name.clone(), bold(13.5), pal.ink);
                name.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 46.0);
                let name = p.layout_job(name);
                p.galley(rect.left_top() + vec2(38.0, 6.0), name, pal.ink);
                // The same name can come from both, so every card says where its price is from.
                p.text(rect.left_top() + vec2(38.0, 30.0), Align2::LEFT_CENTER, src_name(s.src), theme::ui_font(12.0), pal.mute);
                let mut said = format!("{}, {}", s.name, src_name(s.src));
                if let Some((last, change)) = quote {
                    let arrow = if change >= 0.0 { icon::ARROW_UP_RIGHT } else { icon::ARROW_DOWN_RIGHT };
                    p.text(rect.left_top() + vec2(12.0, 50.0), Align2::LEFT_CENTER, price(last), mono(14.0), pal.ink);
                    let at = p.text(rect.right_top() + vec2(-12.0, 50.0), Align2::RIGHT_CENTER, format!("{change:+.2}%"), mono(12.0), color);
                    p.text(pos2(at.left() - 6.0, at.center().y), Align2::RIGHT_CENTER, arrow, theme::ui_font(13.0), color);
                    said = format!("{said}, price {}, {change:+.2}% today", price(last));
                } else {
                    p.text(rect.left_top() + vec2(12.0, 50.0), Align2::LEFT_CENTER, "no data yet", theme::ui_font(12.0), pal.mute);
                    said += ", no data yet";
                }
                if let Some(bars) = self.bars.get(&(s.clone(), SPARK_TF)).filter(|b| b.len() > 1) {
                    let last = &bars[bars.len().saturating_sub(48)..];
                    let (lo, hi) = last.iter().fold((f64::MAX, f64::MIN), |a, b| (a.0.min(b.c), a.1.max(b.c)));
                    let span = (hi - lo).max(1e-12);
                    let area = Rect::from_min_max(rect.left_top() + vec2(12.0, 66.0), rect.right_bottom() - vec2(12.0, 10.0));
                    let line: Vec<egui::Pos2> = last
                        .iter()
                        .enumerate()
                        .map(|(i, b)| pos2(area.left() + area.width() * i as f32 / (last.len() - 1) as f32, area.bottom() - area.height() * ((b.c - lo) / span) as f32))
                        .collect();
                    let color = if last[last.len() - 1].c >= last[0].c { pal.up } else { pal.down };
                    p.add(egui::Shape::line(line, Stroke::new(1.6, color)));
                }
                res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
                if res.on_hover_text(&said).clicked() {
                    open = Some(s.clone());
                }
            }
        });
        open
    }

    fn positions_card(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let title = format!("Open positions ({})", self.trade.positions.len());
        card(ui, pal, icon::BRIEFCASE, &title, GRAY, |ui| {
            if self.trade.positions.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(icon::COFFEE).size(30.0).color(pal.mute));
                    ui.label(RichText::new("Nothing open.").color(pal.mute));
                });
            }
            for p in self.trade.positions.iter().take(8) {
                let total = p.profit + p.swap;
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let color = if total >= 0.0 { pal.up } else { pal.down };
                        let cur = self.trade.account.as_ref().map_or("", |a| a.currency.as_str());
                        ui.add(egui::Label::new(RichText::new(openview::convert::both(signed(total), total, cur)).font(mono(13.0)).color(color)).extend());
                        ui.add(egui::Label::new(RichText::new(price(p.open)).font(mono(12.0)).color(pal.mute)).extend());
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let (glyph, side, color) = if p.buy { (icon::ARROW_UP, "BUY", theme::side_text(true, ui.visuals().dark_mode)) } else { (icon::ARROW_DOWN, "SELL", theme::side_text(false, ui.visuals().dark_mode)) };
                            pill(ui, glyph, side, color, false);
                            self.marks.mt5(ui, &self.trade.specs, &p.symbol);
                            ui.add(egui::Label::new(RichText::new(format!("{} {}", super::trade::lots(p.volume), p.symbol)).font(bold(13.0))).truncate());
                        });
                    });
                });
            }
        });
    }

    fn closed_card(&mut self, ui: &mut egui::Ui, pal: Palette) {
        card(ui, pal, icon::CLOCK_COUNTER_CLOCKWISE, "Recent closed trades", GRAY, |ui| {
            let results: Vec<f64> = self.trade.deals.iter().filter(|d| !d.entry).map(|d| d.profit + d.commission + d.swap).collect();
            if results.is_empty() {
                ui.label(RichText::new("No closed trades in this period.").color(pal.mute));
                return;
            }
            let won = results.iter().filter(|r| **r > 0.0).count();
            let net: f64 = results.iter().sum();
            ui.horizontal_wrapped(|ui| {
                pill(ui, icon::TROPHY, &format!("{}% won", won * 100 / results.len()), AMBER, false);
                pill(ui, icon::LIST_CHECKS, &format!("{} trades", results.len()), GRAY, false);
                let cur = self.trade.account.as_ref().map_or("", |a| a.currency.as_str());
                pill(ui, icon::COINS, &openview::convert::both(signed(net), net, cur), if net >= 0.0 { pal.up } else { pal.down }, false);
            });
            ui.add_space(4.0);
            for d in self.trade.deals.iter().rev().filter(|d| !d.entry).take(8) {
                let total = d.profit + d.commission + d.swap;
                let color = if total >= 0.0 { pal.up } else { pal.down };
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        pill(ui, if total >= 0.0 { icon::TREND_UP } else { icon::TREND_DOWN }, &signed(total), color, false);
                        ui.add(egui::Label::new(RichText::new(price(d.price)).font(mono(12.0)).color(pal.mute)).extend());
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.label(RichText::new(if total >= 0.0 { icon::CHECK_CIRCLE } else { icon::X_CIRCLE }).size(16.0).color(color));
                            self.marks.mt5(ui, &self.trade.specs, &d.symbol);
                            ui.add(egui::Label::new(RichText::new(format!("{} {}", super::trade::lots(d.volume), d.symbol)).font(bold(13.0))).truncate());
                        });
                    });
                });
            }
        });
    }
}
