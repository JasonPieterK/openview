//! Movable parts: drag a grip, and the part snaps like a magnet to a side of the window.

use super::*;
use openview::state::Side;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Part {
    Top,
    Tools,
    Watch,
    Trade,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Part::Top => "Top bar",
            Part::Tools => "Drawing tools",
            Part::Watch => "Watchlist",
            Part::Trade => "Positions and history",
        }
    }
    /// Sides it fits, and how thick it is there.
    fn sides(self) -> &'static [(Side, f32)] {
        match self {
            Part::Top => &[(Side::Top, 44.0), (Side::Bottom, 44.0)],
            Part::Tools => &[(Side::Left, 46.0), (Side::Right, 46.0), (Side::Top, 40.0), (Side::Bottom, 40.0)],
            Part::Watch => &[(Side::Left, 250.0), (Side::Right, 250.0), (Side::Top, 160.0), (Side::Bottom, 160.0)],
            Part::Trade => &[(Side::Left, 400.0), (Side::Right, 400.0), (Side::Top, 190.0), (Side::Bottom, 190.0)],
        }
    }
}

/// A panel on `side`; its id names the side so each side keeps its own size.
pub(super) fn panel(name: &str, side: Side) -> egui::Panel {
    let id = egui::Id::unique((name, side as u8));
    match side {
        Side::Left => egui::Panel::left(id),
        Side::Right => egui::Panel::right(id),
        Side::Top => egui::Panel::top(id),
        Side::Bottom => egui::Panel::bottom(id),
    }
    .show_separator_line(false)
}

fn band(screen: Rect, side: Side, thick: f32) -> Rect {
    let mut r = screen;
    match side {
        Side::Left => r.max.x = r.min.x + thick,
        Side::Right => r.min.x = r.max.x - thick,
        Side::Top => r.max.y = r.min.y + thick,
        Side::Bottom => r.min.y = r.max.y - thick,
    }
    r
}

fn distance(screen: Rect, side: Side, p: egui::Pos2) -> f32 {
    match side {
        Side::Left => (p.x - screen.left()) / screen.width(),
        Side::Right => (screen.right() - p.x) / screen.width(),
        Side::Top => (p.y - screen.top()) / screen.height(),
        Side::Bottom => (screen.bottom() - p.y) / screen.height(),
    }
}

impl App {
    pub(super) fn grip(&mut self, ui: &mut egui::Ui, pal: Palette, part: Part) {
        let dots = egui::Label::new(RichText::new(icon::DOTS_SIX_VERTICAL).size(16.0).color(pal.mute.gamma_multiply(0.7))).selectable(false).sense(Sense::drag());
        let res = ui.add(dots).on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag to move");
        let res = named(res, &format!("Move {}", part.name()));
        if res.drag_started() {
            self.dragging = Some(part);
        }
    }

    /// While a part is being dragged: its landing place, morphing from side to side.
    pub(super) fn dock_drag(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(part) = self.dragging else { return };
        let screen = ctx.content_rect();
        let (pointer, held) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        let Some(pointer) = pointer else {
            self.dragging = None;
            return;
        };
        let Some(&(side, thick)) = part.sides().iter().min_by(|a, b| distance(screen, a.0, pointer).total_cmp(&distance(screen, b.0, pointer))) else { return };
        if !held {
            let d = &mut self.state.docks;
            match part {
                Part::Top => d.top = side,
                Part::Tools => d.tools = side,
                Part::Watch => d.watch = side,
                Part::Trade => d.trade = side,
            }
            self.dragging = None;
            ctx.data_mut(|d| d.remove::<f64>(egui::Id::unique(("drop", 0))));
            return;
        }
        let to = band(screen, side, thick).shrink(6.0);
        let glide = |k: u8, v: f32| motion::follow(ctx, egui::Id::unique(("drop", k)), v.into(), 20.0) as f32;
        let shown = Rect::from_min_max(pos2(glide(0, to.min.x), glide(1, to.min.y)), pos2(glide(2, to.max.x), glide(3, to.max.y)));
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drop-zone")));
        p.rect_filled(shown, 16.0, pal.accent.gamma_multiply(0.22));
        p.text(pointer + vec2(16.0, 14.0), Align2::LEFT_TOP, part.name(), bold(13.0), pal.ink);
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        ctx.request_repaint();
    }
}
