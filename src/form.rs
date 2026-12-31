//! The order ticket's boxes: a name above, then the figure, its unit, and − and + at the
//! right; and the pair of Sell and Buy boxes with the spread between them.

use crate::theme::{bold, ui_font, Palette};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as icon;

pub struct Field<'a> {
    pub name: &'a str,
    /// What the question mark says; empty leaves it out.
    pub help: &'a str,
    /// Shown while nothing is typed.
    pub hint: &'a str,
    /// The units on offer; one alone is only written.
    pub units: &'a [String],
    pub unit: usize,
    /// A word on a chip in place of the unit, such as Limit.
    pub chip: &'a str,
    /// Whether a typed figure can be taken out with a press.
    pub clears: bool,
    /// What is typed cannot be used.
    pub wrong: bool,
}

impl Default for Field<'_> {
    fn default() -> Self {
        Field { name: "", help: "", hint: "Not set", units: &[], unit: 0, chip: "", clears: true, wrong: false }
    }
}

#[derive(Default)]
pub struct Hit {
    /// Typed in, or cleared.
    pub changed: bool,
    /// Presses of − and +, also while one is held down.
    pub step: f64,
    pub unit: Option<usize>,
}

fn high() -> f32 {
    if crate::kit::finger() { 46.0 } else { 34.0 }
}

/// A button inside a box, pressed again and again while it is held down.
fn key(ui: &Ui, pal: Palette, at: Rect, id: egui::Id, sign: &str, name: &str) -> f64 {
    let res = ui.interact(at, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let lift = crate::motion::hover(&res);
    let ink = pal.mute.lerp_to_gamma(pal.ink, lift);
    if lift > 0.0 {
        ui.painter().rect_filled(at.shrink(1.0), 0.0, pal.line.gamma_multiply(if res.is_pointer_button_down_on() { 1.0 } else { 0.6 } * lift));
    }
    ui.painter().text(at.center() - vec2(0.0, 1.5), Align2::CENTER_CENTER, sign, ui_font(16.0), ink);
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    crate::kit::ring(ui, &res, at.shrink(1.0), 2);
    let since = id.with("since");
    if !res.is_pointer_button_down_on() {
        // Held long enough to have stepped already, its release is not one more.
        let held: Option<(f64, f64)> = ui.data_mut(|d| d.remove_temp(since));
        return f64::from(u8::from((res.clicked() || res.drag_stopped() && res.hovered()) && held.is_none_or(|h| h.1 == 0.0)));
    }
    let now = ui.input(|i| i.time);
    let (from, done) = ui.data(|d| d.get_temp(since)).unwrap_or((now, 0.0));
    // After half a second about ten a second, then faster.
    let due = (((now - from - 0.45).max(0.0) * 10.0).powf(1.35)).floor();
    ui.data_mut(|d| d.insert_temp(since, (from, due)));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    due - done
}

/// One box as wide as what it is in.
pub fn field(ui: &mut Ui, pal: Palette, id: egui::Id, f: Field, text: &mut String) -> Hit {
    let mut hit = Hit::default();
    let wide = ui.available_width();
    if !f.name.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(wide, 18.0), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, f.name, ui_font(12.5), pal.ink);
        if !f.help.is_empty() {
            let at = Rect::from_center_size(pos2(r.right() - 7.0, r.center().y), vec2(18.0, 18.0));
            ui.painter().text(at.center(), Align2::CENTER_CENTER, icon::QUESTION, ui_font(14.0), pal.mute);
            ui.interact(at, id.with("help"), Sense::hover()).on_hover_text(f.help);
        }
    }
    let (r, _) = ui.allocate_exact_size(vec2(wide, high()), Sense::hover());
    let side = if crate::kit::finger() { 44.0 } else { 32.0 };
    let focused = ui.memory(|m| m.has_focus(id.with("text")));
    let lit = crate::motion::presence(ui.ctx(), id.with("focused"), focused);
    let bad = crate::motion::presence(ui.ctx(), id.with("wrong"), f.wrong);
    let edge = pal.line.lerp_to_gamma(pal.mute, lit).lerp_to_gamma(pal.down, bad);
    let more = Rect::from_min_max(pos2(r.right() - side, r.top()), r.max);
    let less = more.translate(vec2(-side, 0.0));
    // − and + first: what was typed is in force before they change it.
    let mut x = less.left() - 6.0;
    if !f.chip.is_empty() {
        let g = ui.painter().layout_no_wrap(f.chip.to_string(), ui_font(12.5), pal.ink);
        let c = Rect::from_min_max(pos2(x - g.size().x - 14.0, r.center().y - 11.0), pos2(x, r.center().y + 11.0));
        ui.painter().rect_filled(c, 5.0, pal.line);
        ui.painter().galley(c.center() - g.size() / 2.0, g, pal.ink);
        x = c.left() - 4.0;
    } else if let Some(now) = f.units.get(f.unit) {
        let many = f.units.len() > 1;
        let g = ui.painter().layout_no_wrap(now.clone(), ui_font(12.5), pal.mute);
        let c = Rect::from_min_max(pos2(x - g.size().x - if many { 18.0 } else { 4.0 }, r.top()), pos2(x, r.bottom()));
        if many {
            let res = ui.interact(c, id.with("unit"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let ink = pal.mute.lerp_to_gamma(pal.ink, crate::motion::hover(&res));
            ui.painter().galley(pos2(c.left(), c.center().y - g.size().y / 2.0), g, ink);
            ui.painter().text(pos2(c.right(), c.center().y), Align2::RIGHT_CENTER, icon::CARET_DOWN, ui_font(11.0), ink);
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} in {now}", f.name)));
            crate::kit::ring(ui, &res, c.shrink2(vec2(-2.0, 6.0)), 3);
            egui::Popup::menu(&res).show(|ui| {
                ui.set_min_width(90.0);
                for (k, name) in f.units.iter().enumerate() {
                    if ui.selectable_label(k == f.unit, name).clicked() {
                        hit.unit = Some(k);
                    }
                }
            });
        } else {
            ui.painter().galley(pos2(c.left(), c.center().y - g.size().y / 2.0), g, pal.mute);
        }
        x = c.left() - 4.0;
    }
    if f.clears && !text.is_empty() {
        let c = Rect::from_min_max(pos2(x - 20.0, r.top()), pos2(x, r.bottom()));
        let res = ui.interact(c, id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().text(c.center(), Align2::CENTER_CENTER, icon::X, ui_font(12.0), pal.mute.lerp_to_gamma(pal.ink, crate::motion::hover(&res)));
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Clear {}", f.name)));
        if res.clicked() {
            text.clear();
            hit.changed = true;
        }
        x = c.left() - 2.0;
    }
    let place = Rect::from_min_max(pos2(r.left() + 10.0, r.top() + 1.0), pos2(x.max(r.left() + 40.0), r.bottom() - 1.0));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let edit = egui::TextEdit::singleline(text)
        .id(id.with("text"))
        .frame(egui::Frame::NONE)
        .font(ui_font(14.0))
        .align(egui::Align2::LEFT_CENTER)
        .min_size(vec2(0.0, place.height()))
        .text_color(if f.wrong { pal.down } else { pal.ink })
        .hint_text(egui::RichText::new(f.hint).color(pal.mute.gamma_multiply(0.7)))
        .desired_width(place.width());
    let res = inner.add(edit);
    res.widget_info(|| egui::WidgetInfo::text_edit(true, "", text.as_str(), f.name));
    hit.changed |= res.changed();
    hit.step = key(ui, pal, more, id.with("more"), "+", &format!("{}: more", f.name)) - key(ui, pal, less, id.with("less"), "−", &format!("{}: less", f.name));
    for x in [less.left(), more.left()] {
        ui.painter().vline(x, r.y_range(), Stroke::new(1.0, pal.line));
    }
    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, edge), StrokeKind::Inside);
    hit
}

/// A small line under a box.
pub fn under(ui: &mut Ui, text: &str, color: Color32) {
    ui.add(egui::Label::new(egui::RichText::new(text).size(12.0).color(color)).wrap());
}

/// Two choices sharing one frame, as wide as what they are in.
pub fn halves(ui: &mut Ui, pal: Palette, id: egui::Id, now: usize, names: [&str; 2]) -> Option<usize> {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), high()), Sense::hover());
    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, pal.line), StrokeKind::Inside);
    let mut hit = None;
    let slot = ui.painter().add(egui::Shape::Noop);
    for (k, name) in names.into_iter().enumerate() {
        let (a, b) = if k == 0 { (r.left(), r.center().x) } else { (r.center().x, r.right()) };
        let at = Rect::from_min_max(pos2(a, r.top()), pos2(b, r.bottom())).shrink(3.0);
        let res = ui.interact(at, id.with(k), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if k == now {
            let at = crate::motion::mark(ui, id, k, at, r.min);
            ui.painter().set(slot, egui::epaint::RectShape::filled(at, 3.0, pal.line));
        }
        let lit = if k == now { 1.0 } else { crate::motion::hover(&res) };
        let ink = pal.mute.lerp_to_gamma(pal.ink, lit);
        ui.painter().text(at.center(), Align2::CENTER_CENTER, name, if k == now { bold(13.5) } else { ui_font(13.5) }, ink);
        res.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, k == now, name));
        crate::kit::ring(ui, &res, at, 3);
        if res.clicked() && k != now {
            hit = Some(k);
        }
    }
    hit
}

/// One of the pair: what it is called, its price in three sizes, and a line below.
pub struct Side<'a> {
    pub name: &'a str,
    pub price: [String; 3],
    pub below: &'a str,
    pub color: Color32,
    /// Filled; else only its frame has the colour.
    pub full: bool,
    pub enabled: bool,
    pub tip: &'a str,
}

/// Sell at the left and Buy at the right, the spread in a notch between them.
/// Returns 0 or 1 for the one pressed.
pub fn pair(ui: &mut Ui, pal: Palette, id: egui::Id, sides: [Side; 2], spread: &str) -> Option<usize> {
    let tall = if sides.iter().any(|s| !s.below.is_empty()) { 74.0 } else { 58.0 };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    let half = (r.width() - 4.0) / 2.0;
    let mut hit = None;
    let edges = [sides[0].color, sides[1].color];
    for (k, s) in sides.into_iter().enumerate() {
        let at = Rect::from_min_size(pos2(r.left() + k as f32 * (half + 4.0), r.top()), vec2(half, tall));
        let res = ui.interact(at, id.with(k), if s.enabled { Sense::click() } else { Sense::hover() });
        let name = format!("{} {}{}{}", s.name, s.price[0], s.price[1], s.price[2]);
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, s.enabled, &name));
        let res = if s.tip.is_empty() { res } else { res.on_hover_text(s.tip) };
        let over = crate::motion::over(ui.ctx(), res.id.with("over"), s.enabled && res.hovered(), 0.1, crate::motion::CLOSE);
        let full = crate::motion::presence(ui.ctx(), res.id.with("full"), s.full);
        let on = crate::motion::presence(ui.ctx(), res.id.with("on"), s.enabled);
        // The words are readable from the first frame on.
        let faint = 0.35 + 0.65 * on;
        if s.enabled && res.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let ground = pal.panel;
        let empty = ground.lerp_to_gamma(s.color, 0.14 * over);
        let filled = ground.lerp_to_gamma(s.color, faint).lerp_to_gamma(Color32::WHITE, 0.12 * over);
        let fill = empty.lerp_to_gamma(filled, full);
        ui.painter().rect_filled(at, 4.0, fill);
        ui.painter().rect_stroke(at, 4.0, Stroke::new(1.0, ground.lerp_to_gamma(s.color, faint)), StrokeKind::Inside);
        crate::kit::ring(ui, &res, at, 4);
        let dark = ui.visuals().dark_mode;
        let ink = crate::theme::readable(s.color, dark).lerp_to_gamma(crate::canvas::ink_on(s.color), full).gamma_multiply(0.55 + 0.45 * on);
        let p = ui.painter();
        let (edge, way) = if k == 0 { (at.left() + 10.0, Align2::LEFT_CENTER) } else { (at.right() - 10.0, Align2::RIGHT_CENTER) };
        p.text(pos2(edge, at.top() + 15.0), way, s.name, ui_font(12.5), ink.gamma_multiply(if s.full { 0.8 } else { 0.65 }));
        // The three parts stand on one line, smaller where the box is narrow.
        let lay = |k: f32| {
            let g = |t: &str, f: egui::FontId| p.layout_no_wrap(t.to_string(), f, ink);
            [g(&s.price[0], ui_font(13.0 * k)), g(&s.price[1], bold(20.0 * k)), g(&s.price[2], ui_font(11.5 * k))]
        };
        let mut parts = lay(1.0);
        let wide = |p: &[std::sync::Arc<egui::Galley>; 3]| p.iter().map(|g| g.size().x).sum::<f32>();
        if wide(&parts) > half - 20.0 {
            parts = lay((half - 20.0) / wide(&parts));
        }
        let mut x = if k == 0 { edge } else { edge - wide(&parts) };
        let base = at.top() + 47.0;
        for (n, g) in parts.into_iter().enumerate() {
            let size = g.size();
            // Standing on the same foot, the last one raised to the top of the large figures.
            let foot = if n == 2 { base - 9.0 } else { base };
            let y = foot - size.y * 0.8;
            p.galley(pos2(x, y), g, ink);
            x += size.x;
        }
        if !s.below.is_empty() {
            p.text(pos2(edge, at.top() + 60.0), way, s.below, ui_font(12.5), ink.gamma_multiply(0.85));
        }
        if res.clicked() {
            hit = Some(k);
        }
    }
    if !spread.is_empty() {
        let g = ui.painter().layout_no_wrap(spread.to_string(), bold(10.5), pal.ink);
        let c = Rect::from_center_size(pos2(r.center().x, r.bottom() - 8.0), g.size() + vec2(10.0, 4.0));
        ui.painter().rect_filled(c, 3.0, pal.panel);
        for (k, color) in edges.into_iter().enumerate() {
            let x = if k == 0 { c.left()..=c.center().x } else { c.center().x..=c.right() };
            let part = ui.painter().with_clip_rect(Rect::from_x_y_ranges(x, c.expand(1.0).y_range()));
            part.rect_stroke(c, 3.0, Stroke::new(1.0, color), StrokeKind::Inside);
        }
        ui.painter().galley(c.center() - g.size() / 2.0, g, pal.ink);
        ui.interact(c, id.with("spread"), Sense::hover()).on_hover_text("Spread: the difference between the two prices");
    }
    hit
}
