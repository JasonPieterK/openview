//! The one settings window for the whole app.

use super::*;

const PAGES: [(&str, &str); 5] = [
    (icon::CHART_LINE, "Chart"),
    (icon::BRIEFCASE, "Trading"),
    (icon::PLUGS, "Data"),
    (icon::KEYBOARD, "Keys"),
    (icon::USER_CIRCLE, "Account"),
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
            ui.set_width((screen.x - 48.0).min(760.0));
            let tall = (screen.y - 160.0).clamp(260.0, 520.0);
            // A phone has no room for a side menu: the pages become a row above.
            let narrow = screen.x < 700.0;
            let outer = if narrow { egui::Layout::top_down(Align::LEFT) } else { egui::Layout::left_to_right(Align::TOP) };
            ui.with_layout(outer, |ui| {
                let menu = |ui: &mut egui::Ui| {
                    ui.spacing_mut().button_padding = vec2(12.0, 9.0);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (k, (glyph, name)) in PAGES.iter().enumerate() {
                        ui.selectable_value(&mut page, k, format!("{glyph}   {name}"));
                    }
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
                0 => self.chart_page(ui),
                1 => self.trading_page(ui, pal),
                2 => {
                    for (src, (ok, text)) in &self.status {
                        let name = if *src == src_id(Source::Binance) { "Binance" } else { "MetaTrader 5" };
                        let glyph = if *ok { icon::PLUGS_CONNECTED } else { icon::PLUGS };
                        ui.label(RichText::new(format!("{glyph}  {name}: {text}")).color(if *ok { pal.up } else { pal.down }));
                    }
                    ui.add_space(8.0);
                    ui.label("Binance gives crypto with no account. MetaTrader 5 gives gold, forex, indices and stocks from your broker: install it, open it and log in once. OpenView finds it by itself.");
                }
                3 => {
                    egui::Grid::new("keys").num_columns(2).striped(true).spacing([24.0, 5.0]).show(ui, |ui| {
                        for (key, what) in KEYS {
                            ui.label(RichText::new(key).font(mono(12.0)));
                            ui.label(what);
                            ui.end_row();
                        }
                    });
                }
                _ => {
                    ui.label("Sign in to keep layouts, drawings and settings on all your devices.");
                    if ui.button(format!("{}  Open account", icon::USER_CIRCLE)).clicked() {
                        self.account_open = true;
                    }
                }
            });
                });
            });
        });
        self.settings_page = page;
        self.settings = (open && self.settings.is_some() && !self.account_open).then_some(page);
    }

    fn chart_page(&mut self, ui: &mut egui::Ui) {
        section(ui, "Appearance", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Theme");
                ui.selectable_value(&mut self.state.dark, true, format!("{}  Dark", icon::MOON));
                ui.selectable_value(&mut self.state.dark, false, format!("{}  Light", icon::SUN));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Time zone on the chart");
                ui.selectable_value(&mut self.state.utc, false, format!("{}  This computer", icon::DESKTOP));
                ui.selectable_value(&mut self.state.utc, true, format!("{}  UTC", icon::GLOBE));
            });
            ui.checkbox(&mut self.state.motion, format!("{}  Smooth animations", icon::SPARKLE));
            ui.checkbox(&mut self.state.show_watch, format!("{}  Watchlist on the right", icon::SIDEBAR_SIMPLE));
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
                if ui.button(format!("{}  Colours", icon::PALETTE)).clicked() {
                    self.colours_open = true;
                    self.settings = None;
                }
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
                self.trade.set_one_click(one);
            }
        });
        section(ui, "Local agent", |ui| {
            ui.add_enabled(self.state.agent_control, egui::Checkbox::new(&mut self.trade.prefs.agent_trade, "Let my local agent trade"))
                .on_disabled_hover_text("Switch agent control on under Agent first.");
            ui.horizontal_wrapped(|ui| {
                ui.label("Largest order it may send (lots)");
                ui.add(egui::DragValue::new(&mut self.trade.prefs.agent_max_lots).speed(0.01).range(0.01..=100.0).max_decimals(2));
            });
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
