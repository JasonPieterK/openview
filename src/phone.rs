//! Phone screens: the compact layout, the PC's pairing window and the phone's.

use super::*;
use openview::relay::{self, Hub, Link, Source5};

/// Narrower than this is laid out for a phone.
pub(super) fn compact(ctx: &egui::Context) -> bool {
    cfg!(target_os = "android") || std::env::var_os("OPENVIEW_PHONE").is_some() || ctx.content_rect().width() < 700.0
}

fn qr(ui: &mut egui::Ui, text: &str) {
    let Ok(code) = qrcode::QrCode::new(text) else { return };
    let n = code.width();
    let cell = (240.0 / n as f32).floor().max(2.0);
    let side = cell * (n as f32 + 8.0);
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    // Always black on white, whatever the theme: cameras need it.
    ui.painter().rect_filled(rect, 4.0, Color32::WHITE);
    for (i, c) in code.to_colors().into_iter().enumerate() {
        if c == qrcode::Color::Dark {
            let at = rect.min + vec2((i % n) as f32 + 4.0, (i / n) as f32 + 4.0) * cell;
            ui.painter().rect_filled(egui::Rect::from_min_size(at, vec2(cell, cell)), 0.0, Color32::BLACK);
        }
    }
}

impl App {
    /// PC: keep the relay as the switch says, and pass data to the phones.
    pub(super) fn serve_phones(&mut self, ctx: &egui::Context) {
        if cfg!(target_os = "android") {
            return;
        }
        if !self.state.phone_relay {
            self.hub = None;
            return;
        }
        if self.state.phone_token.len() < 10 {
            self.state.phone_token = relay::new_token().unwrap_or_default();
        }
        if self.hub.is_none() && !self.state.phone_token.is_empty() {
            let wake = ctx.clone();
            match Hub::start("0.0.0.0", self.state.phone_token.clone(), move || wake.request_repaint()) {
                Ok(h) => self.hub = Some(h),
                Err(e) => {
                    self.toast = Some((format!("Phone link could not start: {e}"), Instant::now()));
                    self.state.phone_relay = false;
                }
            }
        }
        if let Some(hub) = &mut self.hub {
            let symbols = self.symbols.get(&src_id(Source::Mt5)).map(Vec::as_slice).unwrap_or(&[]);
            let status = self.status.get(&src_id(Source::Mt5)).map(|s| (s.0, s.1.as_str()));
            hub.push(Source5 { bars: &self.bars, quotes: &self.quotes, books: &self.books, symbols, status });
            if hub.phones() > 0 {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
    }

    pub(super) fn phone_window(&mut self, ctx: &egui::Context) {
        let t = motion::presence(ctx, egui::Id::unique("phone-t"), self.phone_open);
        if t <= 0.0 {
            return;
        }
        let mut open = true;
        dialog(ctx, "Phone link", "phone", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 48.0).min(320.0));
            if cfg!(target_os = "android") {
                self.pair_controls(ui);
                return;
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.state.phone_relay, "Send gold and forex to my phone");
                help(ui, "Your phone gets crypto by itself. Gold and forex come from this PC's MetaTrader, over your home Wi-Fi only. Keep OpenView open. If Windows asks, allow access on private networks.");
            });
            let Some(hub) = &self.hub else { return };
            match relay::local_ip() {
                Some(ip) => {
                    let link = Link { host: ip.to_string(), port: hub.port, token: self.state.phone_token.clone() };
                    ui.label("Point your phone's camera at this code:");
                    ui.vertical_centered(|ui| qr(ui, &link.url()));
                    ui.label(RichText::new(format!("Or type on the phone: {ip}, code {}", self.state.phone_token)).size(12.0));
                    ui.label(format!("{} phone(s) connected", hub.phones()));
                }
                None => {
                    ui.label("This PC has no home network address.");
                }
            }
            if ui.button("Unpair all phones").on_hover_text("Makes a new code; phones must scan again").clicked() {
                self.state.phone_token.clear();
                self.hub = None;
            }
        });
        self.phone_open &= open;
    }

    /// The phone's side: typed pairing, for when the camera route is not used.
    fn pair_controls(&mut self, ui: &mut egui::Ui) {
        let path = relay::link_path();
        if let Some(l) = relay::load_link(&path) {
            ui.label(format!("Paired with your PC at {}", l.host));
            if ui.button("Forget this PC").clicked() {
                relay::save_link(&path, None);
            }
            return;
        }
        ui.label("On your PC: open OpenView, press Phone, and scan the code with this phone's camera. Or type it:");
        for (k, name) in ["PC address", "Code"].iter().enumerate() {
            let shown = format!("{name}: {}{}", self.pair_text[k], if self.pair_field == k { "_" } else { "" });
            if ui.selectable_label(self.pair_field == k, shown).clicked() {
                self.pair_field = k;
            }
        }
        // A keypad of our own: the system keyboard is unreliable in a native window.
        egui::Grid::new("keypad").spacing([6.0, 6.0]).show(ui, |ui| {
            for row in [["1", "2", "3"], ["4", "5", "6"], ["7", "8", "9"], [".", "0", icon::BACKSPACE]] {
                for key in row {
                    if ui.add(egui::Button::new(RichText::new(key).size(20.0)).min_size(vec2(70.0, 48.0))).clicked() {
                        let text = &mut self.pair_text[self.pair_field];
                        if key == icon::BACKSPACE {
                            text.pop();
                        } else if text.len() < 20 {
                            text.push_str(key);
                        }
                    }
                }
                ui.end_row();
            }
        });
        let url = format!("openview://pair?h={}&t={}", self.pair_text[0], self.pair_text[1]);
        if ui.add_enabled(Link::parse(&url).is_some(), egui::Button::new("Pair").min_size(vec2(222.0, 40.0))).clicked() {
            relay::save_link(&path, Link::parse(&url).as_ref());
        }
    }

    /// One row of big buttons in place of the desktop's bars and side panels.
    pub(super) fn phone_bar(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let i = self.active;
        ui.horizontal(|ui| {
            let name = self.state.layout.panes[i].symbol.name.clone();
            if ui.add(egui::Button::new(RichText::new(name).font(bold(15.0))).fill(pal.panel2).min_size(vec2(0.0, 40.0))).clicked() {
                self.picking = Some(Picking::Main);
                self.query.clear();
            }
            let tf = self.state.layout.panes[i].tf;
            egui::ComboBox::from_id_salt("tf-phone").width(48.0).selected_text(TIMEFRAMES[tf].0).show_ui(ui, |ui| {
                for (k, t) in TIMEFRAMES.iter().enumerate() {
                    if ui.selectable_label(tf == k, t.0).clicked() {
                        self.state.layout.panes[i].tf = k;
                        self.views[i].reset();
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let big = |glyph: &str| egui::Button::new(RichText::new(glyph).size(20.0)).min_size(vec2(40.0, 40.0));
                ui.menu_button(RichText::new(icon::LIST).size(20.0), |ui| {
                    ui.set_min_width(220.0);
                    let item = |ui: &mut egui::Ui, text: &str| ui.add(egui::Button::new(text).min_size(vec2(210.0, 40.0))).clicked();
                    if item(ui, "Apply my daily setup") {
                        self.state.apply_setup(i);
                        self.views[i].dirty = true;
                        ui.close();
                    }
                    if item(ui, "Structure and zones") {
                        self.smc_open = true;
                        ui.close();
                    }
                    if item(ui, "Buy and sell signals") {
                        self.signals_open = true;
                        ui.close();
                    }
                    if item(ui, "Colours") {
                        self.colours_open = true;
                        ui.close();
                    }
                    if item(ui, if self.state.dark { "Light mode" } else { "Dark mode" }) {
                        self.state.dark = !self.state.dark;
                        ui.close();
                    }
                    if item(ui, "Link to my PC") {
                        self.phone_open = true;
                        ui.close();
                    }
                });
                if ui.add(big(icon::FUNCTION)).on_hover_text("Indicators").clicked() {
                    self.indicators_open = true;
                }
            });
        });
    }
}
