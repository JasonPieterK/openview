//! Currency flags, and the searchable list the currency is picked from.

use super::*;

#[path = "../assets/flags/mod.rs"]
mod art;

/// A small flag, or the currency's first letters where it has none.
pub(super) fn flag(ui: &mut egui::Ui, code: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 18.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let found = openview::convert::country(code).and_then(|c| art::FLAGS.iter().find(|f| f.0 == c));
    let Some((country, bytes)) = found else {
        let mute = ui.visuals().weak_text_color();
        ui.painter().rect_stroke(rect.shrink(1.0), 3.0, Stroke::new(1.0, mute), egui::StrokeKind::Inside);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, &code[..2.min(code.len())], mono(9.0), mute);
        return;
    };
    let id = egui::Id::unique(("flag", *country));
    let texture = ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let image = egui::ColorImage::from_rgba_unmultiplied([32, 24], *bytes);
        let made = ui.ctx().load_texture(*country, image, egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|d| d.insert_temp(id, made.clone()));
        made
    });
    ui.painter().image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// Every currency, found by code or name. `chosen` empty is "none". True when it changed.
pub(super) fn currency_list(ui: &mut egui::Ui, salt: &str, chosen: &mut String, high: f32) -> bool {
    let id = egui::Id::unique((salt, "currency-search"));
    let mut query = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    ui.add(egui::TextEdit::singleline(&mut query).hint_text(format!("{}  Search currency or code", icon::MAGNIFYING_GLASS)).margin(8).desired_width(f32::INFINITY));
    ui.data_mut(|d| d.insert_temp(id, query.clone()));
    let wanted = query.trim().to_lowercase();
    let fits = |c: &(&str, &str)| wanted.is_empty() || c.0.to_lowercase().contains(&wanted) || c.1.to_lowercase().contains(&wanted);
    // The computer's own currency stands first.
    let local = openview::convert::local();
    let mine = openview::convert::CURRENCIES.iter().copied().filter(|c| Some(c.0) == local);
    let rest = openview::convert::CURRENCIES.iter().copied().filter(|c| Some(c.0) != local);
    let shown: Vec<(&str, &str)> = mine.filter(fits).chain(std::iter::once(("", "Only the broker's currency")).filter(|c| wanted.is_empty() || c.1.to_lowercase().contains(&wanted))).chain(rest.filter(fits)).collect();
    if shown.is_empty() {
        ui.label(RichText::new("No currency by that name.").color(ui.visuals().weak_text_color()));
    }
    let mut changed = false;
    let row = if kit::finger() { 40.0 } else { 28.0 };
    egui::ScrollArea::vertical().id_salt(salt).max_height(high).auto_shrink([false, true]).show_rows(ui, row, shown.len(), |ui, seen| {
        for &(code, name) in &shown[seen] {
            let picked = chosen == code;
            let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
            if picked || res.hovered() {
                ui.painter().rect_filled(rect, 6.0, ui.visuals().widgets.hovered.bg_fill.gamma_multiply(if picked { 1.0 } else { 0.5 }));
            }
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
            if code.is_empty() {
                inner.allocate_exact_size(vec2(24.0, 18.0), Sense::hover());
            } else {
                flag(&mut inner, code);
                inner.add(egui::Label::new(RichText::new(code).font(mono(12.0))).selectable(false));
            }
            inner.add(egui::Label::new(name).selectable(false).truncate());
            if picked {
                inner.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(icon::CHECK));
            }
            if res.clicked() && !picked {
                *chosen = code.to_string();
                changed = true;
            }
        }
    });
    changed
}
