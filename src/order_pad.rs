//! The chart's order buttons: sell, the volume in the middle, buy, and quick volumes below.
//! Always opaque, so the chart never shows through what is about to be pressed.

use crate::chart::{price, Trade};
use crate::theme::{bold, Palette};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Rect, Sense, Stroke, StrokeKind, Vec2};

/// Volumes one press away.
const QUICK: [f64; 3] = [0.1, 0.5, 1.0];
/// The full width; everything else keeps its share of it.
const WIDE: f32 = 528.0;

/// The pad's measures for the room it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub all: Vec2,
    /// Edge and gaps.
    gap: f32,
    main: f32,
    /// Height of the lower row; 0 leaves it out.
    row: f32,
}

/// `room`: the price pane's free width and height. None where it cannot be used.
pub fn size(room: Vec2, finger: bool) -> Option<Size> {
    if room.x < 230.0 || room.y < 64.0 {
        return None;
    }
    // Half of a wide chart; a narrow one, such as a phone's, gives its whole width.
    let wide = if room.x < 420.0 { room.x.min(WIDE) } else { (room.x * 0.5).clamp(340.0, WIDE) };
    let k = wide / WIDE;
    let gap = (12.0 * k).max(6.0);
    let (main, row) = ((92.0 * k).max(56.0), (31.0 * k).max(if finger { 40.0 } else { 26.0 }));
    let high = |main: f32, row: f32| main + 2.0 * gap + if row > 0.0 { row + gap } else { 0.0 };
    // A low chart keeps most of itself: first the quick row goes, then height.
    let (main, row) = if high(main, row) <= room.y * 0.45 { (main, row) } else { (main.min(room.y - 2.0 * gap).clamp(40.0, 60.0), 0.0) };
    Some(Size { all: vec2(wide, high(main, row)), gap, main, row })
}

/// `volume` moved by `way` broker steps, never under one.
fn stepped(volume: f64, step: f64, way: f64) -> f64 {
    (((volume / step).round() + way).max(1.0) * step * 1e8).round() / 1e8
}

#[derive(Default)]
pub struct Pressed {
    /// True is buy.
    pub order: Option<bool>,
    pub volume: Option<f64>,
    /// How far its edge was dragged.
    pub moved: Option<Vec2>,
}

/// `text` in `font`, smaller where it would not fit `room`.
fn put(p: &egui::Painter, at: egui::Pos2, text: &str, font: egui::FontId, ink: Color32, room: f32) {
    let wide = p.layout_no_wrap(text.to_string(), font.clone(), ink).size().x;
    p.text(at, Align2::CENTER_CENTER, text, egui::FontId::new(font.size * (room / wide.max(1.0)).min(1.0), font.family), ink);
}

pub fn show(ui: &mut egui::Ui, pal: Palette, min: egui::Pos2, s: Size, t: &Trade, (bid, ask): (f64, f64), id: egui::Id) -> Pressed {
    let mut out = Pressed::default();
    let all = Rect::from_min_size(min, s.all);
    let k = s.all.x / WIDE;
    // The edge moves the pad, and a press on it never reaches the chart below.
    let edge = ui.interact(all, id.with("edge"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
    if edge.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        out.moved = Some(edge.drag_delta());
    }
    let round = (18.0 * k).max(10.0);
    let inner = (13.0 * k).max(7.0);
    let ground = pal.bg.to_opaque();
    let tile = pal.panel2.to_opaque();
    ui.painter().rect_filled(all, round, ground);
    ui.painter().rect_stroke(all, round, Stroke::new(1.0, pal.line.to_opaque()), StrokeKind::Inside);

    let free = s.all.x - 4.0 * s.gap;
    let mid = (free * 0.25).max(78.0);
    let side = (free - mid) / 2.0;
    let lefts = [all.left() + s.gap, all.left() + 2.0 * s.gap + side, all.left() + 3.0 * s.gap + side + mid];
    let cell = |c: usize, y: f32, h: f32| Rect::from_min_size(pos2(lefts[c], y), vec2(if c == 1 { mid } else { side }, h));
    let press = |ui: &mut egui::Ui, at: Rect, name: &str, fill: Color32| {
        let res = ui.interact(at, id.with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let down = res.is_pointer_button_down_on();
        let fill = if down { fill.lerp_to_gamma(Color32::BLACK, 0.3) } else if res.hovered() { fill.lerp_to_gamma(Color32::WHITE, 0.12) } else { fill };
        ui.painter().rect_filled(if down { at.shrink(1.0) } else { at }, inner, fill.to_opaque());
        res.clicked()
    };

    let top = all.top() + s.gap;
    // The volume goes first: one typed and left by pressing Buy is in force for that order.
    let step = if t.step > 0.0 { t.step } else { 0.01 };
    let lots = cell(1, top, s.main);
    ui.painter().rect_filled(lots, inner, tile);
    let spread = s.main >= 66.0;
    let small = (13.0 * k).max(11.0);
    let p = ui.painter().clone();
    put(&p, pos2(lots.center().x, lots.top() + s.main * 0.22), "LOTS", bold(small), pal.mute, lots.width() - 8.0);
    if spread {
        put(&p, pos2(lots.center().x, lots.bottom() - s.main * 0.14), &format!("spread {}", price(ask - bid).trim_end_matches('0').trim_end_matches('.')), bold(small), pal.mute, lots.width() - 8.0);
    }
    let digits = crate::app::trade::lots(t.volume);
    let mut big = bold((32.0 * k).max(21.0));
    let wide = p.layout_no_wrap(digits, big.clone(), pal.ink).size().x;
    big.size *= ((lots.width() - 14.0) / wide.max(1.0)).min(1.0);
    let field = Rect::from_center_size(pos2(lots.center().x, lots.top() + s.main * if spread { 0.54 } else { 0.64 }), vec2(lots.width() - 8.0, (s.main * 0.42).max(26.0)));
    let mut v = t.volume;
    let mut typed = ui.new_child(egui::UiBuilder::new().max_rect(field).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)));
    typed.spacing_mut().interact_size = field.size();
    typed.spacing_mut().button_padding = Vec2::ZERO;
    typed.style_mut().text_styles.insert(egui::TextStyle::Button, big);
    typed.style_mut().drag_value_text_style = egui::TextStyle::Button;
    let w = &mut typed.visuals_mut().widgets;
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
        state.fg_stroke.color = pal.ink;
        state.expansion = 0.0;
    }
    // A speed of 0: a tap types, and no slip of the finger can change the volume.
    let field = typed.add(egui::DragValue::new(&mut v).speed(0.0).range(step..=10_000.0).custom_formatter(|v, _| crate::app::trade::lots(v)).update_while_editing(false));
    if field.on_hover_cursor(CursorIcon::Text).on_hover_text("Volume in lots: press to type").changed() {
        out.volume = Some(v);
    }

    for (c, name, value, fill) in [(0, "SELL", bid, crate::theme::side(false)), (2, "BUY", ask, crate::theme::side(true))] {
        let at = cell(c, top, s.main);
        if press(ui, at, name, fill) {
            out.order = Some(c == 2);
        }
        let p = ui.painter();
        put(p, at.center() - vec2(0.0, s.main * 0.21), name, bold((18.0 * k).max(14.0)), Color32::WHITE, at.width() - 10.0);
        put(p, at.center() + vec2(0.0, s.main * 0.18), &price(value), bold((30.0 * k).max(19.0)), Color32::WHITE, at.width() - 12.0);
    }
    if s.row <= 0.0 {
        return out;
    }
    let y = top + s.main + s.gap;
    let words = bold((16.0 * k).max(12.5));
    for (c, sign, way) in [(0, "−", -1.0), (2, "+", 1.0)] {
        let at = cell(c, y, s.row);
        let text = format!("{sign} {}", crate::app::trade::lots(step));
        if press(ui, at, &format!("{text} lots"), tile) {
            out.volume = Some(stepped(t.volume, step, way));
        }
        put(ui.painter(), at.center(), &text, words.clone(), pal.ink, at.width() - 8.0);
    }
    let quick = cell(1, y, s.row);
    let each = (quick.width() - 6.0) / 3.0;
    for (i, lots) in QUICK.into_iter().enumerate() {
        let at = Rect::from_min_size(pos2(quick.left() + (each + 3.0) * i as f32, y), vec2(each, s.row));
        let text = crate::app::trade::lots(lots);
        if press(ui, at, &format!("{text} lots"), tile) {
            out.volume = Some(lots);
        }
        let now = (t.volume - lots).abs() < 1e-9;
        if now {
            ui.painter().rect_stroke(at, inner, Stroke::new(1.5, pal.accent), StrokeKind::Inside);
        }
        put(ui.painter(), at.center(), &text, bold((13.5 * k).max(12.0)), pal.ink, at.width() - 4.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pad_fits_every_chart() {
        for finger in [false, true] {
            for w in (230..2000).step_by(37) {
                for h in (64..1200).step_by(29) {
                    let room = vec2(w as f32, h as f32);
                    let s = size(room, finger).unwrap();
                    assert!(s.all.x <= room.x && s.all.y <= room.y, "{room:?} {s:?}");
                    // Never most of the chart, unless the chart is that low.
                    assert!(s.all.y <= room.y * 0.5 || s.row == 0.0, "{room:?} {s:?}");
                }
            }
        }
        // A desktop chart gets the size of the design; a phone the whole width and finger-high keys.
        assert_eq!(size(vec2(1160.0, 600.0), false).unwrap().all, vec2(528.0, 159.0));
        let phone = size(vec2(340.0, 600.0), true).unwrap();
        assert!(phone.all.x == 340.0 && phone.row == 40.0);
        assert!(size(vec2(200.0, 600.0), true).is_none());
    }

    #[test]
    fn volume_moves_in_broker_steps() {
        assert_eq!(stepped(0.01, 0.01, 1.0), 0.02);
        assert_eq!(stepped(0.01, 0.01, -1.0), 0.01);
        assert_eq!(stepped(0.3, 0.1, -1.0), 0.2);
        assert_eq!(stepped(0.57, 0.01, 1.0), 0.58);
    }
}
