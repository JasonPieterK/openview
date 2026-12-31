//! The cards around the charts: drawing tools at the left, the watchlist at the right,
//! positions along the bottom. Each folds to a strip, closes, and opens again from the
//! top bar. `openview::tiles` works out the sizes.

use super::*;
use openview::tiles::{Card, Seam, CARDS};

fn area_of(r: Rect) -> [f32; 4] {
    [r.min.x, r.min.y, r.max.x, r.max.y]
}

fn rect_of(a: [f32; 4]) -> Rect {
    Rect::from_min_max(pos2(a[0], a[1]), pos2(a[2], a[3]))
}

/// A small button of a card's own: fold or close.
fn head_button(ui: &mut egui::Ui, pal: Palette, size: egui::Vec2, glyph: &str, tip: &str) -> bool {
    let b = egui::Button::new(RichText::new(glyph).size(13.0).color(pal.mute)).frame_when_inactive(false).min_size(size);
    named(ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(2.0, 2.0);
        ui.add(b)
    }).inner.on_hover_text(tip), tip).clicked()
}

fn head_size() -> egui::Vec2 {
    if kit::finger() { vec2(44.0, 44.0) } else { vec2(24.0, 24.0) }
}

impl App {
    fn card_shown(&self, card: Card) -> bool {
        match card {
            // The dashboard takes the first chart's place.
            Card::Chart(i) if self.home => i == 0,
            Card::Chart(i) => usize::from(i) < self.state.layout.count,
            Card::Tools => self.state.show_tools && !self.home,
            // The dashboard has its own open trades, so these two stay with the chart.
            Card::Trade => self.trade.prefs.panel && !self.home && !cfg!(target_os = "android"),
            Card::Watch => self.state.show_watch && !self.home,
            Card::Order => self.trade.prefs.order && self.trade.prefs.seen && !self.home && !cfg!(target_os = "android"),
            Card::News | Card::Indicators => false,
        }
    }

    fn folded(&mut self, card: Card) -> Option<&mut bool> {
        match card {
            Card::Tools => Some(&mut self.state.folded.tools),
            Card::Watch => Some(&mut self.state.folded.watch),
            Card::Trade => Some(&mut self.state.folded.trade),
            Card::Order => Some(&mut self.state.folded.order),
            _ => None,
        }
    }

    fn close_card(&mut self, card: Card, shown: bool) {
        match card {
            Card::Tools => {
                self.state.show_tools = shown;
                // No tool stays picked with its button out of sight.
                self.tool = None;
                self.pending.clear();
            }
            Card::Watch => self.state.show_watch = shown,
            Card::Trade => self.trade.prefs.panel = shown,
            Card::Order => (self.trade.prefs.order, self.trade.prefs.seen) = (shown, true),
            _ => {}
        }
    }

    /// Open a closed or folded card, or close an open one.
    pub(super) fn flip(&mut self, card: Card) {
        let folded = self.folded(card).is_some_and(std::mem::take);
        let shown = self.card_shown(card);
        self.close_card(card, folded || !shown);
    }

    /// The top bar's button for a card, or its row in the "more" menu.
    pub(super) fn panel_button(&mut self, ui: &mut egui::Ui, pal: Palette, card: Card, menu: bool) {
        let (glyph, name) = match card {
            Card::Watch => (icon::SIDEBAR_SIMPLE, "Watchlist"),
            Card::Trade => (icon::BRIEFCASE, "Positions and history"),
            Card::Order => (icon::RECEIPT, "Order ticket"),
            _ => (icon::PENCIL_RULER, "Drawing tools"),
        };
        if matches!(card, Card::Trade | Card::Order) && cfg!(target_os = "android") {
            return;
        }
        let on = self.card_shown(card);
        let hit = if menu {
            ui.button(format!("{glyph}  {} {}", if on { "Hide" } else { "Show" }, name.to_lowercase())).clicked()
        } else {
            let color = pal.mute.gamma_multiply(0.7).lerp_to_gamma(pal.ink, motion::lit(ui, on));
            let b = egui::Button::new(RichText::new(glyph).size(18.0).color(color)).min_size(if kit::finger() { vec2(44.0, 44.0) } else { vec2(30.0, 28.0) });
            named(ui.add(b).on_hover_text(format!("{}: {}", name, if on { "press to close" } else { "press to open" })), name).clicked()
        };
        if hit {
            self.flip(card);
        }
    }

    /// Fold (or unfold) and close, from left to right.
    pub(super) fn head_buttons(&mut self, ui: &mut egui::Ui, pal: Palette, card: Card) {
        self.fold_button(ui, pal, card, head_size());
        if head_button(ui, pal, head_size(), icon::X, "Close. Its button in the top bar opens it again") {
            self.close_card(card, false);
        }
    }

    /// The same two where a line is laid out from its right end.
    pub(super) fn head_buttons_back(&mut self, ui: &mut egui::Ui, pal: Palette, card: Card) {
        if head_button(ui, pal, head_size(), icon::X, "Close. Its button in the top bar opens it again") {
            self.close_card(card, false);
        }
        self.fold_button(ui, pal, card, head_size());
    }

    fn fold_button(&mut self, ui: &mut egui::Ui, pal: Palette, card: Card, size: egui::Vec2) {
        let Some(folded) = self.folded(card) else { return };
        let (away, back) = match card {
            Card::Tools => (icon::CARET_DOUBLE_LEFT, icon::CARET_DOUBLE_RIGHT),
            Card::Watch | Card::Order => (icon::CARET_DOUBLE_RIGHT, icon::CARET_DOUBLE_LEFT),
            _ => (icon::CARET_DOWN, icon::CARET_UP),
        };
        let (glyph, tip) = if *folded { (back, "Unfold") } else { (away, "Fold to a strip") };
        *folded ^= head_button(ui, pal, size, glyph, tip);
    }

    /// The drawing tools' own fold and close buttons, at the start of the strip.
    pub(super) fn tools_head(&mut self, ui: &mut egui::Ui, pal: Palette, flat: bool) {
        if flat || kit::finger() {
            return self.head_buttons(ui, pal, Card::Tools);
        }
        let size = vec2(17.0, 20.0);
        ui.allocate_ui(vec2(36.0, 20.0), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                self.fold_button(ui, pal, Card::Tools, size);
                if head_button(ui, pal, size, icon::X, "Close. Its button in the top bar opens it again") {
                    self.close_card(Card::Tools, false);
                }
            });
        });
    }

    /// How far each card is shown, so that one coming or going slides the others.
    fn openness(&self, ctx: &egui::Context) -> impl Fn(Card) -> f32 {
        let all = CARDS.map(|card| {
            let on = self.card_shown(card);
            let t = motion::presence(ctx, egui::Id::unique(("card", format!("{card:?}"))), on);
            // A chart's number must be one the data has, so a hidden one goes at once.
            (card, if !on && matches!(card, Card::Chart(_)) { 0.0 } else { t })
        });
        move |card| all.iter().find(|c| c.0 == card).map_or(0.0, |c| c.1)
    }

    /// Everything between the top and status bars, laid out card by card.
    pub(super) fn cards(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let all = ui.available_rect_before_wrap();
        ui.allocate_rect(all, Sense::hover());
        kit::set_free(ui.ctx(), all);
        let open = self.openness(ui.ctx());
        let folded = self.state.folded;
        // Standing, then lying flat. Thicker for a finger.
        let finger = kit::finger();
        let ends = move |card, shut: bool| match card {
            Card::Tools if shut => Some(if finger { [44.0; 2] } else { [20.0; 2] }),
            Card::Tools => Some(if finger { [56.0, 52.0] } else { [46.0, 40.0] }),
            Card::Watch if shut => Some([if finger { 56.0 } else { 40.0 }; 2]),
            Card::Order if shut => Some([if finger { 56.0 } else { 40.0 }; 2]),
            Card::Order => Some([if finger { 320.0 } else { 276.0 }; 2]),
            Card::Trade if shut => Some([if finger { 56.0 } else { 36.0 }; 2]),
            _ => None,
        };
        let shut = move |card| match card {
            Card::Tools => folded.tools,
            Card::Watch => folded.watch,
            Card::Trade => folded.trade,
            Card::Order => folded.order,
            _ => false,
        };
        // How far each is folded, and so how thick it is on the way: between its strip and
        // the size it has unfolded.
        let folds = CARDS.map(|c| (c, motion::presence(ui.ctx(), egui::Id::unique(("fold", format!("{c:?}").as_str())), shut(c))));
        let fold = move |card| folds.iter().find(|f| f.0 == card).map_or(0.0, |f| f.1);
        let going = move |card| fold(card) > 0.0 && fold(card) < 1.0;
        let size = |spots: &[openview::tiles::Spot], card| spots.iter().find(|s| s.on == card).map(|s| [s.area[2] - s.area[0], s.area[3] - s.area[1]]);
        let wide = if CARDS.into_iter().any(going) { self.state.tiles().solve(area_of(all), &open, &|c| ends(c, shut(c) && !going(c))).0 } else { Vec::new() };
        let strip = |card| {
            let end = ends(card, shut(card));
            match (size(&wide, card), ends(card, true)) {
                (Some(full), Some(thin)) if going(card) => Some(std::array::from_fn(|k| full[k] + (thin[k] - full[k]) * fold(card))),
                _ => end,
            }
        };
        let (spots, seams) = self.state.tiles().solve(area_of(all), &open, &strip);
        // While anything slides, what a card holds has the size it will have, or had, at
        // rest: it is uncovered and covered, not squeezed.
        let slides = |card| open(card) < 1.0 || going(card);
        let moving = spots.iter().any(|s| slides(s.on));
        let shown = CARDS.map(|c| (c, self.card_shown(c)));
        let on = move |card| shown.iter().any(|s| s.0 == card && s.1);
        let rest = if moving { self.state.tiles().solve(area_of(all), &|c| if on(c) { 1.0 } else { 0.0 }, &|c| ends(c, shut(c))).0 } else { Vec::new() };
        ui.painter().rect_filled(all, 0.0, pal.line);
        let mut charts = Vec::new();
        for spot in &spots {
            let rect = rect_of(spot.area);
            ui.painter().rect_filled(rect, 0.0, pal.panel);
            if let Card::Chart(i) = spot.on {
                charts.push((usize::from(i), rect));
                continue;
            }
            let size_id = egui::Id::unique(("card-size", format!("{:?}", spot.on)));
            let mut inside = rect;
            if slides(spot.on) {
                let kept = ui.data(|d| d.get_temp::<[f32; 2]>(size_id));
                if let Some([w, h]) = size(&rest, spot.on).or(kept) {
                    inside = Rect::from_min_size(rect.min, vec2(w, h));
                    // The tools slide out at the left.
                    if spot.on == Card::Tools && h > w {
                        inside = inside.translate(vec2(rect.width() - w, 0.0));
                    }
                }
            } else {
                ui.data_mut(|d| d.insert_temp(size_id, [rect.width(), rect.height()]));
            }
            // Nothing a card draws leaves its own place.
            let margin = match spot.on {
                Card::Tools if folded.tools => 1.0,
                Card::Tools => 4.0,
                _ => 6.0,
            };
            let mut card = ui.new_child(egui::UiBuilder::new().id_salt(("card-ui", format!("{:?}", spot.on))).max_rect(inside.shrink(margin)));
            card.set_clip_rect(rect.intersect(ui.clip_rect()));
            // The positions keep their head as they fold.
            if going(spot.on) && spot.on != Card::Trade {
                let t = fold(spot.on);
                card.multiply_opacity(0.2 + 0.8 * if shut(spot.on) { t } else { 1.0 - t });
            }
            self.card(&mut card, pal, spot.on);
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
        }
        self.seam_drag(ui, pal, &seams);
    }

    /// One card that is not a chart.
    fn card(&mut self, ui: &mut egui::Ui, pal: Palette, card: Card) {
        match card {
            Card::Tools if self.state.folded.tools => {
                let size = vec2(18.0, 28.0);
                self.fold_button(ui, pal, card, if kit::finger() { head_size() } else { size });
            }
            Card::Tools => self.tool_bar(ui, pal),
            Card::Trade => {
                egui::ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| self.trade_panel(ui, pal));
            }
            Card::Order if self.state.folded.order => {
                self.fold_button(ui, pal, card, vec2(28.0, head_size().y));
                self.order_strip(ui);
            }
            Card::Order => self.order_card(ui, pal, false),
            Card::Watch if self.state.folded.watch => self.watch_strip(ui, pal),
            Card::Watch => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.head_buttons_back(ui, pal, card);
                        if head_button(ui, pal, head_size(), icon::PLUS, "Add symbol") {
                            self.picking = Some(Picking::Watch);
                            self.query.clear();
                        }
                        if head_button(ui, pal, head_size(), icon::FOLDER_PLUS, "New folder. Right click it to rename") {
                            let name = format!("Folder {}", self.state.folders.len() + 1);
                            self.state.folders.push(openview::watch::Folder { name, ..Default::default() });
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(RichText::new("Watchlist").font(bold(13.0))).selectable(false).truncate());
                        });
                    });
                });
                self.watchlist(ui, pal);
            }
            _ => {}
        }
    }

    /// The folded watchlist: each symbol's mark, still there to press.
    fn watch_strip(&mut self, ui: &mut egui::Ui, pal: Palette) {
        self.fold_button(ui, pal, Card::Watch, vec2(28.0, head_size().y));
        let current = self.state.layout.panes[self.active].symbol.clone();
        let rows: Vec<Symbol> = self.watch_rows().into_iter().filter(|s| self.available(s)).collect();
        let mut pick = None;
        egui::ScrollArea::vertical().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            for s in rows {
                let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), if kit::finger() { 44.0 } else { 32.0 }), Sense::click());
                let lift = if s == current { 1.0 } else { motion::hover(&res) };
                if lift > 0.0 {
                    ui.painter().rect_filled(rect, 6.0, pal.panel2.gamma_multiply(lift));
                }
                let path = self.path_of(&s).to_string();
                self.marks.paint(ui.painter(), rect.center(), &s, &path);
                let tip = match self.quotes.get(&s) {
                    Some(&(last, change)) => format!("{}  {}  {change:+.2}%", s.name, price(last)),
                    None => s.name.clone(),
                };
                if named(res.on_hover_text(&tip), &tip).clicked() {
                    pick = Some(s);
                }
            }
        });
        if let Some(s) = pick {
            self.set_symbol(s);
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
            let lift = motion::over(ui.ctx(), id, res.hovered() || res.dragged(), motion::CLOSE, motion::CLOSE);
            if lift > 0.0 {
                ui.painter().rect_filled(line, 0.0, pal.accent.gamma_multiply(lift));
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
}
