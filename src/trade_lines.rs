//! Open positions on a chart. Each side has one line at its average price with a tag: lots,
//! what it has won, and a close button. Beside it wait the tags that pull out a stop or a
//! target; once set, those have a line and a tag of their own with what they bring.

use crate::app::trade::{cash, gain_at, lots, Ask};
use crate::canvas::label as price;
use crate::chart::Trade;
use crate::theme::{self, bold, mono, ui_font, Palette};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind};
use egui_phosphor::regular as icon;
use openview::mt5::Position;
use openview::sides;

/// Tags are this high, and lines closer than `NEAR` share one.
fn high() -> f32 {
    if crate::kit::finger() { 32.0 } else { 20.0 }
}
const NEAR: f32 = 22.0;
/// How round a tag's corners are.
const ROUND: u8 = 6;

pub struct Place<'a> {
    pub painter: &'a egui::Painter,
    pub pal: Palette,
    /// The price pane without its axis.
    pub main: Rect,
    pub index: usize,
    /// No room for long tags.
    pub narrow: bool,
    pub set: openview::chart_set::TradingSet,
    /// Where the tags end: left of the plus button, when that is on.
    pub right: f32,
}

/// What positions have won, as the settings say it: money, percent of the price, or both.
fn gained(all: &[&Position], total: f64, currency: &str, way: u8) -> String {
    let volume: f64 = all.iter().map(|p| p.volume).sum();
    let percent = all.iter().map(|p| (p.now / p.open - 1.0) * if p.buy { 100.0 } else { -100.0 } * p.volume).sum::<f64>() / volume.max(1e-9);
    match way {
        1 => format!("{percent:+.2}%"),
        2 => format!("{} ({percent:+.2}%)", won(total, currency)),
        _ => won(total, currency),
    }
}

/// "+7,364.58 USD"
fn won(v: f64, currency: &str) -> String {
    let text = openview::core::money(v);
    openview::convert::both(format!("{}{text} {currency}", if v >= 0.005 { "+" } else { "" }).trim_end().to_string(), v, currency)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    Entry,
    Stop,
    Target,
}
impl Kind {
    fn value(self, p: &Position) -> f64 {
        match self {
            Kind::Entry => p.open,
            Kind::Stop => p.sl,
            Kind::Target => p.tp,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Kind::Entry => "Position",
            Kind::Stop => "SL",
            Kind::Target => "TP",
        }
    }
    fn color(self, buy: bool, pal: Palette) -> Color32 {
        match self {
            Kind::Entry => theme::side(buy),
            // Orange, so that it is not taken for a sell.
            Kind::Stop if pal.bg.r() > 128 => Color32::from_rgb(0xB4, 0x53, 0x09),
            Kind::Stop => Color32::from_rgb(0xFF, 0x98, 0x00),
            Kind::Target => pal.up,
        }
    }
}

/// Positions of one side whose lines are drawn as one.
struct Group<'a> {
    kind: Kind,
    all: Vec<&'a Position>,
    level: f64,
    y: f32,
}

/// A line the person is dragging: what it sets, for which positions, and where it is.
#[derive(Clone)]
struct Held {
    kind: Kind,
    tickets: Vec<u64>,
    y: f32,
}

/// A line that was let go: shown where it was put while that is confirmed or answered.
#[derive(Clone)]
struct Dropped {
    held: Held,
    level: f64,
    at: f64,
}

/// Whether a line of pane `index` is in hand, so that its scale must hold still.
pub fn holding(ctx: &egui::Context, index: usize) -> bool {
    ctx.data(|d| d.get_temp::<Held>(egui::Id::unique(("trade-lines", index)).with("held")).is_some())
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

/// The rects of the tags at heights `ys`: one column, all `wide` and ending at `right`. One
/// that would cover another goes below it; none moves sideways.
fn column(ys: &[f32], wide: f32, right: f32) -> Vec<Rect> {
    let mut order: Vec<usize> = (0..ys.len()).collect();
    order.sort_by(|&a, &b| ys[a].total_cmp(&ys[b]));
    let mut out = vec![Rect::ZERO; ys.len()];
    let mut free = f32::MIN;
    for k in order {
        let top = (ys[k] - high() / 2.0).max(free);
        out[k] = Rect::from_min_size(pos2(right - wide, top), vec2(wide, high()));
        free = top + high() + 2.0;
    }
    out
}

/// A tag's lots, always above 0, after the word for what the line is: "Sell 0.1", "SL 0.1".
fn said(all: &[&Position], kind: Kind) -> String {
    let volume: f64 = all.iter().map(|p| p.volume).sum();
    let word = match kind {
        Kind::Entry if all.first().is_some_and(|p| p.buy) => "Buy",
        Kind::Entry => "Sell",
        other => other.name(),
    };
    format!("{word} {}", lots(volume))
}

/// "Buy", or "3 Buy".
fn count(all: &[&Position]) -> String {
    let side = if all.first().is_some_and(|p| p.buy) { "Buy" } else { "Sell" };
    if all.len() == 1 { side.into() } else { format!("{} {side}", all.len()) }
}

/// Which stop an entry line dragged to `to` sets: the target on the winning side.
fn pulled(buy: bool, open: f64, to: f64) -> Kind {
    if (to > open) == buy { Kind::Target } else { Kind::Stop }
}

/// The lines of all positions: for each side its average, then its stops and its targets,
/// those at one price or near each other taken together. `every`: nothing is taken together.
fn lines<'a>(all: &'a [Position], y: &impl Fn(f64) -> f32, every: bool) -> Vec<Group<'a>> {
    let mut out = Vec::new();
    for buy in [true, false] {
        let mine: Vec<&Position> = all.iter().filter(|p| p.buy == buy).collect();
        if mine.is_empty() {
            continue;
        }
        let level = sides::joined(&mine).open;
        for kind in [Kind::Stop, Kind::Target] {
            let set: Vec<&Position> = mine.iter().copied().filter(|p| kind.value(p) > 0.0).collect();
            let ys: Vec<f32> = set.iter().map(|p| y(kind.value(p))).collect();
            out.extend(joined(&ys, if every { 0.0 } else { NEAR }).into_iter().map(|(who, y)| {
                let all: Vec<&Position> = who.into_iter().map(|i| set[i]).collect();
                let volume: f64 = all.iter().map(|p| p.volume).sum();
                Group { kind, level: all.iter().map(|p| kind.value(p) * p.volume).sum::<f64>() / volume.max(1e-9), all, y }
            }));
        }
        if every {
            out.extend(mine.into_iter().map(|p| Group { kind: Kind::Entry, y: y(p.open), level: p.open, all: vec![p] }));
        } else {
            out.push(Group { kind: Kind::Entry, y: y(level), level, all: mine });
        }
    }
    out
}

/// The prices of those lines and their colours, for the scale.
pub fn marks(t: &Trade, every: bool, pal: Palette, y: impl Fn(f64) -> f32) -> Vec<(f64, Color32)> {
    lines(&t.positions, &y, every).iter().map(|g| (g.level, g.kind.color(g.all[0].buy, pal))).collect()
}

/// A tag's parts from left to right: lots, result, close.
struct Tag {
    lots: std::sync::Arc<egui::Galley>,
    /// The widest of all the lots, so that the parts stand in line too.
    room: f32,
    result: std::sync::Arc<egui::Galley>,
    close: bool,
}

impl Tag {
    fn wide(&self) -> f32 {
        self.room + 16.0 + if self.result.size().x > 0.0 { self.result.size().x + 14.0 } else { 0.0 } + if self.close { high() + 2.0 } else { 0.0 }
    }
    /// Where each part is in `r`.
    fn parts(&self, r: Rect) -> [Rect; 3] {
        let a = r.left() + self.room + 16.0;
        let b = if self.close { r.right() - high() - 2.0 } else { r.right() };
        let part = |from: f32, to: f32| Rect::from_x_y_ranges(from..=to, r.y_range());
        [part(r.left(), a), part(a, b), part(b, r.right())]
    }
}

/// Whether the pointer is on a tag or drags a line, so that the cross would only be in the way.
pub fn busy(ctx: &egui::Context, index: usize, pointer: Pos2) -> bool {
    let id = egui::Id::unique(("trade-lines", index));
    ctx.data(|d| d.get_temp::<Held>(id.with("held")).is_some() || d.get_temp::<Vec<Rect>>(id.with("spots")).is_some_and(|s| s.iter().any(|r| r.contains(pointer))))
}

pub fn show(ui: &mut egui::Ui, at: &Place, t: &Trade, y: impl Fn(f64) -> f32, value: impl Fn(f32) -> f64) -> Option<Ask> {
    let ctx = ui.ctx().clone();
    let (pal, main) = (at.pal, at.main);
    let id = egui::Id::unique(("trade-lines", at.index));
    let mut ask = None;
    let held: Option<Held> = ctx.data(|d| d.get_temp(id.with("held")));
    let now = ctx.input(|i| i.time);
    // Until the broker has it, the person has said no, or a moment after a refusal.
    let dropped: Option<Dropped> = ctx.data(|d| d.get_temp::<Dropped>(id.with("dropped"))).filter(|d| {
        let there = t.positions.iter().filter(|p| d.held.tickets.contains(&p.ticket)).all(|p| (d.held.kind.value(p) - d.level).abs() <= d.level.abs() * 1e-7);
        !there && (now - d.at < 1.5 || t.busy)
    });
    let holds = |p: &Position, kind: Kind| held.as_ref().is_some_and(|h| h.kind == kind && h.tickets.contains(&p.ticket));
    let mut groups = lines(&t.positions, &y, at.set.all_lines);
    groups.retain(|g| main.y_range().contains(g.y) || holds(g.all[0], g.kind));
    // The one being dragged is where the pointer has it, whether it was there before or not.
    let mut dragged = None;
    if let Some(h) = &held {
        groups.retain(|g| !holds(g.all[0], g.kind) || h.kind == Kind::Entry);
        let all: Vec<&Position> = t.positions.iter().filter(|p| h.tickets.contains(&p.ticket)).collect();
        if let Some(first) = all.first() {
            let open = sides::joined(&all).open;
            let kind = if h.kind == Kind::Entry { pulled(first.buy, open, value(h.y)) } else { h.kind };
            // Wherever the pointer is: whether the broker takes it is asked when it is let go.
            let to = value(h.y);
            dragged = Some(groups.len());
            groups.push(Group { kind, all, level: to, y: y(to) });
        }
    }
    // Where it was dropped, in place of where the broker still has it.
    let mut waiting = None;
    if let (Some(d), None) = (&dropped, &held) {
        groups.retain(|g| g.kind != d.held.kind || !g.all.iter().any(|p| d.held.tickets.contains(&p.ticket)));
        let all: Vec<&Position> = t.positions.iter().filter(|p| d.held.tickets.contains(&p.ticket)).collect();
        if !all.is_empty() {
            waiting = Some(groups.len());
            groups.push(Group { kind: d.held.kind, all, level: d.level, y: y(d.level) });
        }
    }
    let count_lines = groups.len();
    let mut open: Option<Open> = ctx.data(|d| d.get_temp(id.with("open")));
    let is_open = |open: &Option<Open>, g: &Group| g.all.len() > 1 && open.as_ref().is_some_and(|o| o.kind == g.kind && g.all.iter().any(|p| o.tickets.contains(&p.ticket)));

    // The lines first, so that no line runs over a tag.
    let start = if at.set.full { main.left() } else { main.right() - main.width() * 0.3 };
    let pointer = ctx.input(|i| i.pointer.hover_pos()).filter(|p| main.contains(*p));
    let mut hold: Option<(Kind, Vec<u64>, f32)> = None;
    // Once held it follows the pointer: the line or tag it was taken by may be gone.
    let mut let_go = false;
    if let Some(h) = &held {
        ctx.set_cursor_icon(CursorIcon::ResizeVertical);
        if ctx.input(|i| i.pointer.any_down()) {
            let y = ctx.input(|i| i.pointer.latest_pos()).map_or(h.y, |p| p.y.clamp(main.top(), main.bottom()));
            hold = Some((h.kind, h.tickets.clone(), y));
        } else {
            let_go = ctx.input(|i| i.pointer.any_released());
        }
    }
    let mut grab = |res: &egui::Response, kind: Kind, tickets: &dyn Fn() -> Vec<u64>| {
        if t.read_only {
            return;
        }
        if res.hovered() || res.dragged() {
            ctx.set_cursor_icon(CursorIcon::ResizeVertical);
        }
        // A press that has not moved yet is a click, and a click moves nothing.
        let drags = res.dragged() && ctx.input(|i| i.pointer.is_decidedly_dragging());
        if let Some(p) = res.interact_pointer_pos().filter(|_| drags && held.is_none()) {
            hold = Some((kind, tickets(), p.y.clamp(main.top(), main.bottom())));
        }
    };
    for (k, g) in groups.iter().enumerate() {
        let first = g.all.iter().map(|p| p.ticket).min().unwrap_or(0);
        let moving = dragged == Some(k);
        let line = Rect::from_x_y_ranges(start.max(main.left() + 180.0)..=main.right(), g.y - 5.0..=g.y + 5.0);
        let tickets = || g.all.iter().map(|p| p.ticket).collect::<Vec<_>>();
        let mut lit = moving;
        if !moving {
            let res = ui.interact(line, id.with((g.kind, first)), Sense::drag());
            lit |= res.hovered();
            grab(&res, g.kind, &tickets);
        }
        let ink = g.kind.color(g.all[0].buy, pal);
        let across = |y: f32, stroke: Stroke| _ = at.painter.line_segment([pos2(start, y), pos2(main.right(), y)], stroke);
        if is_open(&open, g) {
            // Opened: each one at its own price.
            let thin = Stroke::new(if g.all.len() > 10 { 0.5 } else { 0.8 }, ink.gamma_multiply(if g.all.len() > 10 { 0.5 } else { 0.8 }));
            for p in &g.all {
                across(y(g.kind.value(p)), thin);
            }
        }
        let thin = if count_lines > 8 { 0.8 } else { 1.0 };
        let lit = crate::motion::presence(&ctx, id.with((g.kind, first, "lit")), lit);
        across(g.y, Stroke::new(thin + (1.8 - thin) * lit, ink));
    }

    let mut tags: Vec<Tag> = groups
        .iter()
        .enumerate()
        .map(|(k, g)| {
            let ink = g.kind.color(g.all[0].buy, pal);
            let entry = g.kind == Kind::Entry;
            let (text, color) = if entry {
                let total: f64 = g.all.iter().map(|p| p.profit).sum();
                (gained(&g.all, total, &t.currency, at.set.result), if total < 0.0 { pal.down } else { pal.up })
            } else {
                let gain: f64 = g.all.iter().map(|p| gain_at(p.open, p.buy, p.volume, t.per_unit, if dragged == Some(k) || waiting == Some(k) { g.level } else { g.kind.value(p) })).sum();
                (if t.per_unit > 0.0 { won(gain, &t.currency) } else { String::new() }, if g.kind == Kind::Target { ink } else if gain < 0.0 { pal.down } else { pal.up })
            };
            let text = match (at.narrow, dragged == Some(k)) {
                // While it moves, the price it would have.
                (false, true) => format!("{} {}  {text}", g.kind.name(), price(g.level)),
                (true, false) if entry => text.split(' ').next().unwrap_or_default().to_string(),
                _ => text,
            };
            let near = pointer.is_some_and(|p| (p.y - g.y).abs() < 14.0);
            Tag {
                room: 0.0,
                lots: at.painter.layout_no_wrap(said(&g.all, g.kind), if entry { bold(11.5) } else { ui_font(11.5) }, if entry { crate::canvas::ink_on(ink) } else { ink }),
                result: at.painter.layout_no_wrap(text, ui_font(11.5), color),
                close: dragged != Some(k) && waiting != Some(k) && at.set.controls.now(near, crate::kit::finger()),
            }
        })
        .collect();
    let ys: Vec<f32> = groups.iter().map(|g| g.y).collect();
    let room = tags.iter().map(|t| t.lots.size().x).fold(0.0, f32::max);
    tags.iter_mut().for_each(|t| t.room = room);
    let wide = tags.iter().map(Tag::wide).fold(0.0, f32::max);
    let spots = column(&ys, wide, at.right - if at.narrow { 6.0 } else { 24.0 });
    ctx.data_mut(|d| d.insert_temp(id.with("spots"), spots.clone()));
    let mut list: Option<(usize, Rect)> = None;
    for (k, ((g, tag), spot)) in groups.iter().zip(&tags).zip(spots).enumerate() {
        let first = g.all.iter().map(|p| p.ticket).min().unwrap_or(0);
        let tickets = || g.all.iter().map(|p| p.ticket).collect::<Vec<u64>>();
        let ink = g.kind.color(g.all[0].buy, pal);
        let entry = g.kind == Kind::Entry;
        let moving = dragged == Some(k);
        let [a, b, c] = tag.parts(spot);
        let name = |what: &str| format!("{what} {} {} {}: {}", count(&g.all), tag.lots.text(), g.all[0].symbol, tag.result.text());
        let p = at.painter;
        p.rect_filled(spot, ROUND, pal.panel.to_opaque());
        if entry {
            p.rect_filled(a, egui::CornerRadius { nw: ROUND, sw: ROUND, ne: 0, se: 0 }, ink);
        }
        let middle = |r: Rect, g: &std::sync::Arc<egui::Galley>| p.galley(r.center() - g.size() / 2.0, g.clone(), ink);
        middle(a, &tag.lots);
        middle(b, &tag.result);
        let hair = Stroke::new(1.0, ink.gamma_multiply(0.55));
        if !entry && b.width() > 0.0 {
            p.vline(a.right(), spot.y_range(), hair);
        }
        if !moving {
            if !entry {
                // The whole tag moves with its line.
                let res = ui.interact(Rect::from_min_max(a.min, b.max), id.with((g.kind, "move", first)), Sense::drag());
                grab(&res, g.kind, &tickets);
            }
            // A stop the broker does not have yet has no prices of its own to list.
            if g.all.len() > 1 && held.is_none() && waiting != Some(k) && !t.read_only {
                let res = ui.interact(a, id.with((g.kind, "tag", first)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
                if !entry {
                    grab(&res, g.kind, &tickets);
                }
                res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name("List")));
                let mine = is_open(&open, g);
                if res.clicked() {
                    let pinned = !(mine && open.as_ref().is_some_and(|o| o.pinned));
                    open = pinned.then(|| Open { kind: g.kind, tickets: tickets(), pinned });
                } else if res.hovered() && !mine && open.as_ref().is_none_or(|o| !o.pinned) {
                    open = Some(Open { kind: g.kind, tickets: tickets(), pinned: false });
                }
                if is_open(&open, g) {
                    list = Some((k, spot));
                }
            }
            if entry && !t.read_only {
                // It takes the drag too, so that the line under it never gets it.
                let res = ui.interact(b, id.with((g.kind, "edit", first)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
                res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name("Stop and target of")));
                if res.on_hover_text(format!("Average price {}. Press to set take profit and stop loss", price(g.level))).clicked() {
                    ask = Some(Ask::Edit(tickets()));
                }
            }
        }
        if tag.close && !t.read_only {
            let res = ui.interact(c, id.with((g.kind, "close", first)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
            let over = crate::motion::hover(&res);
            if over > 0.0 {
                p.rect_filled(c, egui::CornerRadius { nw: 0, sw: 0, ne: ROUND, se: ROUND }, ink.gamma_multiply(0.35 * over));
            }
            p.vline(c.left(), spot.y_range(), hair);
            p.text(c.center(), Align2::CENTER_CENTER, icon::X, ui_font(11.5), if entry { theme::readable(ink, pal.bg.r() < 128) } else { ink });
            let what = match g.kind {
                Kind::Entry if g.all.len() > 1 => "Close all of these",
                Kind::Entry => "Close position",
                Kind::Stop => "Remove stop loss",
                Kind::Target => "Remove take profit",
            };
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name(what)));
            if res.on_hover_text(what).clicked() {
                ask = Some(match g.all[..] {
                    [one] if entry => Ask::Close(one.ticket),
                    _ if entry => Ask::CloseMany(tickets()),
                    _ => Ask::Drop { tickets: tickets(), stop: g.kind == Kind::Stop },
                });
            }
        }
        p.rect_stroke(spot, ROUND, Stroke::new(1.0, ink), StrokeKind::Inside);

        // Left of the position: what is not set yet, to be pulled out.
        if !entry || moving || t.read_only || at.set.controls == openview::chart_set::Show::Hidden {
            continue;
        }
        let mut x = spot.left() - 8.0;
        for kind in [Kind::Stop, Kind::Target] {
            if g.all.iter().any(|p| kind.value(p) > 0.0) || held.as_ref().is_some_and(|h| h.kind == kind && h.tickets.contains(&first)) {
                continue;
            }
            let color = kind.color(g.all[0].buy, pal);
            let r = Rect::from_min_size(pos2(x - 28.0, spot.top()), vec2(28.0, high()));
            x = r.left() - 5.0;
            let res = ui.interact(r, id.with((kind, "pull", first)), Sense::drag());
            p.rect_filled(r, ROUND, pal.panel.to_opaque());
            let over = crate::motion::hover(&res);
            if over > 0.0 {
                p.rect_filled(r, ROUND, color.gamma_multiply(0.2 * over));
            }
            p.rect_stroke(r, ROUND, Stroke::new(1.0, color.gamma_multiply(0.7)), StrokeKind::Inside);
            p.text(r.center(), Align2::CENTER_CENTER, kind.name(), ui_font(11.5), color);
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Drag out a {}", if kind == Kind::Stop { "stop loss" } else { "take profit" })));
            grab(&res, kind, &tickets);
            res.on_hover_text(if kind == Kind::Stop { "Drag to set a stop loss" } else { "Drag to set a take profit" });
        }
    }
    match hold {
        Some((kind, tickets, y)) => _ = ctx.data_mut(|d| d.insert_temp(id.with("held"), Held { kind, tickets, y })),
        // Let go, or its position has closed meanwhile.
        None if held.is_some() => {
            ctx.data_mut(|d| d.remove::<Held>(id.with("held")));
            if let Some(g) = dragged.map(|k| &groups[k]).filter(|g| g.level > 0.0 && let_go && g.kind != Kind::Entry) {
                let tickets: Vec<u64> = g.all.iter().map(|p| p.ticket).collect();
                let held = Held { kind: g.kind, tickets: tickets.clone(), y: g.y };
                ctx.data_mut(|d| d.insert_temp(id.with("dropped"), Dropped { held, level: g.level, at: now }));
                ask = Some(if g.kind == Kind::Stop { Ask::Stops { tickets, sl: Some(g.level), tp: None } } else { Ask::Stops { tickets, sl: None, tp: Some(g.level) } });
            }
        }
        None => {}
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
        Some(o) => {
            d.insert_temp(id.with("open"), o);
        }
        None => d.remove::<Open>(id.with("open")),
    });
    ask
}

fn close_button(ui: &egui::Ui, painter: &egui::Painter, pal: Palette, r: Rect, id: egui::Id, p: &Position) -> bool {
    let res = ui.interact(r, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let over = crate::motion::hover(&res);
    painter.rect_filled(r, 3.0, pal.panel2.lerp_to_gamma(pal.down, over));
    painter.text(r.center(), Align2::CENTER_CENTER, icon::X, ui_font(11.0), pal.ink.lerp_to_gamma(pal.panel, over));
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Close position {} {} {}", count(&[p]), lots(p.volume), p.symbol)));
    res.on_hover_text("Close position").clicked()
}

/// The list under an open tag, each entry with its close button. Returns the position to
/// close and the ground the list covers.
fn rows(ctx: &egui::Context, id: egui::Id, at: &Place, t: &Trade, g: &Group, tag: Rect) -> (Option<u64>, Rect) {
    let pal = at.pal;
    let high: f32 = if crate::kit::finger() { 40.0 } else { 24.0 };
    let mut all = g.all.clone();
    all.sort_by(|a, b| g.kind.value(b).total_cmp(&g.kind.value(a)).then(a.ticket.cmp(&b.ticket)));
    let line = |p: &Position| {
        let level = g.kind.value(p);
        let gain = if g.kind == Kind::Entry { Some(p.profit) } else { (t.per_unit > 0.0).then(|| gain_at(p.open, p.buy, p.volume, t.per_unit, level)) };
        [format!("{} {}", count(&[p]), lots(p.volume)), price(level), gain.map_or_else(String::new, |v| openview::convert::both(cash(v, &t.currency), v, &t.currency))]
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
    egui::Area::new(id.with("list")).order(egui::Order::Middle).fixed_pos(r.min).constrain(false).show(ctx, |ui| {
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
        Position { ticket, buy, open, sl, volume: 0.1, profit: 5.0, now: 2000.0, ..Position::default() }
    }

    #[test]
    fn every_trade_or_the_average_of_each_side() {
        let p = |ticket, open| Position { ticket, open, buy: true, volume: 0.1, now: 100.0, ..Position::default() };
        let all = [p(1, 100.0), p(2, 110.0)];
        let y = |v: f64| v as f32;
        let levels = |every| lines(&all, &y, every).iter().map(|g| g.level).collect::<Vec<_>>();
        assert_eq!(levels(false), [105.0]);
        assert_eq!(levels(true), [100.0, 110.0]);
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
    fn a_hundred_trades_have_one_line_at_their_average() {
        let mut all: Vec<Position> = (0..100).map(|k| p(k, false, 1950.0 + k as f64, 2100.0)).collect();
        all.push(p(200, true, 1990.0, 0.0));
        let got = lines(&all, &|v| 3000.0 - v as f32, false);
        let say: Vec<_> = got.iter().map(|g| (g.kind, g.all.len(), g.level)).collect();
        assert_eq!(say.len(), 3);
        assert_eq!((say[0].0, say[0].1), (Kind::Entry, 1));
        assert_eq!((say[1].0, say[1].1, say[1].2.round()), (Kind::Stop, 100, 2100.0));
        assert!(say[2].0 == Kind::Entry && say[2].1 == 100 && (say[2].2 - 1999.5).abs() < 1e-6);
        // Targets far apart keep a line each.
        for (k, p) in all.iter_mut().enumerate() {
            p.tp = if k < 40 { 1900.0 } else if k < 100 { 1800.0 } else { 0.0 };
        }
        let got = lines(&all, &|v| 3000.0 - v as f32, false);
        assert_eq!(got.iter().filter(|g| g.kind == Kind::Target).map(|g| g.all.len()).collect::<Vec<_>>(), [40, 60]);
    }

    #[test]
    fn tags_never_cover_each_other() {
        let spots = column(&[100.0, 40.0, 104.0, 101.0], 120.0, 500.0);
        assert!(spots.iter().all(|r| (r.left() - 380.0).abs() < 0.1 && (r.right() - 500.0).abs() < 0.1));
        for (i, a) in spots.iter().enumerate() {
            assert!(spots.iter().skip(i + 1).all(|b| !a.intersects(*b)));
        }
    }

    #[test]
    fn tags_say_side_lots_and_money() {
        let (a, b, c) = (p(1, true, 2000.0, 1990.0), p(2, true, 2001.0, 1990.0), p(3, false, 2000.5, 2010.0));
        assert_eq!((said(&[&a, &b], Kind::Entry), said(&[&a, &b], Kind::Target)), ("Buy 0.2".into(), "TP 0.2".into()));
        assert_eq!((said(&[&c], Kind::Entry), said(&[&c], Kind::Stop)), ("Sell 0.1".into(), "SL 0.1".into()));
        assert_eq!((won(7364.58, "USD"), won(-25.0, "USD"), won(0.0, "")), ("+7,364.58 USD".into(), "-25.00 USD".into(), "0.00".into()));
        assert_eq!((count(&[&a, &b]), count(&[&c])), ("2 Buy".into(), "Sell".into()));
        let far = Position { now: 2010.0, ..a.clone() };
        assert_eq!(gained(&[&far], 100.0, "USD", 1), "+0.50%");
        assert_eq!(gained(&[&far], 100.0, "USD", 2), "+100.00 USD (+0.50%)");
    }

    #[test]
    fn an_entry_line_pulls_out_the_right_stop() {
        assert_eq!(pulled(true, 100.0, 110.0), Kind::Target);
        assert_eq!(pulled(true, 100.0, 90.0), Kind::Stop);
        assert_eq!(pulled(false, 100.0, 110.0), Kind::Stop);
        assert_eq!(pulled(false, 100.0, 90.0), Kind::Target);
    }

    /// A press and release on the cross of the stop's tag, as a person does it.
    #[test]
    fn a_press_on_a_tags_cross_closes_and_never_drags_the_line() {
        let ctx = egui::Context::default();
        theme::fonts(&ctx);
        theme::apply(&ctx, 0.0, false, &Default::default(), false, 0);
        let trade = Trade { positions: vec![p(1, true, 100.0, 60.0)], volume: 0.1, per_unit: 1.0, currency: "USD".into(), resting: Vec::new(), draft: Vec::new(), read_only: false, busy: false };
        let main = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0));
        let y = |v: f64| 400.0 - v as f32 * 3.0;
        let frame = |events: Vec<egui::Event>| {
            let mut asked = None;
            let input = egui::RawInput { screen_rect: Some(main), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let painter = ui.painter().clone();
                let set = openview::chart_set::TradingSet { controls: openview::chart_set::Show::Always, ..Default::default() };
                let at = Place { painter: &painter, pal: theme::blend(0.0), main, index: 0, narrow: false, set, right: 760.0 };
                asked = show(ui, &at, &trade, y, |y| f64::from((400.0 - y) / 3.0));
            });
            out.textures_delta.clear();
            asked
        };
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(vec![]);
        // Both tags end at the right edge; the cross is the last square of the stop's.
        let x = pos2(760.0 - 24.0 - high() / 2.0, y(60.0));
        frame(vec![egui::Event::PointerMoved(x)]);
        let pressed = frame(vec![button(x, true)]);
        let held = frame(vec![]);
        let released = frame(vec![button(x, false)]);
        assert!(pressed.is_none() && held.is_none());
        assert!(matches!(released, Some(Ask::Drop { stop: true, .. })), "the cross removes the stop");
    }
}
