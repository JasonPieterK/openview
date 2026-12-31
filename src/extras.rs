//! Painting of the chart extras: zones, Fibonacci, key levels, tags and watermark.

use crate::canvas::label as price;
use crate::theme::{bold, mono, Palette};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Shape, Stroke};
use openview::core::Bar;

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
    /// Written beside the axis, in the chart; empty for none.
    pub name: String,
    pub fill: Color32,
    pub ink: Color32,
}

/// The price scale its labels are drawn on.
#[derive(Clone, Copy)]
pub struct Axis {
    pub rect: Rect,
    /// It stands left of the chart.
    pub left: bool,
    pub size: f32,
    /// Labels that would overlap move apart.
    pub apart: bool,
}

impl Axis {
    /// Where a scale number goes, and by which side.
    pub fn number(&self, y: f32) -> (egui::Pos2, Align2) {
        if self.left { (pos2(self.rect.right() - 6.0, y), Align2::RIGHT_CENTER) } else { (pos2(self.rect.left() + 6.0, y), Align2::LEFT_CENTER) }
    }
    /// The box of a label `size` large, with its top at `top`.
    pub fn place(&self, top: f32, size: egui::Vec2) -> Rect {
        let x = if self.left { self.rect.right() - size.x } else { self.rect.left() };
        Rect::from_min_size(pos2(x, top), size)
    }
}

/// Draw axis labels, pushing apart the ones that would overlap and keeping all of them
/// between `top` and `bottom`: the price pane's own axis.
pub fn tags(painter: &egui::Painter, axis: Axis, mut list: Vec<Tag>, top: f32, bottom: f32) {
    list.retain(|t| t.y > top - 9.0 && t.y < bottom + 9.0);
    list.sort_by(|a, b| a.y.total_cmp(&b.y));
    // Two indicators with the same level write it once.
    list.dedup_by(|a, b| a.text == b.text && a.name == b.name);
    let font = mono(axis.size);
    let drawn: Vec<_> = list.iter().map(|t| painter.layout_no_wrap(t.text.clone(), font.clone(), t.ink)).collect();
    let row = axis.size + 7.0;
    let high: Vec<f32> = drawn.iter().map(|g| (g.size().y + 4.0).max(row)).collect();
    let wanted: Vec<f32> = list.iter().map(|t| t.y - row / 2.0).collect();
    let at = if axis.apart { places(&wanted, &high, top, bottom) } else { wanted.iter().map(|y| Some(*y)).collect() };
    for ((t, g), (at, h)) in list.iter().zip(drawn).zip(at.into_iter().zip(&high)) {
        let Some(at) = at else { continue };
        let r = axis.place(at, vec2(g.size().x + 10.0, *h));
        if !t.text.is_empty() {
            painter.rect_filled(r, 3.0, t.fill);
            painter.galley(pos2(r.left() + 5.0, r.center().y - g.size().y / 2.0), g, t.ink);
        }
        if !t.name.is_empty() {
            let g = painter.layout_no_wrap(t.name.clone(), font.clone(), t.ink);
            let size = vec2(g.size().x + 10.0, row);
            let x = if axis.left { axis.rect.right() + 2.0 } else { axis.rect.left() - 2.0 - size.x };
            let r = Rect::from_min_size(pos2(x, at), size);
            painter.rect_filled(r, 3.0, t.fill);
            painter.galley(pos2(r.left() + 5.0, r.center().y - g.size().y / 2.0), g, t.ink);
        }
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

pub fn watermark(a: &Area, title: &str, under: &str, ink: Color32, alpha: f32) {
    let size = (a.main.width() / 11.0).clamp(22.0, 72.0);
    let color = ink.gamma_multiply(alpha);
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
