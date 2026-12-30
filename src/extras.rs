//! Painting of the chart extras: zones, Fibonacci, key levels, tags and watermark.

use crate::chart::price;
use crate::theme::{bold, mono, ui_font, Palette};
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

/// Draw axis labels, pushing apart the ones that would overlap and keeping all of them
/// between `top` and `bottom`: the price pane's own axis.
pub fn tags(painter: &egui::Painter, x: f32, mut list: Vec<Tag>, top: f32, bottom: f32) {
    list.retain(|t| t.y > top - 9.0 && t.y < bottom + 9.0);
    list.sort_by(|a, b| a.y.total_cmp(&b.y));
    // Two indicators with the same level write it once.
    list.dedup_by(|a, b| a.text == b.text);
    let drawn: Vec<_> = list.iter().map(|t| painter.layout_no_wrap(t.text.clone(), mono(11.0), t.ink)).collect();
    let high: Vec<f32> = drawn.iter().map(|g| (g.size().y + 4.0).max(18.0)).collect();
    let wanted: Vec<f32> = list.iter().map(|t| t.y - 9.0).collect();
    for ((t, g), (at, h)) in list.iter().zip(drawn).zip(places(&wanted, &high, top, bottom).into_iter().zip(&high)) {
        let Some(at) = at else { continue };
        let r = Rect::from_min_size(pos2(x, at), vec2(g.size().x + 10.0, *h));
        painter.rect_filled(r, 3.0, t.fill);
        painter.galley(pos2(r.left() + 5.0, r.center().y - g.size().y / 2.0), g, t.ink);
    }
}

/// Tops for boxes wanted at `wanted` (top to bottom), `high` tall: none over another, all
/// inside `top..bottom`. When they cannot all fit, the highest ones are left out.
fn places(wanted: &[f32], high: &[f32], top: f32, bottom: f32) -> Vec<Option<f32>> {
    let mut floor = top;
    let mut at: Vec<f32> = wanted
        .iter()
        .zip(high)
        .map(|(&w, &h)| {
            let y = w.max(floor);
            floor = y + h + 1.0;
            y
        })
        .collect();
    let mut ceiling = bottom;
    for (y, &h) in at.iter_mut().zip(high).rev() {
        *y = y.min(ceiling - h);
        ceiling = *y - 1.0;
    }
    at.into_iter().map(|y| (y >= top - 0.01).then_some(y)).collect()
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
/// `tag_x`: where right-hand labels start (past the newest bar, as TradingView's
/// "Right" labels); without it they end at the right edge.
#[allow(clippy::too_many_arguments)]
pub fn fib(a: &Area, swing: &[egui::Pos2], end: f32, price_at: impl Fn(f64) -> f64, levels: &[Level], y: impl Fn(f64) -> f32, style: &FibStyle, labels: bool, fade: f32, tag_x: Option<f32>) {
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
        // One colour, as on the person's TradingView chart, unless they want the level colours.
        let color = if style.plain { a.pal.ink } else { rgb(level.color) };
        if let (Some(before), true) = (prev, style.fill) {
            // The fill keeps each level's own colour, also when the lines are one colour.
            p.rect_filled(Rect::from_x_y_ranges(x..=right, before.min(at)..=before.max(at)), 0.0, rgb(level.color).gamma_multiply(0.14));
        }
        across(&p, x..=right, at, Stroke::new(width(level.width, 1.0), color), level.dash);
        // A label that would sit on the one before is left out.
        if labels && !((at - written).abs() < 13.0) {
            let g = p.layout_no_wrap(style.label(level.ratio, &price(v)), ui_font(12.0), color);
            // Past the newest candle where the whole label fits there, else at the right end.
            let (spot, side) = match (style.left, tag_x) {
                (true, _) => (x + 8.0, Align2::LEFT_BOTTOM),
                (false, Some(t)) if t.max(x + 8.0) + g.size().x + 4.0 < a.main.right() => (t.max(x + 8.0), Align2::LEFT_BOTTOM),
                _ => (right - 6.0, Align2::RIGHT_BOTTOM),
            };
            let r = side.anchor_size(pos2(spot, at - 1.0), g.size());
            p.galley(r.min, g, color);
            written = at;
        }
        prev = Some(at);
    }
    for w in swing.windows(2).filter(|_| style.trend) {
        p.extend(Shape::dashed_line(w, Stroke::new(1.0, rgb([120, 123, 134])), 5.0, 4.0));
    }
}

/// Named support and resistance lines from `from` to the price axis; returns their axis tags.
pub fn levels(a: &Area, from: f32, values: [Option<f64>; 7], y: impl Fn(f64) -> f32, items: [(Item, f32); 3], lines: &mut Vec<LevelLine>) -> Vec<Tag> {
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
        let color = rgb(item.color).gamma_multiply(fade);
        lines.push(LevelLine {
            x: from,
            y: at,
            name: if item.label { name.to_uppercase() } else { String::new() },
            ink: color,
            diamond: color,
            line: Stroke::new(width(item.width, if k == 3 { 3.0 } else { 2.0 }), color),
            dash: item.dash,
        });
        out.push(Tag { y: at, text: price(v), fill: color, ink: Color32::WHITE });
    }
    out
}

/// A level line that runs to the price axis, with the name written in it.
pub struct LevelLine {
    /// Where the line starts.
    pub x: f32,
    pub y: f32,
    /// Empty draws the line alone.
    pub name: String,
    pub ink: Color32,
    pub diamond: Color32,
    pub line: Stroke,
    pub dash: u8,
}

/// A level's name, laid out and waiting to be painted over the candles.
pub struct Name {
    text: std::sync::Arc<egui::Galley>,
    /// The words, without the diamonds beside them.
    at: Rect,
    ink: Color32,
    diamond: Color32,
}

/// Room on each side of a name, for its diamond.
const NAME_SIDE: f32 = 24.0;

/// Draws the lines, each with a gap where a name stands, and returns the names. A name
/// ("◆ RESISTANCE #1 ◆", bold italic capitals as on the person's TradingView chart) sits in
/// the middle of the part of its line that is in view, so it stays centred while the chart
/// moves and zooms. Levels too close to be read apart share one name.
pub fn level_lines(p: &egui::Painter, view: Rect, mut list: Vec<LevelLine>) -> Vec<Name> {
    list.retain(|l| l.x < view.right());
    list.sort_by(|a, b| a.y.total_cmp(&b.y));
    let named: Vec<&LevelLine> = list.iter().filter(|l| !l.name.is_empty()).collect();
    let mut names: Vec<Name> = Vec::new();
    for group in named.chunk_by(|a, b| b.y - a.y < NAME_H) {
        let y = group.iter().map(|g| g.y).sum::<f32>() / group.len() as f32;
        // The pivot's colour leads where it is one of them.
        let lead = group.iter().find(|g| g.name.starts_with("PIVOT")).unwrap_or(&group[0]);
        let left = group.iter().map(|g| g.x).fold(f32::MAX, f32::min).max(view.left());
        let all: Vec<&str> = group.iter().map(|g| g.name.as_str()).collect();
        // The joined name, or only the leading one where that is too long.
        for text in [joined(&all), lead.name.clone()] {
            let mut job = egui::text::LayoutJob::default();
            job.append(&text, 0.0, egui::TextFormat { font_id: bold(15.0), color: lead.ink, italics: true, ..Default::default() });
            let text = p.layout_job(job);
            if text.size().x + 2.0 * NAME_SIDE > view.right() - left {
                continue;
            }
            let at = Rect::from_center_size(pos2((left + view.right()) / 2.0, y), text.size());
            names.push(Name { text, at, ink: lead.ink, diamond: lead.diamond });
            break;
        }
    }
    for l in &list {
        let mut from = l.x.max(view.left());
        // One name at most lies on a line: they are kept a name's height apart.
        if let Some(n) = names.iter().find(|n| (n.at.center().y - l.y).abs() < NAME_H / 2.0 && n.at.right() + NAME_SIDE > from) {
            if n.at.left() - NAME_SIDE > from {
                across(p, from..=n.at.left() - NAME_SIDE, l.y, l.line, l.dash);
            }
            from = n.at.right() + NAME_SIDE;
        }
        across(p, from..=view.right(), l.y, l.line, l.dash);
    }
    names
}

/// The names themselves: no box behind them.
pub fn level_names(p: &egui::Painter, names: Vec<Name>) {
    for n in names {
        for x in [n.at.left() - 13.0, n.at.right() + 13.0] {
            let (c, d) = (pos2(x, n.at.center().y), 4.5);
            p.add(Shape::convex_polygon(vec![c - vec2(d, 0.0), c - vec2(0.0, d), c + vec2(d, 0.0), c + vec2(0.0, d)], n.diamond, Stroke::NONE));
        }
        p.galley(n.at.min, n.text, n.ink);
    }
}

/// How close two level names may be before they are joined.
const NAME_H: f32 = 17.0;

/// "RESISTANCE #2 · #1 · PIVOT POINT": each name once, a repeated first word once.
fn joined(names: &[&str]) -> String {
    let mut seen: Vec<&str> = Vec::new();
    let mut out: Vec<&str> = Vec::new();
    let mut word = "";
    for &name in names {
        if seen.contains(&name) {
            continue;
        }
        seen.push(name);
        match name.split_once(' ') {
            Some((first, number)) if first == word && number.starts_with('#') => out.push(number),
            split => {
                word = split.map_or("", |s| s.0);
                out.push(name);
            }
        }
    }
    out.join(" · ")
}

/// A break of structure as LuxAlgo draws it: a line from the swing point to the breaking
/// bar and "BOS" or "CHoCH" at its middle, above a rising break and below a falling one.
/// Internal breaks are dashed and written smaller.
#[allow(clippy::too_many_arguments)]
pub fn structure_break(p: &egui::Painter, x: std::ops::RangeInclusive<f32>, y: f32, ink: Color32, label: &str, minor: bool, up: bool, set_width: f32) {
    let line = Stroke::new(width(set_width, if minor { 1.0 } else { 1.6 }), ink);
    across(p, x.clone(), y, line, if minor { 1 } else { 0 });
    let mid = (*x.start() + *x.end()) / 2.0;
    let (at, align) = if up { (y - 1.0, Align2::CENTER_BOTTOM) } else { (y + 1.0, Align2::CENTER_TOP) };
    p.text(pos2(mid, at), align, label, ui_font(if minor { 11.0 } else { 13.0 }), ink);
}

/// The narrowest price pane the pivot table is drawn on.
const TABLE_FROM: f32 = 580.0;

/// Yesterday's prices and every level, the way a hand-kept sheet lists them.
pub fn pivot_table(a: &Area, d: Bar, values: [Option<f64>; 7], fade: f32) {
    let pal = a.pal;
    let day = [("Open", d.o), ("High", d.h), ("Low", d.l), ("Close", d.c)].map(|(n, v)| (n, Some(v), pal.ink));
    let names = ["R3", "R2", "R1", "PP", "S1", "S2", "S3"];
    let rows = day.into_iter().chain(names.into_iter().zip(values).map(|(n, v)| (n, v, if n == "PP" { pal.accent } else if n.starts_with('R') { pal.down } else { pal.up })));
    let (w, h) = (138.0, 15.0);
    let size = vec2(w, h * 12.0 + 12.0);
    // A narrow chart has no room for it: it would lie over the title and the indicator names.
    if a.main.width() < TABLE_FROM || a.main.height() < size.y * 1.5 {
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

#[cfg(test)]
mod tests {
    use super::{joined, places};

    #[test]
    fn tags_stay_in_the_price_pane_and_apart() {
        // Five boxes wanted at the very bottom of a pane from 0 to 100.
        let at = places(&[88.0, 90.0, 92.0, 94.0, 96.0], &[18.0; 5], 0.0, 100.0);
        let shown: Vec<f32> = at.iter().flatten().copied().collect();
        assert_eq!(shown.len(), 5);
        assert!(shown.windows(2).all(|w| w[1] - w[0] >= 18.0));
        assert!(shown.iter().all(|&y| y >= 0.0 && y + 18.0 <= 100.0));
        // More than fit: the highest are left out, none runs over an edge.
        let at = places(&[50.0; 8], &[18.0; 8], 0.0, 100.0);
        assert_eq!(at.iter().flatten().count(), 5);
        assert!(at.iter().flatten().all(|&y| y >= 0.0 && y + 18.0 <= 100.0));
    }

    #[test]
    fn close_levels_share_a_name() {
        assert_eq!(joined(&["RESISTANCE #2", "RESISTANCE #1", "PIVOT POINT", "PIVOT POINT"]), "RESISTANCE #2 · #1 · PIVOT POINT");
        assert_eq!(joined(&["SUPPORT #1", "SUPPORT #1"]), "SUPPORT #1");
    }
}
