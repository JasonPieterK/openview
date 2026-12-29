//! The cards: each part of the window has its own place in `openview::tiles`. Drag the
//! dots and a card snaps beside another or along an edge; the rest slide out of the way.

use super::*;
use openview::state::Side;
use openview::tiles::{At, Card, Node, Seam, Spot, CARDS};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Part {
    /// The top bar stays a full strip and moves between the top and the bottom.
    Top,
    Card(Card),
}

fn name(part: Part) -> &'static str {
    match part {
        Part::Top => "Top bar",
        Part::Card(Card::Chart(_)) => "Chart",
        Part::Card(Card::Watch) => "Watchlist",
        Part::Card(Card::News) => "News",
        Part::Card(Card::Indicators) => "Indicators",
        Part::Card(Card::Trade) => "Positions and history",
        Part::Card(Card::Tools) => "Drawing tools",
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

fn area_of(r: Rect) -> [f32; 4] {
    [r.min.x, r.min.y, r.max.x, r.max.y]
}

fn rect_of(a: [f32; 4]) -> Rect {
    Rect::from_min_max(pos2(a[0], a[1]), pos2(a[2], a[3]))
}

/// The side of `r` nearest to `p`, and how far in that is as a share of the card.
fn nearest(r: Rect, p: egui::Pos2) -> (Side, f32) {
    let (x, y) = ((p.x - r.left()) / r.width().max(1.0), (p.y - r.top()) / r.height().max(1.0));
    [(Side::Left, x), (Side::Right, 1.0 - x), (Side::Top, y), (Side::Bottom, 1.0 - y)].into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((Side::Left, x))
}

/// Near an edge of the window a card takes the whole side; near an edge of a card it
/// takes that half; in the middle it becomes a tab, or trades places with a chart.
fn aim(tree: &Node, card: Card, all: Rect, spots: &[Spot], p: egui::Pos2) -> Option<Node> {
    let mut next = tree.clone();
    let edges = [(Side::Left, p.x - all.left()), (Side::Right, all.right() - p.x), (Side::Top, p.y - all.top()), (Side::Bottom, all.bottom() - p.y)];
    let moved = match edges.into_iter().find(|e| e.1 < 16.0) {
        Some((side, _)) => next.drop_edge(card, side),
        None => {
            let spot = spots.iter().find(|s| rect_of(s.area).contains(p))?;
            let (side, deep) = nearest(rect_of(spot.area), p);
            next.drop_on(card, spot.on, if deep < 0.3 { At::Side(side) } else { At::Middle })
        }
    };
    moved.then_some(next)
}

impl App {
    pub(super) fn grip(&mut self, ui: &mut egui::Ui, pal: Palette, part: Part) {
        let dots = egui::Label::new(RichText::new(icon::DOTS_SIX_VERTICAL).size(16.0).color(pal.mute.gamma_multiply(0.7))).selectable(false).sense(Sense::drag());
        let res = if kit::finger() { ui.add_sized([28.0, 44.0], dots) } else { ui.add(dots) };
        let res = res.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag to move");
        let res = named(res, &format!("Move {}", name(part)));
        if res.drag_started() {
            self.dragging = Some(part);
        }
    }

    fn card_shown(&self, card: Card) -> bool {
        match card {
            // The dashboard takes the first chart's place.
            Card::Chart(i) if self.home => i == 0,
            Card::Chart(i) => usize::from(i) < self.state.layout.count,
            Card::Tools => !self.home,
            Card::Trade => self.trade.prefs.panel && !cfg!(target_os = "android"),
            // Hiding the watchlist hides what is tabbed with it.
            _ => self.state.show_watch || !self.state.tiles.as_ref().is_some_and(|t| t.group_of(Card::Watch).contains(&card)),
        }
    }

    /// How far each card is shown, so that one coming or going slides the others.
    fn openness(&self, ctx: &egui::Context) -> impl Fn(Card) -> f32 {
        let all: Vec<(Card, f32)> = CARDS
            .into_iter()
            .map(|card| {
                let on = self.card_shown(card);
                let t = motion::presence(ctx, egui::Id::unique(("card", format!("{card:?}"))), on);
                // A chart's number must be one the data has, so a hidden one goes at once.
                let t = if !on && matches!(card, Card::Chart(_)) { 0.0 } else { t };
                // A card just let go grows into its new place.
                let grow = self.dropped.filter(|d| d.0 == card).map_or(1.0, |d| motion::entered(ctx, d.1.elapsed().as_secs_f32(), motion::TIME).max(0.02));
                (card, t * grow)
            })
            .collect();
        move |card| all.iter().find(|c| c.0 == card).map_or(0.0, |c| c.1)
    }

    /// Everything between the top and status bars, laid out card by card.
    pub(super) fn cards(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let all = ui.available_rect_before_wrap();
        ui.allocate_rect(all, Sense::hover());
        let open = self.openness(ui.ctx());
        let (spots, seams) = self.state.tiles().solve(area_of(all), &open);
        ui.painter().rect_filled(all, 0.0, pal.line);
        let mut charts = Vec::new();
        for spot in &spots {
            let rect = rect_of(spot.area);
            ui.painter().rect_filled(rect, 0.0, pal.panel);
            if let Card::Chart(i) = spot.on {
                charts.push((usize::from(i), rect));
                continue;
            }
            // Nothing a card draws leaves its own place.
            let margin = if spot.on == Card::Tools { 4.0 } else { 6.0 };
            let mut card = ui.new_child(egui::UiBuilder::new().id_salt(("card-ui", format!("{:?}", spot.on))).max_rect(rect.shrink(margin)));
            card.set_clip_rect(rect.intersect(ui.clip_rect()));
            self.card(&mut card, pal, spot);
        }
        charts.sort_by_key(|c| c.0);
        // The dashboard fades in from a visible start, so no frame is blank.
        let t = motion::presence(ui.ctx(), egui::Id::unique("home-t"), self.home);
        if self.home {
            if let Some(&(_, rect)) = charts.first() {
                let mut page = ui.new_child(egui::UiBuilder::new().id_salt("home-card").max_rect(rect));
                page.set_clip_rect(rect.intersect(ui.clip_rect()));
                page.set_opacity(0.6 + 0.4 * t);
                egui::Frame::new().inner_margin(16).show(&mut page, |ui| self.home_page(ui, pal));
            }
        } else {
            let mut body = ui.new_child(egui::UiBuilder::new().id_salt("charts").max_rect(all));
            body.set_opacity(1.0 - 0.4 * t);
            self.charts(&mut body, pal, &charts);
            for &(i, rect) in &charts {
                self.chart_grip(&mut body, pal, i, rect);
            }
        }
        self.seam_drag(ui, pal, &seams);
        self.card_drag(ui.ctx(), pal, all, &spots, &open);
    }

    /// A small handle at a chart's left edge; the chart itself takes all other drags.
    fn chart_grip(&mut self, ui: &mut egui::Ui, pal: Palette, i: usize, rect: Rect) {
        let at = Rect::from_min_size(rect.min + vec2(0.0, 8.0), if kit::finger() { vec2(22.0, 32.0) } else { vec2(11.0, 16.0) });
        let res = ui.interact(at, egui::Id::unique(("chart-grip", i)), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag to move");
        let res = named(res, "Move chart");
        let ink = if res.hovered() { pal.ink } else { pal.mute.gamma_multiply(0.6) };
        ui.painter().text(at.center(), Align2::CENTER_CENTER, icon::DOTS_SIX_VERTICAL, egui::FontId::proportional(14.0), ink);
        if res.drag_started() {
            self.dragging = Some(Part::Card(Card::Chart(i as u8)));
        }
    }

    /// One card that is not a chart, with its tabs when it shares its place.
    fn card(&mut self, ui: &mut egui::Ui, pal: Palette, spot: &Spot) {
        match spot.on {
            Card::Chart(_) => {}
            Card::Tools => self.tool_bar(ui, pal),
            Card::Trade => {
                if spot.cards.len() > 1 {
                    self.card_header(ui, pal, spot);
                }
                egui::ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| self.trade_panel(ui, pal));
            }
            Card::Watch => {
                self.card_header(ui, pal, spot);
                self.watchlist(ui, pal);
            }
            Card::News => {
                self.card_header(ui, pal, spot);
                self.news_list(ui, pal);
            }
            Card::Indicators => {
                self.card_header(ui, pal, spot);
                self.indicator_card(ui, pal);
            }
        }
    }

    fn card_header(&mut self, ui: &mut egui::Ui, pal: Palette, spot: &Spot) {
        let buttons = spot.on == Card::Watch;
        let mut room = true;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            self.grip(ui, pal, Part::Card(spot.on));
            if spot.cards.len() > 1 {
                let short = |c: Card| match c {
                    Card::Watch => "Watch",
                    Card::News => "News",
                    Card::Indicators => icon::FUNCTION,
                    Card::Trade => icon::BRIEFCASE,
                    _ => "",
                };
                let mut on = spot.on;
                let choices: Vec<(Card, &str)> = spot.cards.iter().map(|&c| (c, short(c))).collect();
                if kit::seg(ui, &mut on, &choices) {
                    self.state.tiles().front(on);
                }
            } else {
                ui.label(RichText::new(name(Part::Card(spot.on))).font(bold(13.0)));
            }
            room = ui.available_width() >= 66.0;
            if buttons && room {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.watch_buttons(ui, pal));
            }
        });
        // A narrow card puts them on a line of their own rather than over the tabs.
        if buttons && !room {
            ui.horizontal(|ui| self.watch_buttons(ui, pal));
        }
    }

    /// The handles between cards. A drag clicks into line with the other handles.
    fn seam_drag(&mut self, ui: &mut egui::Ui, pal: Palette, seams: &[Seam]) {
        for seam in seams {
            let line = rect_of(seam.area);
            let axis = usize::from(seam.down);
            let grab = if seam.down { line.expand2(vec2(0.0, 2.0)) } else { line.expand2(vec2(2.0, 0.0)) };
            let id = egui::Id::unique(("seam", &seam.path, seam.kids));
            let cursor = if seam.down { egui::CursorIcon::ResizeVertical } else { egui::CursorIcon::ResizeHorizontal };
            let res = ui.interact(grab, id, Sense::drag()).on_hover_cursor(cursor);
            if res.hovered() || res.dragged() {
                ui.painter().rect_filled(line, 0.0, pal.accent);
            }
            if !res.dragged() {
                continue;
            }
            ui.ctx().set_cursor_icon(cursor);
            let Some(p) = ui.input(|i| i.pointer.interact_pos()) else { continue };
            let here = (seam.area[axis] + seam.area[axis + 2]) / 2.0;
            let pointer = if seam.down { p.y } else { p.x };
            let to = seams
                .iter()
                .filter(|o| o.down == seam.down && o.path != seam.path)
                .map(|o| (o.area[axis] + o.area[axis + 2]) / 2.0)
                .find(|c| (c - pointer).abs() <= 10.0)
                .unwrap_or(pointer);
            if (to - here).abs() >= 0.5 {
                self.state.tiles().resize(seam, to - here);
                ui.ctx().request_repaint();
            }
        }
    }

    /// While a card is dragged: its landing place, morphing from one to the next.
    fn card_drag(&mut self, ctx: &egui::Context, pal: Palette, all: Rect, spots: &[Spot], open: &dyn Fn(Card) -> f32) {
        let Some(Part::Card(card)) = self.dragging else { return };
        let (pointer, held) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        let Some(pointer) = pointer else {
            self.dragging = None;
            return;
        };
        let next = aim(self.state.tiles(), card, all, spots, pointer);
        if !held {
            if let Some(next) = next {
                self.state.tiles = Some(next);
                self.dropped = Some((card, Instant::now()));
            }
            self.dragging = None;
            forget_landing(ctx);
            return;
        }
        // Shown where it would really land, by laying out the arrangement it would make.
        let to = next.and_then(|t| t.solve(area_of(all), open).0.into_iter().find(|s| s.cards.contains(&card))).map(|s| rect_of(s.area));
        match to {
            Some(to) => landing(ctx, pal, to),
            None => forget_landing(ctx),
        }
        carry(ctx, pal, pointer, name(Part::Card(card)));
    }

    /// The top bar being dragged between the top and the bottom.
    pub(super) fn dock_drag(&mut self, ctx: &egui::Context, pal: Palette) {
        if self.dragging != Some(Part::Top) {
            return;
        }
        let screen = ctx.content_rect();
        let (pointer, held) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        let Some(pointer) = pointer else {
            self.dragging = None;
            return;
        };
        let side = if pointer.y < screen.center().y { Side::Top } else { Side::Bottom };
        if !held {
            self.state.docks.top = side;
            self.dragging = None;
            forget_landing(ctx);
            return;
        }
        let mut to = screen;
        if side == Side::Top {
            to.max.y = to.min.y + 44.0;
        } else {
            to.min.y = to.max.y - 44.0;
        }
        landing(ctx, pal, to.shrink(6.0));
        carry(ctx, pal, pointer, name(Part::Top));
    }
}

/// The highlight where the dragged part would go; each edge glides to the next place.
fn landing(ctx: &egui::Context, pal: Palette, to: Rect) {
    let glide = |k: u8, v: f32| motion::follow(ctx, egui::Id::unique(("drop", k)), v.into(), 20.0) as f32;
    let shown = Rect::from_min_max(pos2(glide(0, to.min.x), glide(1, to.min.y)), pos2(glide(2, to.max.x), glide(3, to.max.y)));
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drop-zone")));
    p.rect_filled(shown, 16.0, pal.accent.gamma_multiply(0.22));
}

/// The next highlight starts where it belongs, not where the last one was.
fn forget_landing(ctx: &egui::Context) {
    ctx.data_mut(|d| (0..4u8).for_each(|k| d.remove::<f64>(egui::Id::unique(("drop", k)))));
}

fn carry(ctx: &egui::Context, pal: Palette, pointer: egui::Pos2, name: &str) {
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drop-name")));
    p.text(pointer + vec2(16.0, 14.0), Align2::LEFT_TOP, name, bold(13.0), pal.ink);
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    ctx.request_repaint();
}
