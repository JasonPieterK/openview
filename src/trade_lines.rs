//! Open positions on a chart: entry, stop and target lines with their money, thinner as
//! they grow in number. Ones that would lie on each other share a line and a tag, which
//! opens into a list.

use crate::app::trade::{cash, gain_at, lots, Ask};
use crate::canvas::label as price;
use crate::chart::Trade;
use crate::theme::{mono, ui_font, Palette};
use eframe::egui::{self, pos2, vec2, Align2, CursorIcon, Pos2, Rect, Sense, Stroke};
use egui_phosphor::regular as icon;
use openview::mt5::Position;

/// Tags are this high, and lines closer than `NEAR` share one.
const TAG: f32 = 18.0;
const NEAR: f32 = 20.0;
/// Room for the arrow on a shared tag.
const ARROW: f32 = 12.0;

pub struct Place<'a> {
    pub painter: &'a egui::Painter,
    pub pal: Palette,
    /// The price pane without its axis.
    pub main: Rect,
    pub index: usize,
    /// No room for prices on the tags.
    pub narrow: bool,
    pub set: openview::chart_set::TradingSet,
    /// Where the tags end: left of the plus button, when that is on.
    pub right: f32,
}

/// What a position has won, as the settings say it: money, percent of the price, or both.
fn gained(all: &[&Position], total: f64, currency: &str, way: u8) -> String {
    let volume: f64 = all.iter().map(|p| p.volume).sum();
    let percent = all.iter().map(|p| (p.now / p.open - 1.0) * if p.buy { 100.0 } else { -100.0 } * p.volume).sum::<f64>() / volume.max(1e-9);
    match way {
        1 => format!("{percent:+.2}%"),
        2 => format!("{} ({percent:+.2}%)", cash(total, currency)),
        _ => cash(total, currency),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    Entry,
    Stop,
    Target,
}
impl Kind {
    const ALL: [Kind; 3] = [Kind::Entry, Kind::Stop, Kind::Target];
    fn value(self, p: &Position) -> f64 {
        match self {
            Kind::Entry => p.open,
            Kind::Stop => p.sl,
            Kind::Target => p.tp,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Kind::Entry => "",
            Kind::Stop => "SL",
            Kind::Target => "TP",
        }
    }
}

/// Positions whose lines are drawn as one.
struct Group<'a> {
    kind: Kind,
    all: Vec<&'a Position>,
    y: f32,
}

/// A line the person is dragging: what it was when they took hold of it, and where it is.
#[derive(Clone)]
struct Held {
    kind: Kind,
    tickets: Vec<u64>,
    y: f32,
}

/// The group whose list is open.
#[derive(Clone)]
struct Open {
    kind: Kind,
    tickets: Vec<u64>,
    /// Opened by a press, so it stays until the next one elsewhere.
    pinned: bool,
}

/// Indices of heights joined until no two groups are closer than `near`; the groups run
/// from top to bottom with their middle.
fn joined(ys: &[f32], near: f32) -> Vec<(Vec<usize>, f32)> {
    let mut out: Vec<(Vec<usize>, f32)> = ys.iter().enumerate().map(|(i, &y)| (vec![i], y)).collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    loop {
        let gap = |i: usize| out[i + 1].1 - out[i].1;
        let Some(i) = (0..out.len().saturating_sub(1)).min_by(|&a, &b| gap(a).total_cmp(&gap(b))).filter(|&i| gap(i) < near) else { return out };
        let (more, y) = out.remove(i + 1);
        let (a, b) = (out[i].0.len() as f32, more.len() as f32);
        out[i].1 = (out[i].1 * a + y * b) / (a + b);
        out[i].0.extend(more);
    }
}

/// Width and strength of a line among `count` open positions: full up to 3, least from 20.
fn weight(count: usize) -> (f32, f32) {
    let k = ((count as f32 - 3.0) / 17.0).clamp(0.0, 1.0);
    (1.2 - 0.7 * k, 1.0 - 0.6 * k)
}

/// The rects of tags `sizes` wide at heights `ys`, right-aligned at `right`: one that would
/// cover an earlier one moves left of it.
fn columns(ys: &[f32], sizes: &[f32], right: f32) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for (&y, &w) in ys.iter().zip(sizes) {
        let mut r = Rect::from_min_size(pos2(right - w, y - TAG / 2.0), vec2(w, TAG));
        while let Some(o) = out.iter().find(|o| o.expand2(vec2(3.0, 0.0)).intersects(r)) {
            r = r.translate(vec2(o.left() - 4.0 - r.right(), 0.0));
        }
        out.push(r);
    }
    out
}

/// What all of them win at `level`, in the account's money. None until the terminal has valued the symbol.
fn money(all: &[&Position], per_unit: f64, level: impl Fn(&Position) -> f64) -> Option<f64> {
    (per_unit > 0.0).then(|| all.iter().map(|p| gain_at(p.open, p.buy, p.volume, per_unit, level(p))).sum())
}

/// "3 Buy", or "5 trades" when both ways are among them.
fn count(all: &[&Position]) -> String {
    let side = |b: bool| if b { "Buy" } else { "Sell" };
    match all {
        [one] => side(one.buy).to_string(),
        [first, rest @ ..] if rest.iter().all(|p| p.buy == first.buy) => format!("{} {}", all.len(), side(first.buy)),
        _ => format!("{} trades", all.len()),
    }
}

/// The words on a tag; `moved` is the price it is being dragged to.
fn words(g: &Group, t: &Trade, narrow: bool, way: u8, moved: Option<f64>) -> String {
    let result = |v: f64| cash(v, &t.currency);
    if g.kind == Kind::Entry {
        let volume: f64 = g.all.iter().map(|p| p.volume).sum();
        let total: f64 = g.all.iter().map(|p| p.profit + p.swap).sum();
        return format!("{} {}   {}", count(&g.all), lots(volume), gained(&g.all, total, &t.currency, way));
    }
    let many = if g.all.len() > 1 { format!(" ×{}", g.all.len()) } else { String::new() };
    let first = g.kind.value(g.all[0]);
    // One price only where they all share it.
    let at = moved.or(g.all.iter().all(|p| g.kind.value(p) == first).then_some(first));
    let gain = money(&g.all, t.per_unit, |p| moved.unwrap_or(g.kind.value(p)));
    let parts: Vec<String> = at.filter(|_| !narrow || gain.is_none()).map(price).into_iter().chain(gain.map(result)).collect();
    format!("{}{many} {}", g.kind.name(), parts.join(" · "))
}

/// Which stop an entry line dragged to `to` sets: the target on the winning side.
fn pulled(buy: bool, open: f64, to: f64) -> Kind {
    if (to > open) == buy { Kind::Target } else { Kind::Stop }
}

pub fn show(ui: &mut egui::Ui, at: &Place, t: &Trade, y: impl Fn(f64) -> f32, value: impl Fn(f32) -> f64) -> Option<Ask> {
    let ctx = ui.ctx().clone();
    let (pal, main) = (at.pal, at.main);
    let id = egui::Id::unique(("trade-lines", at.index));
    let mut ask = None;
    let held: Option<Held> = ctx.data(|d| d.get_temp(id.with("held")));
    let mut groups: Vec<Group> = Vec::new();
    for kind in Kind::ALL {
        let is_held = |p: &Position| held.as_ref().is_some_and(|h| h.kind == kind && h.tickets.contains(&p.ticket));
        let set: Vec<&Position> = t.positions.iter().filter(|p| kind.value(p) > 0.0).collect();
        let moving: Vec<&Position> = set.iter().copied().filter(|p| is_held(p)).collect();
        if let (Some(h), false) = (&held, moving.is_empty()) {
            groups.push(Group { kind, all: moving, y: h.y });
        }
        let still: Vec<(&Position, f32)> = set.into_iter().filter(|p| !is_held(p)).map(|p| (p, y(kind.value(p)))).filter(|p| main.y_range().contains(p.1)).collect();
        let ys: Vec<f32> = still.iter().map(|s| s.1).collect();
        groups.extend(joined(&ys, NEAR).into_iter().map(|(who, y)| Group { kind, all: who.into_iter().map(|i| still[i].0).collect(), y }));
    }
    let (thin, faint) = weight(t.positions.len());
    let color = |k: Kind| match k {
        Kind::Entry => pal.accent,
        Kind::Stop => pal.down,
        Kind::Target => pal.up,
    };
    let mut open: Option<Open> = ctx.data(|d| d.get_temp(id.with("open")));
    let is_open = |open: &Option<Open>, g: &Group| g.all.len() > 1 && open.as_ref().is_some_and(|o| o.kind == g.kind && g.all.iter().any(|p| o.tickets.contains(&p.ticket)));

    // The lines first, so that no line runs over a tag.
    let start = if at.set.full { main.left() } else { main.right() - main.width() * 0.3 };
    let mut moved: Vec<Option<(Kind, f64)>> = Vec::new();
    for g in &groups {
        let first = g.all.iter().map(|p| p.ticket).min().unwrap_or(0);
        let same_side = g.all.iter().all(|p| p.buy == g.all[0].buy);
        let line = Rect::from_x_y_ranges(start.max(main.left() + 180.0)..=main.right(), g.y - 5.0..=g.y + 5.0);
        // An entry line pulls out a stop or a target, which buys and sells do not share.
        let grip = g.kind != Kind::Entry || same_side;
        let res = ui.interact(line, id.with((g.kind, first)), if grip { Sense::drag() } else { Sense::hover() });
        let dragging = held.as_ref().is_some_and(|h| h.kind == g.kind && h.tickets.iter().any(|x| *x == first));
        let average = g.all.iter().map(|p| p.open * p.volume).sum::<f64>() / g.all.iter().map(|p| p.volume).sum::<f64>().max(1e-9);
        let to = value(g.y);
        let becomes = if g.kind == Kind::Entry { pulled(g.all[0].buy, average, to) } else { g.kind };
        moved.push(dragging.then_some((becomes, to)));
        if grip && (res.hovered() || res.dragged()) {
            ctx.set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if res.dragged() {
            if let Some(p) = res.interact_pointer_pos() {
                let tickets = g.all.iter().map(|p| p.ticket).collect();
                ctx.data_mut(|d| d.insert_temp(id.with("held"), Held { kind: g.kind, tickets, y: p.y.clamp(main.top(), main.bottom()) }));
            }
        }
        if res.drag_stopped() {
            ctx.data_mut(|d| d.remove::<Held>(id.with("held")));
            let (sl, tp) = if becomes == Kind::Stop { (Some(to), None) } else { (None, Some(to)) };
            ask = Some(match g.all[..] {
                [p] => Ask::Modify { ticket: p.ticket, sl: sl.unwrap_or(p.sl), tp: tp.unwrap_or(p.tp) },
                _ => Ask::Stops { tickets: g.all.iter().map(|p| p.ticket).collect(), sl, tp },
            });
        }
        let lit = res.hovered() || dragging;
        let ink = color(if dragging { becomes } else { g.kind });
        let across = |y: f32, stroke: Stroke| _ = at.painter.line_segment([pos2(start, y), pos2(main.right(), y)], stroke);
        if is_open(&open, g) {
            // Opened: each one at its own price.
            for p in &g.all {
                across(y(g.kind.value(p)), Stroke::new(thin, ink));
            }
        } else {
            across(g.y, if lit { Stroke::new(1.8, ink) } else { Stroke::new(thin, ink.gamma_multiply(faint)) });
        }
    }
    // A drag whose position has closed meanwhile is over.
    if held.is_some() && ask.is_none() && !ctx.input(|i| i.pointer.any_down()) {
        ctx.data_mut(|d| d.remove::<Held>(id.with("held")));
    }

    let texts: Vec<_> = groups
        .iter()
        .zip(&moved)
        .map(|(g, to)| {
            let text = match to {
                Some((kind, to)) => words(&Group { kind: *kind, all: g.all.clone(), y: g.y }, t, at.narrow, at.set.result, Some(*to)),
                None => words(g, t, at.narrow, at.set.result, None),
            };
            at.painter.layout_no_wrap(text, mono(11.0), pal.panel)
        })
        .collect();
    let ys: Vec<f32> = groups.iter().map(|g| g.y).collect();
    let buttons = TAG + if at.set.reverse { TAG + 3.0 } else { 0.0 };
    // The close button is part of a single entry's tag; the others end in line with it.
    let sizes: Vec<f32> = texts.iter().zip(&groups).map(|(text, g)| text.size().x + 14.0 + buttons + if g.all.len() > 1 { ARROW } else { 0.0 }).collect();
    let pointer = ctx.input(|i| i.pointer.hover_pos()).filter(|p| main.contains(*p));
    let spots = columns(&ys, &sizes, at.right - 8.0);
    let mut list: Option<(usize, Rect)> = None;
    for (k, ((g, text), spot)) in groups.iter().zip(texts).zip(spots).enumerate() {
        let tag = Rect::from_min_max(spot.min, pos2(spot.right() - buttons - 4.0, spot.bottom()));
        let first = g.all.iter().map(|p| p.ticket).min().unwrap_or(0);
        let fill = color(moved[k].map_or(g.kind, |m| m.0));
        at.painter.rect_filled(tag, 3.0, fill);
        at.painter.galley(pos2(tag.right() - 5.0 - text.size().x, tag.center().y - text.size().y / 2.0), text.clone(), pal.panel);
        if g.all.len() > 1 {
            // An arrow that points at the list while it is open.
            let c = pos2(tag.left() + 9.0, tag.center().y);
            let tip = if is_open(&open, g) { [vec2(-3.5, -2.0), vec2(3.5, -2.0), vec2(0.0, 3.0)] } else { [vec2(-2.0, -3.5), vec2(3.0, 0.0), vec2(-2.0, 3.5)] };
            at.painter.add(egui::Shape::convex_polygon(tip.map(|d| c + d).to_vec(), pal.panel, Stroke::NONE));
        }
        let near = pointer.is_some_and(|p| (p.y - tag.center().y).abs() < 14.0);
        if g.kind == Kind::Entry && g.all.len() == 1 && at.set.controls.now(near, crate::kit::finger()) {
            let mut close = Rect::from_min_size(pos2(tag.right() + 4.0, tag.top()), vec2(TAG, TAG));
            if at.set.reverse {
                if reverse_button(ui, at.painter, pal, close, id.with(("reverse", first)), g.all[0]) {
                    ask = Some(Ask::Reverse(vec![first]));
                }
                close = close.translate(vec2(TAG + 3.0, 0.0));
            }
            if close_button(ui, at.painter, pal, close, id.with(("close", first)), g.all[0]) {
                ask = Some(Ask::Close(first));
            }
        }
        if g.all.len() > 1 && held.is_none() {
            let res = ui.interact(tag, id.with((g.kind, "tag", first)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text.text()));
            let mine = is_open(&open, g);
            let tickets = || g.all.iter().map(|p| p.ticket).collect();
            if res.clicked() {
                let pinned = !(mine && open.as_ref().is_some_and(|o| o.pinned));
                open = pinned.then(|| Open { kind: g.kind, tickets: tickets(), pinned });
            } else if res.hovered() && !mine && open.as_ref().is_none_or(|o| !o.pinned) {
                open = Some(Open { kind: g.kind, tickets: tickets(), pinned: false });
            }
            if is_open(&open, g) {
                list = Some((k, tag));
            }
        }
    }
    if let Some((k, tag)) = list {
        let g = &groups[k];
        let (shut, over) = rows(&ctx, id, at, t, g, tag);
        ask = shut.map(Ask::Close).or(ask);
        // It closes when the pointer leaves, or, pinned, on a press elsewhere.
        let away = ctx.input(|i| i.pointer.latest_pos()).is_none_or(|p| !over.contains(p) && !tag.expand(3.0).contains(p));
        let pinned = open.as_ref().is_some_and(|o| o.pinned);
        if away && if pinned { ctx.input(|i| i.pointer.any_pressed()) } else { !ctx.input(|i| i.pointer.any_down()) } {
            open = None;
        }
    } else {
        open = None;
    }
    ctx.data_mut(|d| match open {
        Some(o) => _ = d.insert_temp(id.with("open"), o),
        None => _ = d.remove::<Open>(id.with("open")),
    });
    ask
}

fn reverse_button(ui: &egui::Ui, painter: &egui::Painter, pal: Palette, r: Rect, id: egui::Id, p: &Position) -> bool {
    let res = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    painter.rect_filled(r, 3.0, if res.hovered() { pal.accent } else { pal.panel2 });
    painter.text(r.center(), Align2::CENTER_CENTER, icon::ARROWS_DOWN_UP, ui_font(12.0), if res.hovered() { pal.on } else { pal.ink });
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Reverse position {} {} {}", count(&[p]), lots(p.volume), p.symbol)));
    res.on_hover_text("Reverse position").clicked()
}

fn close_button(ui: &egui::Ui, painter: &egui::Painter, pal: Palette, r: Rect, id: egui::Id, p: &Position) -> bool {
    let res = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    painter.rect_filled(r, 3.0, if res.hovered() { pal.down } else { pal.panel2 });
    painter.text(r.center(), Align2::CENTER_CENTER, icon::X, ui_font(11.0), if res.hovered() { pal.panel } else { pal.ink });
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Close position {} {} {}", count(&[p]), lots(p.volume), p.symbol)));
    res.on_hover_text("Close position").clicked()
}

/// The list under an open tag, each entry with its close button. Returns the position to
/// close and the ground the list covers.
fn rows(ctx: &egui::Context, id: egui::Id, at: &Place, t: &Trade, g: &Group, tag: Rect) -> (Option<u64>, Rect) {
    let pal = at.pal;
    let high = if crate::kit::finger() { 40.0 } else { 24.0 };
    let mut all = g.all.clone();
    all.sort_by(|a, b| g.kind.value(b).total_cmp(&g.kind.value(a)).then(a.ticket.cmp(&b.ticket)));
    let line = |p: &Position| {
        let level = g.kind.value(p);
        let gain = if g.kind == Kind::Entry { Some(p.profit + p.swap) } else { money(&[p], t.per_unit, |_| level) };
        [format!("{} {}", count(&[p]), lots(p.volume)), price(level), gain.map_or_else(String::new, |v| cash(v, &t.currency))]
    };
    let cells: Vec<[String; 3]> = all.iter().map(|p| line(p)).collect();
    let wide = |s: &str| at.painter.layout_no_wrap(s.to_string(), mono(11.5), pal.ink).size().x;
    let cols: [f32; 3] = std::array::from_fn(|c| cells.iter().map(|r| wide(&r[c])).fold(0.0, f32::max));
    let button = if g.kind == Kind::Entry { high } else { 0.0 };
    let width = cols.iter().sum::<f32>() + 2.0 * 14.0 + 20.0 + button;
    // Below the tag, or above it where there is more room.
    let (below, above) = (at.main.bottom() - tag.bottom(), tag.top() - at.main.top());
    let wanted = high * all.len() as f32 + 8.0;
    let down = below >= wanted || below >= above;
    let tall = wanted.min(if down { below } else { above } - 6.0).max(high + 8.0);
    let left = (tag.right() - width).max(at.main.left() + 2.0);
    let r = Rect::from_min_size(pos2(left, if down { tag.bottom() + 2.0 } else { tag.top() - 2.0 - tall }), vec2(width, tall));
    let mut shut = None;
    egui::Area::new(id.with("list")).order(egui::Order::Middle).fixed_pos(r.min).constrain(false).fade_in(false).show(ctx, |ui| {
        ui.set_min_size(r.size());
        ui.painter().rect_filled(r, 6.0, pal.panel2);
        ui.painter().rect_stroke(r, 6.0, Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(4.0)));
        inner.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut inner, |ui| {
            for (p, cell) in all.iter().zip(&cells) {
                let (row, _) = ui.allocate_exact_size(vec2(width - 8.0, high), Sense::hover());
                let mid = row.center().y;
                let mut x = row.left() + 6.0;
                for (c, text) in cell.iter().enumerate() {
                    // The result ends in line with the others; its colour says won or lost.
                    let (spot, side) = if c == 2 { (x + cols[c], Align2::RIGHT_CENTER) } else { (x, Align2::LEFT_CENTER) };
                    let ink = match c {
                        1 => pal.mute,
                        2 if text.starts_with('-') => pal.down,
                        2 => pal.up,
                        _ => pal.ink,
                    };
                    ui.painter().text(pos2(spot, mid), side, text, mono(11.5), ink);
                    x += cols[c] + 14.0;
                }
                if g.kind == Kind::Entry {
                    let spot = Rect::from_center_size(Pos2::new(row.right() - high / 2.0, mid), vec2(high - 5.0, high - 5.0));
                    let painter = ui.painter().clone();
                    if close_button(ui, &painter, pal, spot, id.with(("close", p.ticket)), p) {
                        shut = Some(p.ticket);
                    }
                }
            }
        });
    });
    (shut, r.expand(3.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(ticket: u64, buy: bool, open: f64, sl: f64) -> Position {
        Position { ticket, buy, open, sl, volume: 0.1, profit: 5.0, ..Position::default() }
    }
    fn trade() -> Trade {
        Trade { positions: Vec::new(), volume: 0.01, step: 0.01, per_unit: 100.0, currency: "USD".into(), resting: Vec::new() }
    }

    #[test]
    fn close_lines_join_and_far_ones_do_not() {
        let got = joined(&[100.0, 300.0, 108.0, 116.0], 20.0);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].0.len(), got[0].1), (3, 108.0));
        // Joined groups end up a tag apart, however dense the lines were.
        let many: Vec<f32> = (0..200).map(|i| (i * 37 % 200) as f32 * 1.7).collect();
        let got = joined(&many, 20.0);
        assert!(got.windows(2).all(|w| w[1].1 - w[0].1 >= 20.0));
        assert_eq!(got.iter().map(|g| g.0.len()).sum::<usize>(), 200);
        assert!(joined(&[], 20.0).is_empty());
    }

    #[test]
    fn more_trades_make_quieter_lines() {
        assert_eq!(weight(1), weight(3));
        let all: Vec<_> = [3, 6, 12, 20].map(weight).to_vec();
        assert!(all.windows(2).all(|w| w[1].0 < w[0].0 && w[1].1 < w[0].1));
        assert_eq!(weight(20), weight(500));
        assert!(weight(500).0 >= 0.4 && weight(500).1 >= 0.3);
    }

    #[test]
    fn tags_never_cover_each_other() {
        let ys = [100.0, 105.0, 96.0, 118.0, 100.0];
        let got = columns(&ys, &[120.0, 90.0, 140.0, 100.0, 80.0], 800.0);
        for (i, a) in got.iter().enumerate() {
            assert!(got[..i].iter().all(|b| !a.intersects(*b)));
            assert_eq!(a.center().y, ys[i]);
        }
    }

    #[test]
    fn tags_say_count_lots_and_money() {
        let (a, b, c) = (p(1, true, 2000.0, 1990.0), p(2, true, 2001.0, 1990.0), p(3, false, 2000.5, 2010.0));
        let say = |kind, all: Vec<&Position>, narrow, to| words(&Group { kind, all, y: 0.0 }, &trade(), narrow, 0, to);
        assert_eq!(say(Kind::Entry, vec![&a], false, None), "Buy 0.1   +$5.00");
        assert_eq!(say(Kind::Entry, vec![&a, &b], false, None), "2 Buy 0.2   +$10.00");
        assert_eq!(say(Kind::Entry, vec![&a, &b, &c], false, None), "3 trades 0.3   +$15.00");
        assert_eq!(say(Kind::Stop, vec![&a], false, None), "SL 1990.00 · -$100.00");
        assert_eq!(say(Kind::Stop, vec![&a, &b], false, None), "SL ×2 1990.00 · -$210.00");
        assert_eq!(say(Kind::Stop, vec![&a], true, None), "SL -$100.00");
        // Dragged: the money follows the line.
        assert_eq!(say(Kind::Target, vec![&a], false, Some(2010.0)), "TP 2010.00 · +$100.00");
        let won = Position { now: 2010.0, ..a.clone() };
        assert_eq!(gained(&[&won], 100.0, "USD", 1), "+0.50%");
        assert_eq!(gained(&[&won], 100.0, "USD", 2), "+$100.00 (+0.50%)");
        let unknown = Trade { per_unit: 0.0, ..trade() };
        assert_eq!(words(&Group { kind: Kind::Stop, all: vec![&a], y: 0.0 }, &unknown, true, 0, None), "SL 1990.00");
    }

    #[test]
    fn an_entry_line_pulls_out_the_right_stop() {
        assert_eq!(pulled(true, 100.0, 110.0), Kind::Target);
        assert_eq!(pulled(true, 100.0, 90.0), Kind::Stop);
        assert_eq!(pulled(false, 100.0, 110.0), Kind::Stop);
        assert_eq!(pulled(false, 100.0, 90.0), Kind::Target);
    }
}
