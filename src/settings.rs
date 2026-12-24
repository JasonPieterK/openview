//! The one settings window for the whole app.

use super::*;
use crate::theme::{self, ui_font};

pub(super) const ACCOUNT: usize = 6;
pub(super) const SECURITY: usize = 7;

const PAGES: [(&str, &str); 9] = [
    (icon::PALETTE, "Appearance"),
    (icon::CHART_LINE, "Chart"),
    (icon::LAYOUT, "Layout"),
    (icon::BRIEFCASE, "Trading"),
    (icon::PLUGS, "Data"),
    (icon::KEYBOARD, "Keys"),
    (icon::USER_CIRCLE, "Account"),
    (icon::SHIELD_CHECK, "Security"),
    (icon::SCALES, "Legal"),
];

const KEYS: [(&str, &str); 17] = [
    ("Wheel", "Zoom about the newest candle"),
    ("Ctrl + wheel or pinch", "Zoom about the pointer"),
    ("Shift + wheel, drag", "Move the chart"),
    ("Drag price or time axis", "Stretch that axis"),
    ("Double-click an axis", "Back to automatic"),
    ("Right click", "Buy, sell, alert and chart actions"),
    ("Letters", "Search symbols"),
    ("Digits, then Enter", "Change timeframe (15, 1h, 4h, 1d, 1w)"),
    ("Arrows, Ctrl + arrows", "Move; faster or zoom"),
    ("Ctrl + K", "Symbol search"),
    ("Ctrl + Z", "Undo a drawing"),
    ("Del", "Delete the selected drawing"),
    ("Esc", "Cancel the tool"),
    ("Alt + R", "Reset the chart"),
    ("Alt + L / P", "Log / percent scale"),
    ("Alt + T, H, V, C, F", "Trend, horizontal, vertical, cross, Fibonacci"),
    ("Alt + Shift + R", "Rectangle"),
];

impl App {
    pub(super) fn app_settings_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let t = motion::presence(ctx, egui::Id::unique("app-settings-t"), self.settings.is_some());
        self.settings_page = self.settings.unwrap_or(self.settings_page);
        if t <= 0.0 {
            return;
        }
        let mut page = self.settings_page;
        let mut open = true;
        dialog(ctx, "Settings", "app-settings", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            let screen = ui.ctx().content_rect().size();
            ui.set_width((screen.x - 48.0).min(980.0));
            // A phone has no room for a side menu: the pages become a row above.
            let narrow = screen.x < 700.0;
            // Its rows of pages take height of their own.
            let tall = (screen.y - if narrow { 320.0 } else { 150.0 }).clamp(220.0, 700.0);
            let outer = if narrow { egui::Layout::top_down(Align::LEFT) } else { egui::Layout::left_to_right(Align::TOP) };
            ui.with_layout(outer, |ui| {
                let menu = |ui: &mut egui::Ui| {
                    ui.spacing_mut().button_padding = vec2(12.0, 9.0);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let slot = ui.painter().add(egui::Shape::Noop);
                    let color = ui.visuals().selection.bg_fill;
                    let mut chosen = None;
                    ui.visuals_mut().selection.bg_fill = egui::Color32::TRANSPARENT;
                    for (k, (glyph, name)) in PAGES.iter().enumerate() {
                        let res = ui.selectable_value(&mut page, k, format!("{glyph}   {name}"));
                        if page == k {
                            chosen = Some(res.rect);
                        }
                    }
                    motion::pill(ui, "settings-page", slot, chosen, color);
                };
                if narrow {
                    ui.horizontal_wrapped(menu);
                } else {
                    ui.allocate_ui_with_layout(vec2(160.0, tall), Layout::top_down_justified(Align::LEFT), menu);
                }
                ui.separator();
                ui.add_space(8.0);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), tall), Layout::top_down(Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    ui.label(RichText::new(PAGES[page].1).font(bold(20.0)));
                    ui.add_space(4.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match page {
                0 => self.appearance_page(ui),
                1 => self.chart_page(ui),
                2 => self.layout_page(ui),
                3 => self.trading_page(ui, pal),
                4 => {
                    for (src, (ok, text)) in &self.status {
                        let name = if *src == src_id(Source::Binance) { "Binance" } else { "MetaTrader 5" };
                        let glyph = if *ok { icon::PLUGS_CONNECTED } else { icon::PLUGS };
                        ui.label(RichText::new(format!("{glyph}  {name}: {text}")).color(if *ok { pal.up } else { pal.down }));
                    }
                    ui.add_space(8.0);
                    ui.label("Binance gives crypto with no account. MetaTrader 5 gives gold, forex, indices and stocks from your broker: install it, open it and log in once. OpenView finds it by itself.");
                }
                5 => {
                    egui::Grid::new("keys").num_columns(2).striped(true).spacing([24.0, 5.0]).show(ui, |ui| {
                        for (key, what) in KEYS {
                            ui.label(RichText::new(key).font(mono(12.0)));
                            ui.label(what);
                            ui.end_row();
                        }
                    });
                }
                ACCOUNT => section(ui, "Account", |ui| self.account_body(ui)),
                8 => self.legal_page(ui),
                _ => {
                    section(ui, "Password", |ui| self.password_body(ui));
                    section(ui, "Two-step sign-in", |ui| self.two_step_body(ui));
                    section(ui, "Local agent", |ui| {
                        ui.checkbox(&mut self.state.agent_control, format!("{}  Let my local agent control this app", icon::ROBOT));
                        ui.add_enabled(self.state.agent_control && !cfg!(target_os = "android"), egui::Checkbox::new(&mut self.trade.prefs.agent_trade, "Also let it trade in MetaTrader"));
                    });
                }
            });
                });
            });
        });
        self.settings_page = page;
        self.settings = (open && self.settings.is_some() && !(self.account_open && self.account.as_ref().is_some_and(|a| a.email.is_none()))).then_some(page);
    }

    fn chart_page(&mut self, ui: &mut egui::Ui) {
        section(ui, "Time", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Time zone on the chart");
                ui.selectable_value(&mut self.state.utc, false, format!("{}  This computer", icon::DESKTOP));
                ui.selectable_value(&mut self.state.utc, true, format!("{}  UTC", icon::GLOBE));
            });
        });
        section(ui, "Sound", |ui| {
            ui.checkbox(&mut self.state.sound, format!("{}  Sounds: orders, stops, targets and alerts", icon::SPEAKER_HIGH));
            if cfg!(target_os = "android") {
                ui.checkbox(&mut self.state.vibrate, format!("{}  Vibrate on taps and alerts", icon::VIBRATE));
            }
        });
        section(ui, "Price scale", |ui| {
            let p = &mut self.state.layout.panes[self.active];
            ui.checkbox(&mut p.log, format!("{}  Logarithmic scale", icon::CHART_LINE_UP));
            ui.checkbox(&mut p.percent, format!("{}  Percent scale", icon::PERCENT));
        });
        section(ui, "On the chart", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("{}  Structure, zones, Fibonacci", icon::STACK)).clicked() {
                    self.smc_open = true;
                    self.settings = None;
                }
                if ui.button(format!("{}  Buy and sell signals", icon::SIGNPOST)).clicked() {
                    self.signals_open = true;
                    self.settings = None;
                }
            });
        });
    }

    fn appearance_page(&mut self, ui: &mut egui::Ui) {
        section(ui, "Light or dark", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.state.dark, true, format!("{}  Dark", icon::MOON));
                ui.selectable_value(&mut self.state.dark, false, format!("{}  Light", icon::SUN));
            });
        });
        section(ui, "Theme", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (k, name) in theme::FAMILIES.iter().enumerate() {
                    let p = theme::family(k as u8, self.state.dark);
                    let (rect, res) = ui.allocate_exact_size(vec2(132.0, 86.0), Sense::click());
                    let lift = motion::presence(ui.ctx(), egui::Id::unique(("theme-card", k)), res.hovered() || self.state.theme == k as u8);
                    let rect = rect.shrink(4.0 - 4.0 * lift);
                    let q = ui.painter();
                    q.rect_filled(rect, 12.0, p.bg);
                    q.rect_filled(Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(rect.width() - 20.0, 30.0)), 8.0, p.panel2);
                    q.circle_filled(rect.min + vec2(25.0, 25.0), 8.0, p.accent);
                    q.text(pos2(rect.left() + 12.0, rect.bottom() - 18.0), Align2::LEFT_CENTER, *name, ui_font(12.5), p.ink);
                    if self.state.theme == k as u8 {
                        q.text(pos2(rect.right() - 12.0, rect.bottom() - 18.0), Align2::RIGHT_CENTER, icon::CHECK_CIRCLE, ui_font(16.0), p.accent);
                    }
                    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *name));
                    if res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.state.theme = k as u8;
                    }
                }
            });
            if ui.button(format!("{}  Fine-tune single colours", icon::PALETTE)).clicked() {
                self.colours_open = true;
                self.settings = None;
            }
        });
        section(ui, "Motion", |ui| {
            ui.checkbox(&mut self.state.motion, format!("{}  Animations", icon::SPARKLE)).on_hover_text("Turn off if the app feels slow");
        });
    }

    fn layout_page(&mut self, ui: &mut egui::Ui) {
        section(ui, "Show", |ui| {
            ui.checkbox(&mut self.state.show_watch, format!("{}  Watchlist", icon::SIDEBAR_SIMPLE));
            let mut tags = !self.state.hide_tags;
            ui.checkbox(&mut tags, format!("{}  Indicator names on the chart", icon::TAG));
            self.state.hide_tags = !tags;
            let mut ticket = !self.state.hide_ticket;
            ui.checkbox(&mut ticket, format!("{}  Buy and sell buttons on the chart", icon::ARROWS_DOWN_UP));
            self.state.hide_ticket = !ticket;
            if !cfg!(target_os = "android") {
                ui.checkbox(&mut self.trade.prefs.panel, format!("{}  Positions and history", icon::BRIEFCASE));
            }
        });
        section(ui, "Arrange", |ui| {
            ui.label("Drag the dots on a part to move it. It snaps to a side or an edge.");
            if ui.button(format!("{}  Put everything back", icon::ARROW_COUNTER_CLOCKWISE)).clicked() {
                self.state.docks = Default::default();
            }
        });
    }

    fn trading_page(&mut self, ui: &mut egui::Ui, pal: Palette) {
        if cfg!(target_os = "android") {
            ui.label("Trading is on the Windows app only.");
            return;
        }
        section(ui, "Orders", |ui| {
            ui.checkbox(&mut self.trade.prefs.panel, format!("{}  Positions and history panel", icon::BRIEFCASE));
            ui.horizontal_wrapped(|ui| {
                ui.label("Default volume (lots)");
                ui.add(egui::DragValue::new(&mut self.trade.prefs.lots).speed(0.01).range(0.001..=10_000.0).max_decimals(3));
            });
            let mut one = self.trade.one_click();
            if ui.add_enabled(self.trade.account.is_some(), egui::Checkbox::new(&mut one, "One-click trading (no confirmation box)")).changed() {
                self.trade.want_one_click(one);
                self.settings = None;
            }
        });
        section(ui, "Local agent", |ui| {
            ui.add_enabled(self.state.agent_control, egui::Checkbox::new(&mut self.trade.prefs.agent_trade, "Let my local agent trade"))
                .on_disabled_hover_text("Switch agent control on under Agent first.");
            ui.horizontal_wrapped(|ui| {
                ui.label("Largest order it may send (lots)");
                ui.add(egui::DragValue::new(&mut self.trade.prefs.agent_max_lots).speed(0.01).range(0.01..=100.0).max_decimals(2));
            });
            ui.label(RichText::new("With One-click on, the agent's orders go without a confirmation box.").size(11.5));
        });
        ui.label(RichText::new(format!("{}  Trading is risky: you can lose money. Try a demo account first. OpenView gives no financial advice.", icon::WARNING)).color(pal.down).size(11.5));
    }
}

/// A titled block with room around it.
fn section(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(title.to_uppercase()).font(bold(11.0)).color(ui.visuals().weak_text_color()));
    egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(10).inner_margin(14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
    ui.add_space(6.0);
}
