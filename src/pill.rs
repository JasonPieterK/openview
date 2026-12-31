//! A badge, and a font shrunk to fit its room.

use super::*;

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

/// `size`, made smaller when the text would be wider than `room`: an amount is never cut.
pub(super) fn fit(p: &egui::Painter, text: &str, font: egui::FontId, room: f32) -> egui::FontId {
    let wide = p.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x;
    egui::FontId::new(font.size * (room / wide.max(1.0)).min(1.0), font.family)
}
