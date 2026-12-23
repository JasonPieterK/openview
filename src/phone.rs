//! The compact layout for phones.

use super::*;
/// Narrower than this is laid out for a phone.
pub(super) fn compact(ctx: &egui::Context) -> bool {
    cfg!(target_os = "android") || std::env::var_os("OPENVIEW_PHONE").is_some() || ctx.content_rect().width() < 700.0
}

impl App {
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
                    if item(ui, "Home dashboard") {
                        self.home = true;
                        ui.close();
                    }
                    if item(ui, "Settings") {
                        self.settings = Some(0);
                        ui.close();
                    }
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
                    if item(ui, "Account") {
                        self.account_open = true;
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
