//! The first run: a few short questions on one card, each of them skippable, and each
//! changeable later in Settings. What is picked applies at once.

use super::*;

const STEPS: usize = 6;

#[derive(Default)]
pub(super) struct Setup {
    step: usize,
    pin: [String; 2],
    said: String,
}

/// A segmented row; true when another one was pressed.
fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, now: T, of: &[(T, &str)]) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for &(value, text) in of {
            if ui.selectable_label(now == value, text).clicked() && now != value {
                picked = Some(value);
            }
        }
    });
    picked
}

fn title(ui: &mut egui::Ui, pal: Palette, glyph: &str, text: &str, sub: &str) {
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 26.0, pal.accent.gamma_multiply(0.18));
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, theme::ui_font(26.0), pal.accent);
        ui.add_space(8.0);
        theme::need_glyphs(ui.ctx(), text);
        ui.label(RichText::new(text).font(bold(19.0)));
        ui.label(RichText::new(sub).size(12.0).color(pal.mute));
    });
    ui.add_space(12.0);
}

fn label(ui: &mut egui::Ui, pal: Palette, glyph: &str, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(format!("{glyph}  {text}")).size(12.0).color(pal.mute));
}

impl App {
    pub(super) fn setup_window(&mut self, ctx: &egui::Context, pal: Palette) {
        if self.state.onboarded || self.guard.lock.on() {
            return;
        }
        let wide = (ctx.content_rect().width() - 40.0).min(400.0);
        let high = (ctx.content_rect().height() - 40.0).min(560.0);
        let frame = egui::Frame::window(&ctx.global_style()).fill(pal.panel).inner_margin(20);
        let step = self.setup.step;
        let (mut next, mut back, mut done) = (false, false, false);
        egui::Modal::new(egui::Id::unique("setup")).frame(frame).show(ctx, |ui| {
            ui.set_width(wide);
            ui.set_height(high);
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                // The foot first, so it stays put whatever the step holds.
                ui.horizontal(|ui| {
                    if step == 0 {
                        done = ui.button("Skip all").clicked();
                    } else {
                        back = ui.button(format!("{}  Back", icon::ARROW_LEFT)).clicked();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let text = if step + 1 == STEPS { format!("{}  Start", icon::CHECK) } else { format!("Next  {}", icon::ARROW_RIGHT) };
                        let fill = pal.ink;
                        next = ui.add(egui::Button::new(RichText::new(text).font(bold(14.0)).color(pal.panel.to_opaque())).fill(fill).min_size(vec2(120.0, 34.0))).clicked();
                        if step > 0 && step + 1 < STEPS && ui.button("Skip").clicked() {
                            next = true;
                        }
                    });
                });
                ui.add_space(8.0);
                let (dots, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                for i in 0..STEPS {
                    let x = dots.center().x + (i as f32 - (STEPS - 1) as f32 / 2.0) * 16.0;
                    ui.painter().circle_filled(pos2(x, dots.center().y), 4.0, if i == step { pal.accent } else { pal.line });
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    egui::ScrollArea::vertical().id_salt(("setup", step)).auto_shrink([false, false]).show(ui, |ui| self.setup_step(ui, pal, step));
                });
            });
        });
        if next {
            done |= step + 1 == STEPS;
            self.setup.step = (step + 1).min(STEPS - 1);
        }
        if back {
            self.setup.step = step.saturating_sub(1);
        }
        if done {
            self.state.onboarded = true;
            self.setup = Default::default();
            self.trade.save();
        }
    }

    fn setup_step(&mut self, ui: &mut egui::Ui, pal: Palette, step: usize) {
        let name = self.state.name.trim().to_string();
        match step {
            0 => {
                let hello = if name.is_empty() { "Welcome to OpenView".to_string() } else { format!("Hi {name}") };
                title(ui, pal, icon::HAND_WAVING, &hello, "A minute to make it yours. Skip anything.");
                label(ui, pal, icon::USER, "What should we call you?");
                ui.add(egui::TextEdit::singleline(&mut self.state.name).char_limit(30).hint_text("Your name").margin(8).desired_width(f32::INFINITY));
            }
            1 => {
                title(ui, pal, icon::PALETTE, "Make it look right", "You see each change at once.");
                label(ui, pal, icon::MOON, "Mode");
                if let Some(dark) = choice(ui, self.state.dark, &[(true, "Dark"), (false, "Light")]) {
                    self.state.dark = dark;
                }
                label(ui, pal, icon::DROP, "Theme");
                let themes: Vec<(u8, &str)> = theme::FAMILIES.iter().enumerate().map(|(i, n)| (i as u8, *n)).collect();
                if let Some(t) = choice(ui, self.state.theme, &themes) {
                    self.state.theme = t;
                }
                label(ui, pal, icon::CHART_BAR, "Candles");
                for (name, look) in openview::look::builtin() {
                    if ui.selectable_label(self.state.look == look, name).clicked() {
                        self.state.look = look;
                    }
                }
            }
            2 => {
                title(ui, pal, icon::CURRENCY_CIRCLE_DOLLAR, "Show money in", "Beside your broker's currency, at the day's rate.");
                if flags::currency_list(ui, "setup-currency", &mut self.state.second_currency, ui.available_height() - 44.0) {
                    self.state.second_rate = 0.0;
                }
            }
            3 => {
                title(ui, pal, icon::CHART_LINE_UP, "Your chart", "What opens first.");
                let now = self.state.layout.panes[0].symbol.clone();
                label(ui, pal, icon::COINS, "Symbol");
                let mt5 = |s: &str| Symbol::new(Source::Mt5, s);
                let symbols = [mt5("XAUUSD"), mt5("EURUSD"), mt5("GBPUSD"), Symbol::new(Source::Binance, "BTCUSDT"), Symbol::new(Source::Binance, "ETHUSDT")];
                ui.horizontal_wrapped(|ui| {
                    for s in symbols {
                        if ui.selectable_label(now == s, &s.name).clicked() && now != s {
                            self.set_symbol(s);
                        }
                    }
                });
                label(ui, pal, icon::CLOCK, "Timeframe");
                let tfs: Vec<(usize, &str)> = ["1m", "5m", "15m", "1H", "4H", "1D"].iter().filter_map(|n| TIMEFRAMES.iter().position(|t| t.0 == *n).map(|i| (i, *n))).collect();
                if let Some(tf) = choice(ui, self.state.layout.panes[0].tf, &tfs) {
                    self.state.layout.panes[0].tf = tf;
                }
                label(ui, pal, icon::FUNCTION, "Indicators");
                let presets: [(&str, &[&str]); 3] = [("Averages 9 and 21", &["ema9", "ema21"]), ("Averages 9, 21, 34 and 90", &["ema9", "ema21", "ema34", "ema90"]), ("No indicators", &[])];
                for (text, ids) in presets {
                    let on = self.state.layout.panes[0].studies.iter().map(|s| s.id.as_str()).eq(ids.iter().copied());
                    if ui.selectable_label(on, text).clicked() {
                        self.state.layout.panes[0].studies = ids.iter().map(|id| Study::standard(id)).collect();
                    }
                }
                if ui.selectable_label(false, "Smart money, Fibonacci and pivot levels").clicked() {
                    self.state.apply_setup(0);
                }
            }
            4 => {
                title(ui, pal, icon::LIGHTNING, "How you trade", "Orders, and what the chart shows of them.");
                label(ui, pal, icon::SCALES, "Default lot size");
                ui.add(egui::DragValue::new(&mut self.trade.prefs.lots).speed(0.01).range(0.001..=10_000.0).max_decimals(3).suffix(" lots"));
                label(ui, pal, icon::STACK_SIMPLE, "Open trades on the chart");
                if let Some(all) = choice(ui, self.state.chart.trading.all_lines, &[(false, "Average"), (true, "All of them")]) {
                    self.state.chart.trading.all_lines = all;
                }
                label(ui, pal, icon::SIDEBAR, "Panels");
                ui.checkbox(&mut self.state.show_watch, "Watchlist");
                ui.checkbox(&mut self.state.show_tools, "Drawing tools");
                label(ui, pal, icon::LIGHTNING, "One-click trading");
                if self.trade.one_click() {
                    if ui.button("On. Turn it off").clicked() {
                        self.trade.set_one_click(false);
                    }
                } else if self.trade.account.is_some() {
                    ui.label(RichText::new("Off. When on, Buy, Sell and dragged lines are sent with no question.").size(12.0));
                    if ui.button("Turn one-click on").clicked() {
                        self.trade.set_one_click(true);
                    }
                } else {
                    ui.label(RichText::new("Off. You can turn it on once MetaTrader is connected.").size(12.0));
                }
            }
            _ => {
                let ready = if name.is_empty() { "Last step".to_string() } else { format!("Last step, {name}") };
                title(ui, pal, icon::LOCK_SIMPLE, &ready, "Keep the trading for yourself.");
                label(ui, pal, icon::BABY, "Child lock");
                if self.guard.lock.has_pin() {
                    ui.label("A PIN is set. Change it under Settings, Child lock.");
                } else {
                    for (field, hint) in self.setup.pin.iter_mut().zip(["6 digit PIN", "The same again"]) {
                        ui.add(egui::TextEdit::singleline(field).password(true).char_limit(6).hint_text(hint).margin(8).desired_width(160.0));
                        field.retain(|c| c.is_ascii_digit());
                    }
                    if ui.button("Set PIN").clicked() {
                        self.setup.said = if self.setup.pin[0] != self.setup.pin[1] {
                            "The two do not match.".into()
                        } else {
                            match self.guard.lock.set_pin(&self.setup.pin[0]) {
                                Ok(()) => String::new(),
                                Err(e) => e,
                            }
                        };
                    }
                    if !self.setup.said.is_empty() {
                        ui.label(RichText::new(&self.setup.said).color(pal.down));
                    }
                }
                label(ui, pal, icon::DEVICE_MOBILE, "Phone");
                ui.checkbox(&mut self.state.phone_relay, "Send gold and forex prices to my phone");
                ui.label(RichText::new("Needs the same sign-in on both, under Account.").size(12.0).color(pal.mute));
            }
        }
    }
}
