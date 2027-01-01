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

/// How many currencies stand side by side: one in a card, three or four across a wide box.
fn columns(wide: f32) -> usize {
    if wide >= 820.0 {
        4
    } else if wide >= 600.0 {
        3
    } else {
        1
    }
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
    let across = columns(ui.available_width());
    egui::ScrollArea::vertical().id_salt(salt).max_height(high).auto_shrink([false, true]).show_rows(ui, row, shown.len().div_ceil(across), |ui, seen| {
        for line in seen {
            let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::hover());
            let gap = ui.spacing().item_spacing.x;
            let cell = (whole.width() - gap * (across - 1) as f32) / across as f32;
            for (k, &(code, name)) in shown.iter().skip(line * across).take(across).enumerate() {
                let picked = chosen == code;
                let rect = Rect::from_min_size(whole.min + vec2(k as f32 * (cell + gap), 0.0), vec2(cell, row));
                let res = ui.interact(rect, ui.scope_id().with((salt, code)), Sense::click());
                let marked = crate::motion::presence(ui.ctx(), res.id.with("picked"), picked);
                let lit = (0.5 * crate::motion::hover(&res)).max(marked);
                if lit > 0.0 {
                    ui.painter().rect_filled(rect, 6.0, ui.visuals().widgets.hovered.bg_fill.gamma_multiply(lit));
                }
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
                inner.set_clip_rect(ui.clip_rect().intersect(rect));
                if code.is_empty() {
                    inner.allocate_exact_size(vec2(24.0, 18.0), Sense::hover());
                } else {
                    flag(&mut inner, code);
                    inner.add(egui::Label::new(RichText::new(code).font(mono(12.0))).selectable(false));
                }
                // The tick keeps its place at the end, so a long name is cut before it.
                inner.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if picked {
                        ui.label(icon::CHECK);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(name).selectable(false).truncate()));
                });
                if res.clicked() && !picked {
                    *chosen = code.to_string();
                    changed = true;
                }
            }
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_wide_box_lists_currencies_in_three_or_four_columns() {
        assert_eq!([320.0, 604.0, 840.0].map(super::columns), [1, 3, 4]);
    }
}
