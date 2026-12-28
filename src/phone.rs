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
            let symbol = self.state.layout.panes[i].symbol.clone();
            if self.home {
                ui.label(RichText::new(format!("{}  Home", icon::HOUSE)).font(bold(16.0)));
            } else {
                let text = RichText::new(format!("      {}", short(&symbol.name))).font(bold(15.0));
                let res = ui.add(egui::Button::new(text).fill(pal.panel2).min_size(vec2(0.0, 40.0)));
                let res = named(res, &format!("Change symbol, now {}", symbol.name));
                let path = self.path_of(&symbol).to_string();
                self.marks.paint(ui.painter(), res.rect.left_center() + vec2(16.0, 0.0), &symbol, &path);
                if res.clicked() {
                    self.picking = Some(Picking::Main);
                    self.query.clear();
                }
            }
            let tf = self.state.layout.panes[i].tf;
            if !self.home {
                egui::ComboBox::from_id_salt("tf-phone").width(48.0).selected_text(TIMEFRAMES[tf].0).show_ui(ui, |ui| {
                    for (k, t) in TIMEFRAMES.iter().enumerate() {
                        if ui.selectable_label(tf == k, format!("{}  {}", icon::CLOCK, t.0)).clicked() {
                            self.state.layout.panes[i].tf = k;
                            self.views[i].reset();
                        }
                    }
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let big = |glyph: &str| egui::Button::new(RichText::new(glyph).size(20.0)).min_size(vec2(40.0, 40.0));
                let menu = ui.menu_button(RichText::new(icon::LIST).size(20.0), |ui| {
                    ui.set_min_width(220.0);
                    let item = |ui: &mut egui::Ui, text: &str| ui.add(egui::Button::new(text).min_size(vec2(210.0, 40.0))).clicked();
                    if item(ui, &format!("{}  {}", icon::HOUSE, if self.home { "Back to chart" } else { "Home dashboard" })) {
                        self.home = !self.home;
                        ui.close();
                    }
                    if item(ui, &format!("{}  {}", icon::NEWSPAPER, "News")) {
                        self.news_open = true;
                        ui.close();
                    }
                    if item(ui, &format!("{}  {}", icon::GEAR_SIX, "Settings")) {
                        self.settings = Some(crate::app::settings::HOME);
                        ui.close();
                    }
                    if item(ui, &format!("{}  {}", icon::MAGIC_WAND, "Apply my daily setup")) {
                        self.state.apply_setup(i);
                        self.views[i].dirty = true;
                        ui.close();
                    }
                    if item(ui, &format!("{}  {}", icon::STACK, "Structure and zones")) {
                        self.smc_open = true;
                        ui.close();
                    }
                    if item(ui, &format!("{}  {}", icon::SIGNPOST, "Buy and sell signals")) {
                        self.signals_open = true;
                        ui.close();
                    }
                    if item(ui, &format!("{}  {}", icon::PALETTE, "Colours")) {
                        self.colours_open = true;
                        ui.close();
                    }
                    if item(ui, &if self.state.dark { format!("{}  Light mode", icon::SUN) } else { format!("{}  Dark mode", icon::MOON) }) {
                        self.state.dark = !self.state.dark;
                        ui.close();
                    }
                    let shown = |hidden: bool| if hidden { "Show" } else { "Hide" };
                    if item(ui, &format!("{}  {} indicator names", icon::TAG, shown(self.state.hide_tags))) {
                        self.state.hide_tags = !self.state.hide_tags;
                        ui.close();
                    }
                    if item(ui, &format!("{}  {} buy and sell", icon::ARROWS_DOWN_UP, shown(self.state.hide_ticket))) {
                        self.state.hide_ticket = !self.state.hide_ticket;
                        ui.close();
                    }
                    if item(ui, &format!("{}  {}", icon::USER_CIRCLE, "Account")) {
                        self.account_open = true;
                        ui.close();
                    }
                });
                named(menu.response, "Menu");
                if !self.home && named(ui.add(big(icon::FUNCTION)).on_hover_text("Indicators"), "Indicators").clicked() {
                    self.indicators_open = true;
                }
            });
        });
    }
}
