//! The open and closed hand. Windows has no hand for grabbing and shows a four-way arrow
//! in its place, so OpenView brings its own there; other systems have theirs.

use eframe::egui::{self, CursorIcon, CustomCursorImage};

/// The hands' side in points, and the spot that points.
const SIDE: f32 = 32.0;
const SPOT: [f32; 2] = [16.0, 15.0];

/// A stroke with round ends: from, to and radius.
type Part = ([f32; 2], [f32; 2], f32);
const PALM: [Part; 3] = [([13.4, 19.6], [20.2, 19.6], 3.9), ([14.4, 22.6], [19.6, 22.6], 4.0), ([15.4, 24.4], [18.8, 24.4], 3.6)];
/// Thumb first, then index to little finger.
const OPEN: [Part; 5] = [([6.6, 16.4], [11.6, 21.4], 1.9), ([10.0, 8.2], [12.2, 17.6], 1.9), ([14.6, 5.8], [15.2, 17.4], 1.9), ([19.2, 6.8], [18.4, 17.4], 1.9), ([23.4, 10.2], [21.6, 18.0], 1.8)];
const CLOSED: [Part; 5] = [([9.2, 17.6], [12.0, 20.6], 2.1), ([11.6, 14.0], [12.0, 17.6], 2.1), ([15.0, 12.8], [15.2, 17.4], 2.1), ([18.6, 13.0], [18.4, 17.4], 2.1), ([21.9, 14.4], [21.6, 18.0], 2.0)];

/// How far a point is from the edge of a part; negative inside.
fn away([x, y]: [f32; 2], (a, b, r): Part) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let long = (dx * dx + dy * dy).max(1e-6);
    let k = (((x - a[0]) * dx + (y - a[1]) * dy) / long).clamp(0.0, 1.0);
    (x - a[0] - k * dx).hypot(y - a[1] - k * dy) - r
}

/// A white hand with a dark edge, as straight (not premultiplied) RGBA.
fn hand(closed: bool, scale: f32) -> CustomCursorImage {
    let side = (SIDE * scale).round().max(16.0) as usize;
    let mut rgba = Vec::with_capacity(side * side * 4);
    for i in 0..side * side {
        let at = [(i % side) as f32 + 0.5, (i / side) as f32 + 0.5].map(|v| v / scale);
        // Ink (0 dark, 1 white) and cover, painted back to front.
        let (mut ink, mut cover) = (0.0f32, 0.0f32);
        let mut paint = |away: f32, white: f32| {
            let a = (0.5 - away * scale).clamp(0.0, 1.0);
            let all = a + cover * (1.0 - a);
            if all > 0.0 {
                ink = (white * a + ink * cover * (1.0 - a)) / all;
            }
            cover = all;
        };
        let palm = PALM.iter().map(|&p| away(at, p)).fold(f32::MAX, f32::min);
        paint(palm - 1.1, 0.0);
        for part in if closed { CLOSED } else { OPEN } {
            let d = away(at, part);
            paint(d - 1.1, 0.0);
            paint(d, 1.0);
        }
        paint(palm, 1.0);
        let v = (ink * 255.0).round() as u8;
        rgba.extend([v, v, v, (cover * 255.0).round() as u8]);
    }
    CustomCursorImage { rgba: rgba.into(), size: [side as u16; 2], hotspot: SPOT.map(|v| (v * scale) as u16) }
}

/// Last thing in a frame: the pointing hand over anything to press, and OpenView's own
/// hands where the system has none.
pub fn finish(ctx: &egui::Context) {
    let mut now = ctx.output(|o| o.cursor_icon);
    if matches!(now, CursorIcon::Default | CursorIcon::Grab) {
        let hovered: Vec<egui::Id> = ctx.interaction_snapshot(|s| s.hovered.iter().copied().collect());
        // Only things the size of a button: the shade behind a pop-up takes clicks too.
        let press = |id: &egui::Id| ctx.read_response(*id).is_some_and(|r| r.sense.senses_click() && r.enabled() && r.rect.height() <= 72.0);
        if hovered.iter().any(press) {
            // A button on the chart is under the chart's open hand too: an arrow there, so
            // that the hand does not cover it.
            now = if now == CursorIcon::Grab { CursorIcon::Default } else { CursorIcon::PointingHand };
            ctx.set_cursor_icon(now);
        }
    }
    if !cfg!(windows) {
        return;
    }
    let closed = match now {
        CursorIcon::Grab => Some(false),
        CursorIcon::Grabbing => Some(true),
        _ => None,
    };
    // Drawn once per screen scale; the same picture keeps the pointer from flickering.
    let image = closed.map(|closed| {
        let scale = ctx.native_pixels_per_point().unwrap_or(1.0).clamp(0.5, 4.0);
        let id = egui::Id::unique(("hand", closed, scale.to_bits()));
        ctx.data(|d| d.get_temp::<CustomCursorImage>(id)).unwrap_or_else(|| {
            let made = hand(closed, scale);
            ctx.data_mut(|d| d.insert_temp(id, made.clone()));
            made
        })
    });
    ctx.set_cursor_image(image);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hands_fill_their_picture() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let [open, closed] = [false, true].map(|c| hand(c, scale));
            for h in [&open, &closed] {
                let side = h.size[0] as usize;
                assert_eq!(h.rgba.len(), side * side * 4);
                assert!(h.hotspot.iter().all(|&v| usize::from(v) < side));
                let alpha = |x: usize, y: usize| h.rgba[(y * side + x) * 4 + 3];
                // The pointing spot lies on the hand, and nothing is cut off at the edge.
                assert_eq!(alpha(h.hotspot[0].into(), h.hotspot[1].into()), 255);
                assert!((0..side).all(|k| [alpha(k, 0), alpha(0, k), alpha(k, side - 1), alpha(side - 1, k)] == [0; 4]));
            }
            assert!(open.rgba != closed.rgba);
        }
    }
}
