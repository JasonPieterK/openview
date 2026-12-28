//! Painting of the chart extras: zones, Fibonacci, key levels, tags and watermark.

use crate::chart::price;
use crate::theme::{bold, mono, Palette};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Shape, Stroke};
use openview::core::Bar;
use openview::overlays::{Range, LEVEL_NAMES};
use openview::smc::{FibStyle, Item, Level};

pub struct Area<'a> {
    pub painter: &'a egui::Painter,
    pub pal: Palette,
    /// The price pane without its axis.
    pub main: Rect,
}

/// A price label waiting for its place on the axis.
pub struct Tag {
    pub y: f32,
    pub text: String,
    pub fill: Color32,
    pub ink: Color32,
}

/// Draw axis labels top to bottom, pushing apart the ones that would overlap.
pub fn tags(painter: &egui::Painter, x: f32, mut list: Vec<Tag>) {
    list.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut floor = f32::MIN;
    for t in list {
        let g = painter.layout_no_wrap(t.text, mono(11.0), t.ink);
        let h = g.size().y + 4.0;
        let top = (t.y - 9.0).max(floor);
        let r = Rect::from_min_size(pos2(x, top), vec2(g.size().x + 10.0, h.max(18.0)));
        painter.rect_filled(r, 3.0, t.fill);
        painter.galley(pos2(r.left() + 5.0, r.center().y - g.size().y / 2.0), g, t.ink);
        floor = r.bottom() + 1.0;
    }
}

/// A line through `points`: 0 solid, 1 dashed, 2 dotted.
pub fn stroked(painter: &egui::Painter, points: Vec<egui::Pos2>, stroke: Stroke, dash: u8) {
    match dash {
        1 => painter.extend(Shape::dashed_line(&points, stroke, 7.0, 5.0)),
        2 => painter.extend(Shape::dashed_line(&points, stroke, stroke.width.max(1.0), 3.0)),
        _ => {
            painter.add(Shape::line(points, stroke));
        }
    }
}

/// The person's width, or the standard one.
pub fn width(set: f32, standard: f32) -> f32 {
    if set > 0.0 { set } else { standard }
}

/// A level line across `x`, styled.
fn across(p: &egui::Painter, x: std::ops::RangeInclusive<f32>, y: f32, stroke: Stroke, dash: u8) {
    stroked(p, vec![pos2(*x.start(), y), pos2(*x.end(), y)], stroke, dash);
}

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Premium, equilibrium and discount shading with strong and weak extremes.
pub fn zones(a: &Area, r: Range, from_x: f32, y: impl Fn(f64) -> f32, items: [(Item, f32); 4]) {
    let span = r.top - r.bottom;
    let mid = (r.top + r.bottom) / 2.0;
    let x = from_x.max(a.main.left());
    let right = a.main.right();
    let bands = [("Premium", r.top, r.top - 0.08 * span), ("Equilibrium", mid + 0.035 * span, mid - 0.035 * span), ("Discount", r.bottom + 0.08 * span, r.bottom)];
    for ((name, hi, lo), (item, fade)) in bands.into_iter().zip(items) {
        if fade <= 0.0 {
            continue;
        }
        let mut p = a.painter.clone();
        p.multiply_opacity(fade);
        let band = Rect::from_x_y_ranges(x..=right, y(hi)..=y(lo));
        p.rect_filled(band, 0.0, rgb(item.color).gamma_multiply(0.22));
        if item.label {
            p.text(band.center(), Align2::CENTER_CENTER, name, mono(11.0), a.pal.ink);
        }
    }
    let (item, fade) = items[3];
    if fade > 0.0 {
        let mut p = a.painter.clone();
        p.multiply_opacity(fade);
        let (high, low) = if r.bearish { ("Strong high", "Weak low") } else { ("Weak high", "Strong low") };
        for (name, at, above) in [(high, r.top, -1.0), (low, r.bottom, 1.0)] {
            across(&p, x..=right, y(at), Stroke::new(width(item.width, 1.2), rgb(item.color)), item.dash);
            if item.label {
                p.text(pos2(right - 60.0, y(at) + 8.0 * above), Align2::CENTER_CENTER, name, mono(11.0), rgb(item.color));
            }
        }
    }
}

/// Fibonacci as TradingView draws it: a solid line per level with a tinted band
/// below it, `ratio(price)` on each line, and a dashed line through the swing
/// points. Levels run from the first swing point to the price axis.
pub fn fib(a: &Area, swing: &[egui::Pos2], end: f32, price_at: impl Fn(f64) -> f64, levels: &[Level], y: impl Fn(f64) -> f32, style: &FibStyle, labels: bool, fade: f32) {
    let Some(first) = swing.first() else { return };
    let mut p = a.painter.clone();
    p.multiply_opacity(fade);
    let x = if style.extend_left { a.main.left() } else { first.x.max(a.main.left()) };
    let right = if style.extend_right { a.main.right() } else { end.max(x).min(a.main.right()) };
    let mut prev: Option<f32> = None;
    let mut written = f32::NAN;
    for level in levels {
        let v = price_at(level.ratio);
        let at = y(v);
        if !at.is_finite() {
            return;
        }
        let color = rgb(level.color);
        if let (Some(before), true) = (prev, style.fill) {
            p.rect_filled(Rect::from_x_y_ranges(x..=right, before.min(at)..=before.max(at)), 0.0, color.gamma_multiply(0.14));
        }
        across(&p, x..=right, at, Stroke::new(width(level.width, 1.0), color), level.dash);
        // A label that would sit on the one before is left out.
        if labels && !((at - written).abs() < 13.0) {
            let (spot, side) = if style.left { (x + 8.0, Align2::LEFT_BOTTOM) } else { (right - 6.0, Align2::RIGHT_BOTTOM) };
            p.text(pos2(spot, at - 1.0), side, style.label(level.ratio, &price(v)), mono(11.0), color);
            written = at;
        }
        prev = Some(at);
    }
    for w in swing.windows(2).filter(|_| style.trend) {
        p.extend(Shape::dashed_line(w, Stroke::new(1.0, rgb([120, 123, 134])), 5.0, 4.0));
    }
}

/// Named support and resistance lines; returns their axis tags.
pub fn levels(a: &Area, values: [Option<f64>; 7], y: impl Fn(f64) -> f32, items: [(Item, f32); 3]) -> Vec<Tag> {
    let mut out = Vec::new();
    for (k, (name, v)) in LEVEL_NAMES.iter().zip(values).enumerate() {
        let (item, fade) = items[match k {
            0..=2 => 0,
            3 => 1,
            _ => 2,
        }];
        let Some(v) = v.filter(|_| fade > 0.0) else { continue };
        let at = y(v);
        if at < a.main.top() || at > a.main.bottom() {
            continue;
        }
        let mut p = a.painter.clone();
        p.multiply_opacity(fade);
        let color = rgb(item.color);
        let line = Stroke::new(width(item.width, if k == 3 { 3.0 } else { 2.0 }), color);
        if item.label {
            // The line breaks around its name.
            let g = p.layout_no_wrap(name.to_uppercase(), bold(14.0), color);
            let mid = a.main.left() + a.main.width() * 0.5;
            let half = g.size().x / 2.0 + 26.0;
            across(&p, a.main.left()..=mid - half, at, line, item.dash);
            across(&p, mid + half..=a.main.right(), at, line, item.dash);
            for side in [-1.0, 1.0] {
                let c = pos2(mid + side * (g.size().x / 2.0 + 13.0), at);
                let d = 4.0;
                p.add(Shape::convex_polygon(vec![c - vec2(d, 0.0), c - vec2(0.0, d), c + vec2(d, 0.0), c + vec2(0.0, d)], color, Stroke::NONE));
            }
            p.galley(pos2(mid - g.size().x / 2.0, at - g.size().y / 2.0), g, color);
        } else {
            across(&p, a.main.left()..=a.main.right(), at, line, item.dash);
        }
        out.push(Tag { y: at, text: price(v), fill: color.gamma_multiply(fade), ink: Color32::WHITE });
    }
    out
}

/// Yesterday's prices and every level, the way a hand-kept sheet lists them.
pub fn pivot_table(a: &Area, d: Bar, values: [Option<f64>; 7], fade: f32) {
    let pal = a.pal;
    let day = [("Open", d.o), ("High", d.h), ("Low", d.l), ("Close", d.c)].map(|(n, v)| (n, Some(v), pal.ink));
    let names = ["R3", "R2", "R1", "PP", "S1", "S2", "S3"];
    let rows = day.into_iter().chain(names.into_iter().zip(values).map(|(n, v)| (n, v, if n == "PP" { pal.accent } else if n.starts_with('R') { pal.down } else { pal.up })));
    let (w, h) = (138.0, 15.0);
    let size = vec2(w, h * 12.0 + 12.0);
    // A small chart has no room for it.
    if a.main.width() < w * 2.0 || a.main.height() < size.y + 40.0 {
        return;
    }
    let mut p = a.painter.clone();
    p.multiply_opacity(fade);
    let r = Rect::from_min_size(pos2(a.main.right() - w - 8.0, a.main.top() + 8.0), size);
    p.rect_filled(r, 6.0, pal.panel2.gamma_multiply(0.92));
    p.text(r.min + vec2(8.0, 6.0), Align2::LEFT_TOP, "YESTERDAY", bold(11.0), pal.mute);
    for (i, (name, v, color)) in rows.enumerate() {
        let y = r.top() + 6.0 + h * (i as f32 + 1.0);
        p.text(pos2(r.left() + 8.0, y), Align2::LEFT_TOP, name, bold(11.0), color);
        p.text(pos2(r.right() - 8.0, y), Align2::RIGHT_TOP, v.map(price).unwrap_or_default(), mono(11.0), pal.ink);
    }
}

/// A filled price box such as an order block, or a thin structure line.
/// A price level from x to x: a line, its label and price just above its left end, and,
/// when `fill_to` is given, a light band up or down to the level before (TradingView's
/// Auto Fib and Pivot Points look).
pub fn level(painter: &egui::Painter, x: std::ops::RangeInclusive<f32>, y: f32, fill_to: Option<f32>, color: Color32, label: &str, line: (f32, u8)) {
    let (l, r) = (x.start().max(painter.clip_rect().left()), *x.end());
    if r < l {
        return;
    }
    if let Some(other) = fill_to {
        painter.rect_filled(Rect::from_x_y_ranges(l..=r, other.min(y)..=other.max(y)), 0.0, color.gamma_multiply(0.15));
    }
    across(painter, l..=r, y, Stroke::new(width(line.0, 1.0), color), line.1);
    if !label.is_empty() {
        painter.text(pos2(l + 8.0, y - 1.0), Align2::LEFT_BOTTOM, label, mono(11.0), color);
    }
}

pub fn zone(painter: &egui::Painter, r: Rect, color: Color32, label: &str, line: (f32, u8)) {
    // An empty label draws the shape alone.
    if r.height() < 0.5 {
        across(painter, r.left()..=r.right(), r.center().y, Stroke::new(width(line.0, 1.0), color.gamma_multiply(0.8)), line.1);
        painter.text(r.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, label, mono(11.0), color);
    } else {
        painter.rect_filled(r, 0.0, color.gamma_multiply(0.24));
        // A box has a border only when one was asked for.
        if line.0 > 0.0 || line.1 > 0 {
            for (a, b) in [(r.left_top(), r.right_top()), (r.left_bottom(), r.right_bottom()), (r.left_top(), r.left_bottom()), (r.right_top(), r.right_bottom())] {
                stroked(painter, vec![a, b], Stroke::new(width(line.0, 1.0), color), line.1);
            }
        }
        painter.text(r.right_center() - vec2(4.0, 0.0), Align2::RIGHT_CENTER, label, mono(11.0), color);
    }
}

pub fn watermark(a: &Area, title: &str, under: &str, ink: Color32, fade: f32) {
    let size = (a.main.width() / 11.0).clamp(22.0, 72.0);
    let color = ink.gamma_multiply(0.16 * fade);
    let c = a.main.center();
    a.painter.text(c, Align2::CENTER_BOTTOM, title, FontId { size, ..bold(size) }, color);
    a.painter.text(c + vec2(0.0, 6.0), Align2::CENTER_TOP, under, bold(size * 0.5), color);
}
