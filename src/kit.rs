//! The parts every popup is built from: header, grouped cards, rows, switches, pickers
//! and buttons. Colours, corners and density come from the style that `theme::apply` set.

use crate::theme::{bold, need_glyphs, ui_font};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, Ui};
use egui_phosphor::regular as icon;

/// Narrow screens get a sheet from the bottom instead of a box in the middle.
pub const PHONE: f32 = 700.0;

pub fn phone(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < PHONE
}

/// A screen this low (a phone on its side) keeps its headings small.
pub const SHORT: f32 = 500.0;

/// Judged by the whole screen, so that the keyboard coming up does not change the layout.
pub fn short(ctx: &egui::Context) -> bool {
    ctx.viewport_rect().height() < SHORT
}

/// Popups that list much or change what the chart shows are laid out wide on a large screen.
pub fn beside(ctx: &egui::Context, id: &str) -> bool {
    matches!(id, "news" | "indicators" | "settings" | "fib" | "colours" | "levels" | "drawing" | "pine") && free(ctx).width() >= SIDE && !short(ctx)
}

/// From this width there is room for a popup beside the chart.
pub const SIDE: f32 = 1200.0;

/// Where popups may go: between the top bar and the status bar, once those are known.
pub fn free(ctx: &egui::Context) -> Rect {
    let screen = ctx.content_rect();
    ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("free-room"))).filter(|r| screen.contains_rect(*r)).unwrap_or(screen)
}

pub fn set_free(ctx: &egui::Context, room: Rect) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("free-room"), room));
}

/// The height left in a popup's body under what it holds so far, for a list of its own.
pub fn rest(ui: &Ui) -> f32 {
    let all: f32 = ui.ctx().data(|d| d.get_temp(egui::Id::unique("body-room"))).unwrap_or(400.0);
    (all - ui.min_rect().height() - ui.spacing().item_spacing.y).max(120.0)
}

pub fn set_room(ctx: &egui::Context, high: f32) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("body-room"), high));
}

/// Columns filled like a wall: each item goes where the wall is lowest.
pub fn wall<T>(ui: &mut Ui, count: usize, items: impl IntoIterator<Item = T>, mut show: impl FnMut(&mut Ui, T)) {
    if count < 2 {
        items.into_iter().for_each(|item| show(ui, item));
        return;
    }
    ui.columns(count, |c| {
        for item in items {
            let at = lowest(c.iter().map(|ui| ui.cursor().top()));
            show(&mut c[at], item);
        }
    });
}

/// The first of the smallest.
fn lowest(tops: impl Iterator<Item = f32>) -> usize {
    tops.enumerate().fold((0, f32::INFINITY), |best, (k, top)| if top < best.1 - 0.5 { (k, top) } else { best }).0
}

/// A touch screen: things to press are made for a finger.
pub fn finger() -> bool {
    cfg!(target_os = "android")
}

/// Whether the screen was last used by touch, not with a mouse. Until either is used, a phone
/// counts as touched and a PC as not.
pub fn by_touch(ctx: &egui::Context) -> bool {
    let id = egui::Id::unique("by-touch");
    let now = ctx.input(|i| {
        // A finger moves the pointer too, so touch is looked for first.
        if i.events.iter().any(|e| matches!(e, egui::Event::Touch { .. })) {
            Some(true)
        } else {
            i.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_) | egui::Event::MouseWheel { .. })).then_some(false)
        }
    });
    let touched = now.or_else(|| ctx.data(|d| d.get_temp(id))).unwrap_or_else(finger);
    ctx.data_mut(|d| d.insert_temp(id, touched));
    touched
}

/// The icon and the line under the title, by popup.
pub fn about(id: &str) -> (&'static str, &'static str) {
    match id {
        "app-settings" => (icon::GEAR_SIX, "OpenView"),
        "indicators" => (icon::FUNCTION, "Add to the active chart"),
        "settings" => (icon::SLIDERS_HORIZONTAL, "Inputs, style, visibility"),
        "alert" => (icon::BELL_RINGING, "Works while OpenView is open"),
        "news" => (icon::NEWSPAPER, "Coming and past releases"),
        "fib" => (icon::STAIRS, "Lines, labels and fill"),
        "colours" => (icon::PALETTE, "Candles, lines and background"),
        "levels" => (icon::RULER, "Support, pivot, resistance"),
        "symbols" => (icon::MAGNIFYING_GLASS, "Search every market"),
        "menu-sheet" => (icon::LIST, "OpenView"),
        "tf-sheet" => (icon::TIMER, "How long each candle is"),
        "drawing" => (icon::PENCIL_SIMPLE, "Style and text"),
        "pine" => (icon::CODE, "Write your own indicator"),
        "agent" => (icon::ROBOT, "A local program that drives the app"),
        "one-click" => (icon::LIGHTNING, "Orders without a question"),
        "bulk" => (icon::STACK_SIMPLE, "Many positions at once"),
        "guards" => (icon::SHIELD_CHECK, "Closes everything at a limit"),
        "split" => (icon::ARROWS_SPLIT, "Three targets, a third each"),
        "ticket" => (icon::RECEIPT, "New order"),
        "order" => (icon::RECEIPT, "Order ticket"),
        "stops" => (icon::CROSSHAIR, "Take profit and stop loss"),
        "update" => (icon::DOWNLOAD_SIMPLE, "OpenView"),
        "replay" => (icon::FILM_STRIP, "Closed trades as a video"),
        _ => (icon::INFO, ""),
    }
}

pub fn accent(ui: &Ui) -> Color32 {
    ui.visuals().selection.stroke.color
}

fn radius(ui: &Ui) -> CornerRadius {
    ui.visuals().window_corner_radius
}

/// Text of a row: never selectable, so a press on it reaches the row.
fn words(ui: &mut Ui, text: RichText) {
    ui.add(egui::Label::new(text).selectable(false).wrap());
}

/// The keyboard's focus, on the parts painted by hand.
pub fn ring(ui: &Ui, res: &egui::Response, rect: Rect, radius: impl Into<CornerRadius>) {
    if res.has_focus() {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.5, accent(ui)), egui::StrokeKind::Outside);
    }
}

/// Give a button that shows only an icon its name for screen readers.
pub fn name(res: egui::Response, label: &str) -> egui::Response {
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, res.enabled(), label));
    res
}

fn soft(ui: &Ui) -> ([Color32; 2], Color32) {
    crate::theme::soft(if ui.visuals().dark_mode { 0.0 } else { 1.0 })
}

/// A rounded box shading from its left colour to its right one.
pub fn gradient(rect: Rect, radius: f32, [from, to]: [Color32; 2]) -> egui::Shape {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let mut mesh = egui::Mesh::default();
    let at = |p: egui::Pos2| from.lerp_to_gamma(to, ((p.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0));
    mesh.colored_vertex(rect.center(), at(rect.center()));
    // Four quarter circles, clockwise from the top left.
    let corners = [(pos2(rect.left() + r, rect.top() + r), 2.0), (pos2(rect.right() - r, rect.top() + r), 3.0), (pos2(rect.right() - r, rect.bottom() - r), 0.0), (pos2(rect.left() + r, rect.bottom() - r), 1.0)];
    for (c, quarter) in corners {
        for k in 0..=6 {
            let a = (quarter + k as f32 / 6.0) * std::f32::consts::FRAC_PI_2;
            let p = c + r * vec2(a.cos(), a.sin());
            mesh.colored_vertex(p, at(p));
        }
    }
    let n = mesh.vertices.len() as u32 - 1;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    egui::Shape::mesh(mesh)
}

/// A progress bar in the theme's gradient.
pub fn progress(ui: &mut Ui, at: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
    ui.painter().rect_filled(r, 5.0, ui.visuals().widgets.inactive.bg_fill);
    let done = Rect::from_min_size(r.min, vec2(r.width() * at.clamp(0.0, 1.0), r.height()));
    ui.painter().add(gradient(done, 5.0, soft(ui).0));
}

/// A rounded square holding an icon, tinted with `color`.
pub fn tile(ui: &mut Ui, glyph: &str, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
    let round = CornerRadius::same(radius(ui).nw.min(11));
    ui.painter().rect_filled(r, round, color.gamma_multiply(0.16));
    ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, ui_font(19.0), color);
}

/// Icon, title, subtitle and the close button. True when closing was asked for.
pub fn header(ui: &mut Ui, glyph: &str, title: &str, sub: &str, back: Option<&mut bool>) -> bool {
    let mut close = false;
    // The title, and the copy sign in egui's colour picker.
    need_glyphs(ui.ctx(), title);
    need_glyphs(ui.ctx(), "\u{1F4CB}");
    let short = short(ui.ctx());
    let side = if finger() { 44.0 } else { 36.0 };
    let (name_high, sub_high) = ui.fonts_mut(|f| (f.row_height(&bold(20.0)), f.row_height(&ui_font(12.0))));
    let words_high = if short { name_high } else { name_high + sub_high };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        // The mark, the words and the close button share one middle.
        ui.set_min_height(words_high.max(side));
        match back {
            Some(back) => {
                if name(ui.add_sized([side, side], egui::Button::new(RichText::new(icon::CARET_LEFT).size(18.0))), "Back").on_hover_text("Back").clicked() {
                    *back = true;
                }
            }
            None if short => {}
            None => {
                let (pair, ink) = soft(ui);
                let (room, _) = ui.allocate_exact_size(vec2(36.0, words_high.max(36.0)), Sense::hover());
                let r = egui::Rect::from_center_size(room.center(), vec2(36.0, 36.0));
                ui.painter().add(gradient(r, f32::from(radius(ui).nw.min(11)), pair));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, ui_font(19.0), ink);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // On a ground of its own, so that it ends where the cards below it end.
            let ground = ui.visuals().widgets.inactive.bg_fill.gamma_multiply(0.6);
            close = name(ui.add_sized([side, side], egui::Button::new(RichText::new(icon::X).size(18.0)).fill(ground)), "Close").on_hover_text("Close").clicked();
            ui.allocate_ui_with_layout(vec2(ui.available_width(), words_high), Layout::top_down(Align::LEFT), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add(egui::Label::new(RichText::new(title).font(bold(20.0))).selectable(false).truncate());
                if !short {
                    ui.add(egui::Label::new(RichText::new(sub).size(12.0).color(ui.visuals().weak_text_color())).selectable(false).truncate());
                }
            });
        });
    });
    ui.add_space(if short { 2.0 } else { 8.0 });
    close
}

/// The small heading over a card.
pub fn heading(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    words(ui, RichText::new(title).font(bold(12.0)).color(ui.visuals().weak_text_color()));
}

/// A rounded card as wide as its popup.
pub fn card<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(radius(ui)).inner_margin(egui::Margin::symmetric(12, 6));
    frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui)
        })
        .inner
}

/// A heading and its card.
pub fn group<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    heading(ui, title);
    card(ui, body)
}

fn row_height(ui: &Ui) -> f32 {
    // Roomy rows are 52 tall, compact ones 40; see `theme::apply`.
    (ui.spacing().interact_size.y * 1.85).clamp(40.0, 66.0)
}

/// An icon, a name with a line of help, and a control at the right.
pub fn row<R>(ui: &mut Ui, glyph: &str, title: &str, sub: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    need_glyphs(ui.ctx(), title);
    need_glyphs(ui.ctx(), sub);
    let width = ui.available_width();
    let height = row_height(ui);
    ui.allocate_ui_with_layout(vec2(width, height), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(height);
        ui.spacing_mut().item_spacing.x = 12.0;
        tile(ui, glyph, accent(ui));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let out = control(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                // A block of known height sits in the middle of the row.
                let block = vec2(ui.available_width(), if sub.is_empty() { 18.0 } else { 34.0 });
                ui.allocate_ui_with_layout(block, Layout::top_down(Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    words(ui, RichText::new(title).font(bold(14.0)));
                    if !sub.is_empty() {
                        words(ui, RichText::new(sub).size(12.0).color(ui.visuals().weak_text_color()));
                    }
                });
            });
            out
        })
        .inner
    })
    .inner
}

/// The on/off switch: the knob slides and the track fills.
pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> egui::Response {
    // The place to touch is larger than the switch on a phone.
    let (hit, mut res) = ui.allocate_exact_size(if phone(ui.ctx()) || finger() { vec2(44.0, 44.0) } else { vec2(40.0, 24.0) }, Sense::click());
    let rect = Rect::from_center_size(hit.center(), vec2(40.0, 24.0));
    if res.clicked() {
        *on = !*on;
        res.mark_changed();
    }
    let t = crate::motion::presence(ui.ctx(), res.id, *on);
    let faded = if ui.is_enabled() { 1.0 } else { 0.4 };
    let track = ui.visuals().widgets.inactive.bg_fill.lerp_to_gamma(accent(ui), t).gamma_multiply(faded);
    ui.painter().rect_filled(rect, 12.0, track);
    let knob = pos2(egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t), rect.center().y);
    ui.painter().circle_filled(knob, 9.0, Color32::WHITE.gamma_multiply((0.65 + 0.35 * t) * faded));
    ring(ui, &res, rect, 12);
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, name));
    res.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A row that switches something on or off; true when it changed.
pub fn toggle(ui: &mut Ui, glyph: &str, title: &str, sub: &str, on: &mut bool) -> bool {
    row(ui, glyph, title, sub, |ui| switch(ui, on, title).changed())
}

/// A row that goes somewhere; true when pressed.
pub fn link(ui: &mut Ui, glyph: &str, title: &str, sub: &str) -> bool {
    let at = ui.cursor().min;
    let width = ui.available_width();
    let area = Rect::from_min_size(at, vec2(width, row_height(ui)));
    let res = ui.interact(area, ui.scope_id().with(("link", title)), Sense::click());
    let lift = crate::motion::hover(&res);
    ui.painter().rect_filled(area.expand2(vec2(6.0, 0.0)), radius(ui), ui.visuals().widgets.hovered.bg_fill.gamma_multiply(0.5 * lift));
    row(ui, glyph, title, sub, |ui| {
        words(ui, RichText::new(icon::CARET_RIGHT).color(ui.visuals().weak_text_color()));
    });
    ring(ui, &res, area.expand2(vec2(6.0, 0.0)), radius(ui));
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// One of a few, side by side in a track; true when it changed.
pub fn seg<T: PartialEq + Copy>(ui: &mut Ui, now: &mut T, choices: &[(T, &str)]) -> bool {
    let mut changed = false;
    let id = ui.next_auto_id();
    let track = egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(radius(ui)).inner_margin(3);
    track.show(ui, |ui| {
        // `horizontal` follows the parent's direction, so it only takes the room it needs.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().button_padding = vec2(10.0, 4.0);
            let backwards = ui.layout().main_dir() == egui::Direction::RightToLeft;
            let mut mark = crate::motion::Choice::new(ui);
            for k in 0..choices.len() {
                let (value, name) = choices[if backwards { choices.len() - 1 - k } else { k }];
                let choice = egui::Button::selectable(*now == value, name).min_size(vec2(if finger() { 44.0 } else { 0.0 }, 0.0));
                let res = ui.add(choice);
                if res.clicked() && *now != value {
                    *now = value;
                    changed = true;
                }
                mark.saw(&res, *now == value);
            }
            mark.end(ui, id);
        });
    });
    changed
}

/// The one main button of a popup, as wide as the popup.
/// A main button that Enter presses too. Never used where the press sends to a broker.
pub fn primary_enter(ui: &mut Ui, enabled: bool, label: &str) -> bool {
    let pressed = primary(ui, enabled, label);
    pressed || enabled && entered(ui.ctx())
}

/// Enter, when no menu or list is open to take it.
pub fn entered(ctx: &egui::Context) -> bool {
    !egui::Popup::is_any_open(ctx) && ctx.input(|i| i.key_pressed(egui::Key::Enter))
}

pub fn primary(ui: &mut Ui, enabled: bool, label: &str) -> bool {
    let fill = accent(ui);
    let on = if fill.intensity() > 0.55 { Color32::BLACK } else { Color32::WHITE };
    wide(ui, enabled, egui::Button::new(RichText::new(label).font(bold(14.0)).color(on)).fill(fill))
}

/// Any other button that takes the whole line.
pub fn secondary(ui: &mut Ui, enabled: bool, label: &str) -> bool {
    let fill = ui.visuals().faint_bg_color;
    wide(ui, enabled, egui::Button::new(label).fill(fill))
}

fn wide(ui: &mut Ui, enabled: bool, button: egui::Button) -> bool {
    let size = vec2(ui.available_width(), row_height(ui) - 6.0);
    let button = button.corner_radius(radius(ui)).min_size(size);
    // Centred: egui sets a button's label by the layout around it.
    ui.vertical_centered_justified(|ui| ui.add_enabled(enabled, button)).inner.clicked()
}

/// Content width of a popup: `want` on a desktop, the whole sheet on a phone.
pub fn width(ui: &mut Ui, want: f32) {
    let screen = ui.ctx().content_rect().width();
    ui.set_width(if screen < PHONE { screen - 32.0 } else { want.min(screen - 64.0) });
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_wall_grows_where_it_is_lowest() {
        assert_eq!(super::lowest([10.0, 10.0, 10.0].into_iter()), 0);
        assert_eq!(super::lowest([90.0, 40.0, 40.2].into_iter()), 1);
        assert_eq!(super::lowest([90.0, 40.0, 10.0].into_iter()), 2);
    }

    #[test]
    fn every_popup_has_an_icon() {
        for id in ["app-settings", "indicators", "settings", "alert", "fib", "news", "colours", "levels", "symbols", "drawing", "pine", "agent", "one-click", "bulk", "guards", "split", "ticket", "stops", "update"] {
            assert_ne!(super::about(id).0, egui_phosphor::regular::INFO, "{id}");
        }
    }
}
