//! All movement eases out and can be interrupted: each frame heads for the newest target.

use eframe::egui::{self, emath::easing, epaint::ClippedShape, Id, LayerId, Order};
use std::collections::HashMap;
use std::time::Instant;

/// Seconds for dialogs and fades.
pub const TIME: f32 = 0.24;

/// Smoothly follow `target`; the first call starts on it.
pub fn follow(ctx: &egui::Context, id: Id, target: f64, rate: f32) -> f64 {
    let still = ctx.global_style().animation_time <= 0.0;
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    let prev = ctx.data(|d| d.get_temp::<f64>(id)).filter(|p| p.is_finite());
    let next = match prev {
        Some(p) if !still => {
            let n = p + (target - p) * f64::from(1.0 - (-rate * dt).exp());
            if (target - n).abs() <= target.abs().max(1.0) * 1e-5 {
                target
            } else {
                ctx.request_repaint();
                n
            }
        }
        _ => target,
    };
    ctx.data_mut(|d| d.insert_temp(id, next));
    next
}

/// 0 to 1 while `on`, back to 0 when it ends.
pub fn presence(ctx: &egui::Context, id: Id, on: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, on, TIME.min(ctx.global_style().animation_time * 1.1), easing::cubic_out)
}

/// Eased progress of something that started `age` seconds ago.
pub fn entered(ctx: &egui::Context, age: f32, seconds: f32) -> f32 {
    if ctx.global_style().animation_time <= 0.0 || age >= seconds {
        return 1.0;
    }
    ctx.request_repaint();
    easing::cubic_out(age / seconds)
}

/// Overshoots a little before it settles: for things that pop into view.
pub fn pop(t: f32) -> f32 {
    easing::back_out(t)
}

/// egui removes menus and replaced content at once. This keeps the last picture of
/// each and fades it away.
#[derive(Default)]
pub struct Ghosts {
    popups: HashMap<Id, Vec<ClippedShape>>,
    /// Per chart cell: what it showed, and a fingerprint of it.
    cells: HashMap<usize, (u64, Vec<ClippedShape>)>,
    fading: Vec<(Vec<ClippedShape>, Instant, bool)>,
}

impl Ghosts {
    fn leave(&mut self, shapes: Vec<ClippedShape>, sinks: bool) {
        if !shapes.is_empty() {
            self.fading.push((shapes, Instant::now(), sinks));
        }
    }

    /// Remember a cell's picture; a new fingerprint sends the old picture away.
    pub fn cell(&mut self, index: usize, print: u64, shapes: Vec<ClippedShape>) {
        if let Some((old, before)) = self.cells.insert(index, (print, shapes)) {
            if old != print {
                self.leave(before, false);
            }
        }
    }

    /// Cells from `count` on are no longer on screen.
    pub fn keep_cells(&mut self, count: usize) {
        let gone: Vec<usize> = self.cells.keys().copied().filter(|&i| i >= count).collect();
        for i in gone {
            if let Some((_, shapes)) = self.cells.remove(&i) {
                self.leave(shapes, false);
            }
        }
    }

    /// Draw fading chart pictures; call after the cells are painted.
    pub fn paint_cells(&self, painter: &egui::Painter) {
        self.paint(painter, false);
    }

    fn paint(&self, painter: &egui::Painter, popups: bool) {
        for (shapes, since, _) in self.fading.iter().filter(|f| f.2 == popups) {
            let gone = entered(painter.ctx(), since.elapsed().as_secs_f32(), TIME);
            for s in shapes {
                let mut p = painter.with_clip_rect(s.clip_rect);
                p.set_opacity(1.0 - gone);
                let mut shape = s.shape.clone();
                if popups {
                    shape.translate(egui::vec2(0.0, -8.0 * gone));
                }
                p.add(shape);
            }
        }
    }

    /// Call once at the end of the frame: menus, lists and tooltips that just closed fade out.
    pub fn popups(&mut self, ctx: &egui::Context) {
        let top = LayerId::new(Order::Tooltip, Id::unique("ghosts"));
        let layers: Vec<LayerId> = ctx.memory(|m| m.layer_ids().filter(|l| matches!(l.order, Order::Foreground | Order::Tooltip) && *l != top).collect());
        let mut now = HashMap::new();
        for layer in layers {
            let shapes: Vec<ClippedShape> = ctx.graphics(|g| g.get(layer).map(|l| l.all_entries().cloned().collect()).unwrap_or_default());
            if !shapes.is_empty() {
                now.insert(layer.id, shapes);
            }
        }
        for (id, shapes) in std::mem::replace(&mut self.popups, now) {
            if !self.popups.contains_key(&id) {
                self.leave(shapes, true);
            }
        }
        if ctx.global_style().animation_time <= 0.0 {
            self.fading.clear();
        }
        self.fading.retain(|f| f.1.elapsed().as_secs_f32() < TIME);
        self.paint(&ctx.layer_painter(top), true);
        if !self.fading.is_empty() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_or_removed_cells_fade() {
        let picture = || vec![ClippedShape { clip_rect: egui::Rect::EVERYTHING, shape: egui::Shape::Noop, transform_after_tessellation: egui::emath::TSTransform::IDENTITY }];
        let mut g = Ghosts::default();
        g.cell(0, 1, picture());
        g.cell(0, 1, picture());
        assert_eq!(g.fading.len(), 0);
        g.cell(0, 2, picture());
        g.cell(1, 7, picture());
        g.keep_cells(1);
        assert_eq!(g.fading.len(), 2);
    }
}

/// The mark behind the chosen one of a row or column: it stretches towards the new
/// choice, leading edge first, and gathers itself up there. `slot` was reserved with
/// `Shape::Noop` before the choices were drawn, so the mark lies under them.
pub fn pill(ui: &egui::Ui, id: &str, slot: egui::layers::ShapeIdx, chosen: Option<egui::Rect>, color: egui::Color32) {
    let Some(to) = chosen else { return };
    let ctx = ui.ctx();
    let edge = |k: u8, v: f32, leading: bool| follow(ctx, Id::unique((id, k)), v.into(), if leading { 30.0 } else { 13.0 }) as f32;
    let was = ctx.data(|d| d.get_temp::<egui::Rect>(Id::unique((id, "was")))).unwrap_or(to);
    let (right, down) = (to.center().x >= was.center().x, to.center().y >= was.center().y);
    let now = egui::Rect::from_min_max(
        egui::pos2(edge(0, to.min.x, !right), edge(1, to.min.y, !down)),
        egui::pos2(edge(2, to.max.x, right), edge(3, to.max.y, down)),
    );
    ctx.data_mut(|d| d.insert_temp(Id::unique((id, "was")), now));
    ui.painter().set(slot, egui::epaint::RectShape::filled(now, 9.0, color));
}
