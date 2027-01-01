//! The compact layout for phones.

use super::*;
/// Whether to lay out for a phone: a narrow screen, or a phone turned on its side.
/// A tablet or an unfolded phone has the room for the desktop layout.
pub(super) fn compact(ctx: &egui::Context) -> bool {
    std::env::var_os("OPENVIEW_PHONE").is_some() || kit::phone(ctx) || kit::finger() && kit::short(ctx)
}

impl App {
    /// One row of big buttons in place of the desktop's bars and side panels.
    pub(super) fn phone_bar(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let i = self.active;
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 44.0;
            let symbol = self.state.layout.panes[i].symbol.clone();
            let text = RichText::new(format!("      {}", short(&symbol.name))).font(bold(15.0));
            let res = ui.add(egui::Button::new(text).fill(pal.panel2).min_size(vec2(0.0, 44.0)));
            let res = named(res, &format!("Change symbol, now {}", symbol.name));
            let path = self.path_of(&symbol).to_string();
            self.marks.paint(ui.painter(), res.rect.left_center() + vec2(16.0, 0.0), &symbol, &path);
            if res.clicked() {
                self.picking = Some(Picking::Main);
                self.query.clear();
            }
            let tf = self.state.layout.panes[i].tf;
            let face = format!("{}  {}", openview::core::label(tf), icon::CARET_DOWN);
            if named(ui.add(egui::Button::new(face).min_size(vec2(44.0, 44.0))), &format!("Timeframe, now {}", openview::core::label(tf))).clicked() {
                self.tf_sheet = !self.tf_sheet;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let big = |glyph: &str| egui::Button::new(RichText::new(glyph).size(20.0)).min_size(vec2(44.0, 44.0));
                ui.spacing_mut().button_padding.x = 12.0;
                if named(ui.add(big(icon::LIST)), "Menu").clicked() {
                    self.menu_sheet = !self.menu_sheet;
                }
                if named(ui.add(big(icon::FUNCTION)).on_hover_text("Indicators"), "Indicators").clicked() {
                    self.indicators_open = true;
                }
                if kit::short(ui.ctx()) {
                    let waiting = self.state.alerts.iter().filter(|a| !a.fired).count();
                    self.alerts_menu(ui, waiting);
                    self.connection(ui, pal);
                }
            });
        });
    }

    /// The phone's menu and its timeframes, each a sheet from the bottom.
    pub(super) fn phone_sheets(&mut self, ctx: &egui::Context) {
        if !compact(ctx) {
            (self.menu_sheet, self.tf_sheet) = (false, false);
        }
        if let Some(t) = dialog_open(ctx, "menu-sheet", self.menu_sheet) {
            let (mut open, mut picked) = (true, false);
            dialog(ctx, "Menu", "menu-sheet", t, &mut open, |ui| picked = self.phone_menu(ui));
            self.menu_sheet &= open && !picked;
        }
        if let Some(t) = dialog_open(ctx, "tf-sheet", self.tf_sheet) {
            let (mut open, mut chosen) = (true, None);
            let i = self.active;
            let now = self.state.layout.panes[i].tf;
            dialog(ctx, "Timeframe", "tf-sheet", t, &mut open, |ui| chosen = self.timeframe_picker(ui, now));
            if let Some(k) = chosen {
                self.set_timeframe(i, k);
            }
            self.tf_sheet &= open && chosen.is_none();
        }
    }

    /// The menu's rows; true once one was picked.
    fn phone_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let i = self.active;
        let mut picked = false;
        let wide = ui.available_width();
        let mut item = |ui: &mut egui::Ui, text: String| {
            let hit = ui.add(egui::Button::new(text).min_size(vec2(wide, 48.0))).clicked();
            picked |= hit;
            hit
        };
        if item(ui, format!("{}  News", icon::NEWSPAPER)) {
            self.news_open = true;
        }
        if item(ui, format!("{}  Settings", icon::GEAR_SIX)) {
            self.settings = Some(crate::app::settings::HOME);
        }
        if item(ui, format!("{}  {}", icon::LOCK_SIMPLE, if self.guard.on() { "Unlock" } else { "Lock" })) {
            if self.guard.on() {
                self.ask_unlock();
            } else {
                self.press_lock(&ui.ctx().clone());
            }
        }
        if item(ui, format!("{}  Apply my daily setup", icon::MAGIC_WAND)) {
            self.state.apply_setup(i);
            self.views[i].dirty = true;
        }
        if item(ui, format!("{}  Colours", icon::PALETTE)) {
            self.colours_open = true;
        }
        if !cfg!(target_os = "android") && item(ui, format!("{}  Order ticket", icon::RECEIPT)) {
            self.trade.sheet = true;
        }
        if item(ui, format!("{}  {} indicator names", icon::TAG, if self.state.hide_tags { "Show" } else { "Hide" })) {
            self.state.hide_tags = !self.state.hide_tags;
        }
        if item(ui, format!("{}  MetaTrader account", icon::ARROWS_LEFT_RIGHT)) {
            self.switching.open = true;
        }
        let all = self.state.chart.trading.all_lines;
        if item(ui, format!("{}  Layered trades: {}", icon::STACK, if all { "all" } else { "average" })) {
            self.state.chart.trading.all_lines = !all;
        }
        picked
    }
}
