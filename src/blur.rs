//! Frosted glass behind dialogs. egui has no backdrop blur, so the window is
//! photographed as a dialog opens, shrunk, softened and drawn under it.

use eframe::egui::{self, Color32, ColorImage, Id, LayerId, Order, Rect};

/// How coarse the picture is: for popups, which show what is behind, and for the lock, which
/// must not.
const SHRINK: usize = 2;
const LOCK_SHRINK: usize = 6;

fn store() -> Id {
    Id::unique("blur-texture")
}

pub fn request(ctx: &egui::Context) {
    let keep = ctx.clone();
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |shot| {
        let texture = keep.load_texture("blur", lift(soften(&shot, SHRINK)), egui::TextureOptions::LINEAR);
        keep.data_mut(|d| d.insert_temp(store(), texture));
        keep.request_repaint();
    })));
}

pub fn forget(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<egui::TextureHandle>(store()));
}

pub fn ready(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<egui::TextureHandle>(store())).is_some()
}

/// What hides a locked app.
pub enum Cover {
    /// These frames go uncovered: one of them is being photographed.
    Photographing,
    /// No picture yet, or none can be taken.
    Blank,
    Picture(egui::TextureHandle),
}

/// The cover for this frame. The picture is taken once, as it locks, and softened twice, so
/// that no figure can be read from it.
pub fn locked(ctx: &egui::Context) -> Cover {
    let (picture, asked) = (Id::unique("lock-picture"), Id::unique("lock-asked"));
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(picture)) {
        return Cover::Picture(texture);
    }
    let frame = ctx.cumulative_frame_nr();
    let first: u64 = ctx.data_mut(|d| *d.get_temp_mut_or(asked, frame));
    if first != frame {
        // The picture is of a frame after the one that asks, so those stay uncovered
        // until it comes; where none can be taken, a blank follows at once.
        if frame.saturating_sub(first) > 3 {
            return Cover::Blank;
        }
        ctx.request_repaint();
        return Cover::Photographing;
    }
    let keep = ctx.clone();
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |shot| {
        let texture = keep.load_texture("lock", soften(&soften(&shot, LOCK_SHRINK), LOCK_SHRINK), egui::TextureOptions::LINEAR);
        keep.data_mut(|d| d.insert_temp(picture, texture));
        keep.request_repaint();
    })));
    ctx.request_repaint();
    Cover::Photographing
}

/// The next lock takes its own picture.
pub fn unlocked(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<egui::TextureHandle>(Id::unique("lock-picture"));
        d.remove::<u64>(Id::unique("lock-asked"));
    });
}

/// Under `rect`: above the panels, below every window.
pub fn paint(ctx: &egui::Context, rect: Rect, radius: u8, opacity: f32) {
    let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(store())) else { return };
    let screen = ctx.content_rect();
    let at = |p: egui::Pos2| egui::pos2((p.x - screen.left()) / screen.width(), (p.y - screen.top()) / screen.height());
    let shape = egui::epaint::RectShape::filled(rect, radius, Color32::WHITE.gamma_multiply(opacity))
        .with_texture(texture.id(), Rect::from_min_max(at(rect.min), at(rect.max)));
    ctx.layer_painter(LayerId::new(Order::Background, Id::unique("blur-layer"))).add(shape);
}

/// Menus and lists get the same glass as dialogs. Their picture is the one taken as the mouse
/// button went down, before there was a menu: one taken later would be of the menu itself,
/// and glass over that is a solid box. A menu opened by a key stays solid. Over a dialog they stay solid, for the dialog itself
/// is not in the picture. `also`: something else on screen wants the picture. `boxes`: where
/// the menus are drawn and how clear, those on their way out too. True while it is in use.
pub fn menus(ctx: &egui::Context, on: bool, also: bool, boxes: &[(Rect, f32)]) -> bool {
    let menu = on && egui::Popup::is_any_open(ctx);
    let open = menu || on && also;
    if on && also && !ready(ctx) {
        let asked = Id::unique("blur-asked");
        let frame = ctx.cumulative_pass_nr();
        // Once per menu; where no picture can be taken they stay solid.
        if ctx.data(|d| d.get_temp::<u64>(asked)).is_none_or(|last| last + 1 < frame) {
            request(ctx);
        }
        ctx.data_mut(|d| d.insert_temp(asked, frame));
    }
    let glass = menu && ready(ctx);
    if on && ready(ctx) {
        let radius = ctx.global_style().visuals.menu_corner_radius.nw;
        for &(rect, clear) in boxes {
            paint(ctx, rect, radius, clear);
        }
    }
    let now = ctx.global_style().visuals.window_fill;
    let want = if glass { now.to_opaque().gamma_multiply(crate::theme::GLASS) } else { now.to_opaque() };
    if now != want {
        ctx.global_style_mut(|s| s.visuals.window_fill = want);
        ctx.request_repaint();
    }
    open || on && !boxes.is_empty()
}

/// A little lighter than it was: a dark chart under glass would else read as a black box.
fn lift(image: ColorImage) -> ColorImage {
    let up = |v: u8| v.saturating_add(v / 3).saturating_add(14);
    let pixels = image.pixels().iter().map(|c| Color32::from_rgb(up(c.r()), up(c.g()), up(c.b()))).collect();
    ColorImage::new(image.resolution(), pixels)
}

/// Average blocks of pixels, then two box passes. This runs in the frame that opens
/// the first popup, so it reads every other pixel and blurs one direction at a time.
fn soften(image: &ColorImage, shrink: usize) -> ColorImage {
    let [w, h] = image.resolution();
    let (sw, sh): (usize, usize) = ((w / shrink).max(1), (h / shrink).max(1));
    let average = |sum: [u32; 3], n: u32| Color32::from_rgb((sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8);
    let add = |sum: &mut [u32; 3], c: Color32| {
        sum[0] += u32::from(c.r());
        sum[1] += u32::from(c.g());
        sum[2] += u32::from(c.b());
    };
    let mut small = vec![Color32::BLACK; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let (mut sum, mut n) = ([0; 3], 0);
            for j in (y * shrink..((y + 1) * shrink).min(h)).step_by(2) {
                for i in (x * shrink..((x + 1) * shrink).min(w)).step_by(2) {
                    add(&mut sum, image.pixels()[j * w + i]);
                    n += 1;
                }
            }
            small[y * sw + x] = average(sum, n.max(1));
        }
    }
    let mut from = small.clone();
    for _ in 0..2 {
        for across in [true, false] {
            std::mem::swap(&mut from, &mut small);
            for y in 0..sh {
                for x in 0..sw {
                    let (at, len, step) = if across { (x, sw, 1) } else { (y, sh, sw) };
                    let first = y * sw + x - at * step;
                    let (mut sum, mut n) = ([0u32; 3], 0u32);
                    for k in at.saturating_sub(2)..(at + 3).min(len) {
                        add(&mut sum, from[first + k * step]);
                        n += 1;
                    }
                    small[y * sw + x] = average(sum, n);
                }
            }
        }
    }
    ColorImage::new([sw, sh], small)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn softening_shrinks_and_keeps_a_flat_colour() {
        let grey = Color32::from_rgb(40, 40, 40);
        let out = soften(&ColorImage::filled([60, 31], grey), LOCK_SHRINK);
        assert_eq!(out.resolution(), [10, 5]);
        assert!(out.pixels().iter().all(|&p| p == grey));
    }
}
