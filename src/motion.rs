//! All movement in the app: short, eased out, never past its end, and turned round from
//! wherever it is when minds change. Frames are asked for only while something moves.
//!
//! Buttons, menus, lists, tooltips and floating boxes are animated here for the whole app by
//! `Stage`, from what was painted, so a new one needs nothing of its own. What lies in the
//! flow of a page has a helper: `Choice`, `page`, `reveal`, `Rows`, `check`, `hover`.

use eframe::egui::{self, emath::easing, emath::TSTransform, epaint::ClippedShape, layers::ShapeIdx, vec2, Color32, Id, LayerId, Order, Rect, Shape};
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Seconds for a dialog or a fade to come in.
pub const TIME: f32 = 0.18;
/// Seconds to go away.
pub const CLOSE: f32 = 0.12;
/// Seconds for menus, lists and tooltips.
pub const MENU: f32 = 0.12;
/// Seconds for a button to answer the pointer.
const HOVER: f32 = 0.10;
/// Seconds for a button to go down under a press; it comes back in `CLOSE`.
const PRESS: f32 = 0.06;

fn still(ctx: &egui::Context) -> bool {
    ctx.global_style().animation_time <= 0.0
}

/// The time, and how long before it a movement that starts now began: one frame, so that
/// it shows at once.
fn clock(ctx: &egui::Context) -> (f64, f64) {
    ctx.input(|i| (i.time, f64::from(i.predicted_dt)))
}

/// What a key did this frame shows at once: nobody who types waits for a movement.
pub fn jump(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(Id::unique("motion-jump"), pass));
}

/// The frame after counts too: some changes show only then.
fn jumped(ctx: &egui::Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(Id::unique("motion-jump"))).is_some_and(|at| at + 1 >= pass)
}

/// Smoothly follow `target`; the first call starts on it.
pub fn follow(ctx: &egui::Context, id: Id, target: f64, rate: f32) -> f64 {
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    let prev = ctx.data(|d| d.get_temp::<f64>(id)).filter(|p| p.is_finite());
    let next = match prev {
        Some(p) if !still(ctx) => {
            let n = nearer(p, target, rate, dt);
            if n != target {
                ctx.request_repaint();
            }
            n
        }
        _ => target,
    };
    ctx.data_mut(|d| d.insert_temp(id, next));
    next
}

/// One step of `follow`: a critically damped approach that ends exactly on `target`.
fn nearer(from: f64, target: f64, rate: f32, dt: f32) -> f64 {
    let n = from + (target - from) * f64::from(1.0 - (-rate * dt).exp());
    if (target - n).abs() <= target.abs().max(1.0) * 1e-5 { target } else { n }
}

/// How much of the way is done `age` seconds after the start. Exactly 1 at the end: a
/// rounding error there would ask for frames for ever.
fn eased(age: f32, seconds: f32) -> f32 {
    if age >= seconds { 1.0 } else { easing::cubic_out((age / seconds).clamp(0.0, 1.0)).clamp(0.0, 1.0) }
}

/// Ease-out from wherever it is now, so a change of mind turns round with no jump.
fn glide(from: f32, on: bool, age: f32, (open, close): (f32, f32)) -> f32 {
    let (to, seconds) = if on { (1.0, open) } else { (0.0, close) };
    if age >= seconds { to } else { from + (to - from) * eased(age, seconds) }
}

/// 0 to 1 while `on`, back to 0 when it ends. The first call starts where it is asked to be.
pub fn presence(ctx: &egui::Context, id: Id, on: bool) -> f32 {
    over(ctx, id, on, TIME, CLOSE)
}

/// `presence` with its own seconds to come and to go.
pub fn over(ctx: &egui::Context, id: Id, on: bool, open: f32, close: f32) -> f32 {
    let end = if on { 1.0 } else { 0.0 };
    let (now, dt) = clock(ctx);
    let pass = ctx.cumulative_pass_nr();
    let id = id.with("presence");
    // (heading for, start value, start time, value last frame, and which frame). One that was
    // not on screen meanwhile starts anew: its id may have been another's.
    let kept = ctx.data(|d| d.get_temp::<(bool, f32, f64, f32, u64)>(id)).filter(|k| k.4 + 1 >= pass);
    let (was, mut from, mut since, last, _) = kept.unwrap_or((on, end, now, end, pass));
    if was != on {
        (from, since) = if jumped(ctx) { (end, now - 1.0) } else { (last, now - dt) };
    }
    let value = if still(ctx) { end } else { glide(from, on, (now - since) as f32, (open, close)) };
    if value != end {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, (on, from, since, value, pass)));
    value
}

/// How far a part painted by hand shows that the pointer is on it. What uses this is left
/// alone by `Stage`.
pub fn hover(res: &egui::Response) -> f32 {
    res.ctx.data_mut(|d| d.insert_temp(res.id.with("own-hover"), true));
    over(&res.ctx, res.id.with("hover"), res.hovered(), HOVER, CLOSE)
}

/// Eased progress of something that started `age` seconds ago.
pub fn entered(ctx: &egui::Context, age: f32, seconds: f32) -> f32 {
    if still(ctx) || age >= seconds {
        return 1.0;
    }
    ctx.request_repaint();
    eased(age, seconds)
}

/// `entered` for a tint that a price leaves behind: it fades in steps a tenth of a second
/// apart, too faint to tell from a smooth fade, so that a busy market does not keep the whole
/// window drawing at the screen's full rate.
pub fn faded(ctx: &egui::Context, age: f32, seconds: f32) -> f32 {
    if still(ctx) || age >= seconds {
        return 1.0;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
    eased(age, seconds)
}

/// The place of what this `Ui` paints next.
pub fn next_shape(ui: &egui::Ui) -> ShapeIdx {
    ui.ctx().graphics(|g| g.get(ui.layer_id()).map_or(ShapeIdx(0), |l| l.next_idx()))
}

/// Move what was painted since `from`. The pixels move, not the layout, so text glides
/// instead of hopping from pixel to pixel, and what is pressed stays where it is.
fn shift(ui: &egui::Ui, from: ShapeIdx, t: TSTransform) {
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(ui.layer_id());
        let end = list.next_idx();
        list.transform_after_rounding_range(from, end, t);
    });
}

fn taken(ui: &egui::Ui, from: ShapeIdx) -> Vec<ClippedShape> {
    ui.ctx().graphics(|g| g.get(ui.layer_id()).map(|l| l.all_entries().skip(from.0).cloned().collect()).unwrap_or_default())
}

/// Paint again what was painted before, fainter and moved.
fn replay(painter: &egui::Painter, shapes: &[ClippedShape], opacity: f32, t: TSTransform) {
    let layer = painter.layer_id();
    let from = painter.ctx().graphics(|g| g.get(layer).map_or(0, |l| l.next_idx().0));
    for s in shapes {
        let mut p = painter.with_clip_rect(s.clip_rect);
        p.set_opacity(opacity);
        p.add(s.shape.clone());
    }
    painter.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for (k, s) in shapes.iter().enumerate() {
            list.mutate_shape(ShapeIdx(from + k), |c| {
                c.clip_rect = t.mul_rect(s.clip_rect);
                c.transform_after_tessellation = t * s.transform_after_tessellation;
            });
        }
    });
}

/// `scale` about a point that stays where it is.
fn about(point: egui::Pos2, scale: f32) -> TSTransform {
    TSTransform::new(point.to_vec2() * (1.0 - scale), scale)
}

/// What was painted since `from`, a little smaller about `point` until it is all there.
pub fn grow(ui: &egui::Ui, from: ShapeIdx, point: egui::Pos2, t: f32) {
    if t < 1.0 && !still(ui.ctx()) {
        shift(ui, from, From::Point(point).at(Rect::NOTHING, t));
    }
}

/// Where the mark of the chosen one is now, given its place relative to `origin`: a straight
/// slide from the old choice to the new. Only a change of choice slides; a row that moves or
/// grows takes its mark along.
fn slid(ctx: &egui::Context, id: Id, key: usize, to: Rect) -> Rect {
    let (now, dt) = clock(ctx);
    let pass = ctx.cumulative_pass_nr();
    let (mut was, mut from, mut since, last, seen) = ctx.data(|d| d.get_temp::<(usize, Rect, f64, Rect, u64)>(id)).unwrap_or((key, to, 0.0, to, pass));
    if was != key {
        // One that was out of sight meanwhile has nothing to slide from.
        (was, from, since) = if seen + 1 < pass || jumped(ctx) { (key, to, 0.0) } else { (key, last, now - dt) };
    }
    let t = if still(ctx) { 1.0 } else { entered(ctx, (now - since) as f32, TIME) };
    let at = if t >= 1.0 { to } else { from.lerp_towards(&to, t) };
    ctx.data_mut(|d| d.insert_temp(id, (was, from, since, at, pass)));
    at
}

/// The mark behind the chosen one of a row or column. Made in the row's own `Ui` before the
/// choices, told of each, then ended.
pub struct Choice {
    slot: ShapeIdx,
    origin: egui::Vec2,
    color: Color32,
    seen: Vec<Rect>,
    chosen: Option<(usize, Rect)>,
}

impl Choice {
    /// From here on this `Ui` paints chosen buttons without a ground of their own.
    pub fn new(ui: &mut egui::Ui) -> Choice {
        let slot = ui.painter().add(Shape::Noop);
        let color = std::mem::replace(&mut ui.visuals_mut().selection.bg_fill, Color32::TRANSPARENT);
        // The start of the line, whichever end that is.
        let origin = ui.cursor().min.to_vec2();
        let backwards = ui.layout().main_dir() == egui::Direction::RightToLeft;
        let origin = if backwards { vec2(ui.cursor().right(), origin.y) } else { origin };
        Choice { slot, origin, color, seen: Vec::new(), chosen: None }
    }

    pub fn color(&mut self, color: Color32) {
        self.color = color;
    }

    /// Call for every choice, in the same order each frame.
    pub fn saw(&mut self, res: &egui::Response, on: bool) {
        if on {
            self.chosen = Some((self.seen.len(), res.rect));
        }
        self.seen.push(res.rect);
    }

    /// `selectable_value` in this row.
    pub fn value<'a, T: PartialEq>(&mut self, ui: &mut egui::Ui, now: &mut T, value: T, text: impl egui::IntoAtoms<'a>) -> egui::Response {
        let mut res = ui.add(egui::Button::selectable(*now == value, text));
        if res.clicked() && *now != value {
            *now = value;
            res.mark_changed();
            self.saw(&res, true);
        } else {
            let on = *now == value;
            self.saw(&res, on);
        }
        res
    }

    pub fn end(self, ui: &egui::Ui, id: impl Hash + std::fmt::Debug) {
        let Some((key, rect)) = self.chosen else { return };
        let at = slid(ui.ctx(), Id::unique(("choice", id)), key, rect.translate(-self.origin)).translate(self.origin);
        let radius = ui.visuals().widgets.inactive.corner_radius;
        ui.painter().set(self.slot, ground(at, radius, self.color));
        // Over a solid mark the words have another colour: they change as it passes them.
        if at == rect || self.color.a() < 200 {
            return;
        }
        let (plain, on) = (ui.visuals().widgets.inactive.fg_stroke.color, ui.visuals().selection.stroke.color);
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(ui.layer_id());
            for k in self.slot.0 + 1..list.next_idx().0 {
                list.mutate_shape(ShapeIdx(k), |s| {
                    if let Shape::Text(text) = &mut s.shape {
                        let words = text.visual_bounding_rect();
                        if self.seen.iter().any(|r| r.contains(words.center())) {
                            let under = words.intersect(at);
                            let part = if under.is_positive() { under.width() / words.width().max(1.0) } else { 0.0 };
                            text.override_text_color = Some(plain.lerp_to_gamma(on, part.clamp(0.0, 1.0)));
                        }
                    }
                });
            }
        });
    }
}

/// A mark under a button; in a list of its own, so that `Stage` does not take it for the button.
pub fn ground(at: Rect, radius: impl Into<egui::CornerRadius>, color: Color32) -> Shape {
    Shape::Vec(vec![egui::epaint::RectShape::filled(at, radius, color).into()])
}

/// The line under the chosen tab, or any other mark whose place the caller paints.
pub fn mark(ui: &egui::Ui, id: impl Hash + std::fmt::Debug, key: usize, to: Rect, origin: egui::Pos2) -> Rect {
    let origin = origin.to_vec2();
    slid(ui.ctx(), Id::unique(("mark", id)), key, to.translate(-origin)).translate(origin)
}

/// What a tab, a category or a kind shows. When `key` changes the new content comes in from
/// the side it lies on, a little, while it clears. `key` counts from the first to the last.
pub fn page<R>(ui: &mut egui::Ui, id: impl Hash + std::fmt::Debug, key: usize, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        let page = Page::start(ui, id, key);
        let out = body(ui);
        page.end(ui);
        out
    })
    .inner
}

/// `page` for content that is not one closure: everything this `Ui` paints from `start` to `end`.
pub struct Page {
    from: ShapeIdx,
    way: f32,
    t: f32,
    before: f32,
    far: f32,
}

impl Page {
    /// Comes in from further than a tab's content does, for a whole step.
    pub fn far(mut self, points: f32) -> Page {
        self.far = points;
        self
    }

    pub fn start(ui: &mut egui::Ui, id: impl Hash + std::fmt::Debug, key: usize) -> Page {
        let ctx = ui.ctx().clone();
        let id = Id::unique(("page", id));
        let (now, dt) = clock(&ctx);
        let pass = ctx.cumulative_pass_nr();
        let (was, mut way, mut since, seen) = ctx.data(|d| d.get_temp::<(usize, f32, f64, u64)>(id)).unwrap_or((key, 0.0, f64::MIN, pass));
        if seen + 1 < pass || was != key && jumped(&ctx) {
            (way, since) = (0.0, f64::MIN);
        } else if was != key {
            (way, since) = (if key > was { 1.0 } else { -1.0 }, now - dt);
        }
        ctx.data_mut(|d| d.insert_temp(id, (key, way, since, pass)));
        let t = entered(&ctx, (now - since) as f32, TIME);
        let before = ui.opacity();
        // Never from nothing, so no frame is blank.
        ui.multiply_opacity(0.3 + 0.7 * t);
        Page { from: next_shape(ui), way, t, before, far: 12.0 }
    }

    pub fn end(self, ui: &mut egui::Ui) {
        ui.set_opacity(self.before);
        if self.t < 1.0 {
            shift(ui, self.from, TSTransform::from_translation(vec2(self.far * self.way * (1.0 - self.t), 0.0)));
        }
    }
}

/// How far a button is lit: the one this `Ui` adds next.
pub fn lit(ui: &egui::Ui, on: bool) -> f32 {
    over(ui.ctx(), ui.next_auto_id().with("lit"), on, HOVER, CLOSE)
}

/// A measure that glides to a new value, unless `at_once`, as while it is dragged. The
/// first call starts on `first`.
pub fn measure(ctx: &egui::Context, id: Id, to: f32, first: f32, at_once: bool) -> f32 {
    let (now, dt) = clock(ctx);
    let pass = ctx.cumulative_pass_nr();
    let kept = ctx.data(|d| d.get_temp::<(f32, f32, f64, f32, u64)>(id)).filter(|k| k.4 + 1 >= pass);
    let (mut was, mut from, mut since, last, _) = kept.unwrap_or((first, first, f64::MIN, first, pass));
    if was != to {
        (was, from, since) = (to, last, if at_once || jumped(ctx) { f64::MIN } else { now - dt });
    }
    let t = entered(ctx, (now - since) as f32, TIME);
    let value = if t >= 1.0 { to } else { from + (to - from) * t };
    ctx.data_mut(|d| d.insert_temp(id, (was, from, since, value, pass)));
    value
}

/// Something that comes and goes within a column: what stands below moves up and down for it.
pub fn reveal<R>(ui: &mut egui::Ui, id: impl Hash + std::fmt::Debug, on: bool, body: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    type Kept = (f32, egui::Pos2, Arc<Vec<ClippedShape>>);
    let id = Id::unique(("reveal", id));
    let t = presence(ui.ctx(), id, on);
    let gap = ui.spacing().item_spacing.y;
    let at = ui.cursor().min;
    if !on {
        let kept = ui.data(|d| d.get_temp::<Kept>(id));
        if let Some((high, was, shapes)) = kept.filter(|_| t > 0.0) {
            let room = Rect::from_min_size(at, vec2(ui.available_width(), high * t));
            let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(room.expand2(vec2(4.0, 0.0))));
            let shapes: Vec<ClippedShape> = shapes.iter().cloned().map(|mut s| {
                s.clip_rect = s.clip_rect.intersect(painter.clip_rect().translate(was - at));
                s
            }).collect();
            replay(&painter, &shapes, t, TSTransform::from_translation(at - was));
            ui.add_space((high + gap) * t);
        }
        return None;
    }
    let from = next_shape(ui);
    let (out, high) = if t >= 1.0 {
        let r = ui.scope(body);
        (r.inner, r.response.rect.height())
    } else {
        let mut inner = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(ui.available_rect_before_wrap()));
        let high = ui.data(|d| d.get_temp::<Kept>(id)).map_or(0.0, |k| k.0);
        inner.set_clip_rect(ui.clip_rect().intersect(Rect::from_min_size(at - vec2(4.0, 0.0), vec2(ui.available_width() + 8.0, high * t))));
        inner.multiply_opacity(t);
        let out = body(&mut inner);
        let high = inner.min_rect().height();
        ui.add_space((high + gap) * t);
        (out, high)
    };
    let shapes = if t >= 1.0 { taken(ui, from) } else { Vec::new() };
    ui.data_mut(|d| d.insert_temp::<Kept>(id, (high, at, Arc::new(shapes))));
    Some(out)
}

struct Row {
    at: usize,
    /// How far from its place it was when it began to move, and when.
    from: f32,
    since: f64,
    born: f64,
    shapes: Vec<ClippedShape>,
}

impl Row {
    fn off(&self, now: f64) -> f32 {
        self.from * (1.0 - eased((now - self.since) as f32, TIME))
    }
}

#[derive(Default)]
struct List {
    rows: HashMap<u64, Row>,
    seen: u64,
    gone: Vec<(Vec<ClippedShape>, f64)>,
}

impl List {
    /// Take the new order: what moved starts from where it was drawn, what is new clears,
    /// what is gone leaves its picture.
    fn take(&mut self, keys: &[u64], high: f32, now: f64, start: f64) {
        for (at, key) in keys.iter().enumerate() {
            match self.rows.get_mut(key) {
                Some(row) if row.at != at => {
                    row.from = row.off(now) + (row.at as f32 - at as f32) * high;
                    (row.at, row.since) = (at, start);
                }
                Some(_) => {}
                None => _ = self.rows.insert(*key, Row { at, from: 0.0, since: f64::MIN, born: start, shapes: Vec::new() }),
            }
        }
        let here: std::collections::HashSet<u64> = keys.iter().copied().collect();
        let gone = &mut self.gone;
        self.rows.retain(|key, row| {
            let stays = here.contains(key);
            if !stays && !row.shapes.is_empty() {
                gone.push((std::mem::take(&mut row.shapes), start));
            }
            stays
        });
        gone.retain(|g| ((now - g.1) as f32) < CLOSE);
    }
}

/// The rows of a table, all `high`: a new one clears, one that is gone fades, and the others
/// glide to their new places.
pub struct Rows {
    list: Arc<Mutex<List>>,
    live: bool,
}

impl Rows {
    pub fn new(ui: &egui::Ui, id: impl Hash + std::fmt::Debug, keys: &[u64], high: f32) -> Rows {
        let ctx = ui.ctx();
        let list = ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<List>>>(Id::unique(("rows", id))).clone());
        let (now, dt) = clock(ctx);
        let pass = ctx.cumulative_pass_nr();
        // A long table is not worth it, and one just opened is simply there.
        let live = keys.len() <= 200 && !still(ctx);
        if let Ok(mut l) = list.lock() {
            let fresh = l.seen + 1 < pass || !live;
            l.seen = pass;
            if fresh {
                *l = List { seen: pass, ..List::default() };
            }
            if live {
                l.take(keys, high, now, if fresh { f64::MIN } else { now - dt });
            }
        }
        Rows { list, live }
    }

    pub fn show<R>(&self, ui: &mut egui::Ui, key: u64, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
        let now = ui.input(|i| i.time);
        let (off, clear) = self.list.lock().ok().and_then(|l| l.rows.get(&key).map(|r| (r.off(now), eased((now - r.born) as f32, TIME)))).unwrap_or((0.0, 1.0));
        let from = next_shape(ui);
        let out = ui
            .scope(|ui| {
                ui.multiply_opacity(clear);
                body(ui)
            })
            .inner;
        if off != 0.0 {
            shift(ui, from, TSTransform::from_translation(vec2(0.0, off)));
        }
        if off != 0.0 || clear < 1.0 {
            ui.ctx().request_repaint();
        }
        if self.live {
            if let Some(row) = self.list.lock().ok().as_mut().and_then(|l| l.rows.get_mut(&key)) {
                row.shapes = taken(ui, from);
            }
        }
        out
    }

    /// The pictures of the rows that left.
    pub fn end(&self, ui: &egui::Ui) {
        let Ok(l) = self.list.lock() else { return };
        for (shapes, since) in &l.gone {
            let t = eased((ui.input(|i| i.time) - since) as f32, CLOSE);
            if t < 1.0 {
                replay(ui.painter(), shapes, 1.0 - t, TSTransform::IDENTITY);
                ui.ctx().request_repaint();
            }
        }
    }
}

/// A tick box whose tick is drawn as it goes on and fades as it goes off.
pub fn check(ui: &mut egui::Ui, on: &mut bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    let from = next_shape(ui);
    let res = ui.checkbox(on, text.into());
    let t = over(ui.ctx(), res.id.with("tick"), *on, TIME, CLOSE);
    if t <= 0.0 || t >= 1.0 {
        return res;
    }
    // The tick as egui painted it, or, while it goes, where egui would.
    let mut tick = None;
    let mut frame = None;
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(ui.layer_id());
        for k in from.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(k), |s| match &s.shape {
                Shape::Path(p) if p.points.len() == 3 => {
                    tick = Some((<[egui::Pos2; 3]>::try_from(&p.points[..]).unwrap_or_default(), s.clip_rect));
                    s.shape = Shape::Noop;
                }
                Shape::Rect(r) if (r.rect.width() - r.rect.height()).abs() < 1.0 => frame = Some(r.rect),
                _ => {}
            });
        }
    });
    let Some(points) = tick.map(|t| t.0).or(frame.map(|f| {
        let r = Rect::from_center_size(f.center(), egui::Vec2::splat(ui.spacing().icon_width_inner));
        [r.left_center(), r.center_bottom(), r.right_top()]
    })) else { return res };
    let ink = ui.style().interact(&res).fg_stroke;
    let (points, ink) = if *on { (part(points, t), ink) } else { (points.to_vec(), egui::Stroke::new(ink.width, ink.color.gamma_multiply(t))) };
    ui.painter().add(Shape::line(points, ink));
    res
}

/// The first `t` of a bent line, by length.
fn part([a, b, c]: [egui::Pos2; 3], t: f32) -> Vec<egui::Pos2> {
    let (first, second) = (a.distance(b), b.distance(c));
    let far = t * (first + second);
    if far <= first { vec![a, a.lerp(b, far / first.max(0.001))] } else { vec![a, b, b.lerp(c, (far - first) / second.max(0.001))] }
}

/// Whether the system asks for no movement: Windows "Animation effects" off.
/// `OPENVIEW_STILL=1` does the same, for testing.
pub fn reduced() -> bool {
    #[cfg(windows)]
    fn system() -> bool {
        #[link(name = "user32")]
        extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, out: *mut i32, ini: u32) -> i32;
        }
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        let mut on = 1i32;
        // SAFETY: this query writes one BOOL through the pointer, which outlives the call.
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on, 0) };
        ok != 0 && on == 0
    }
    #[cfg(not(windows))]
    fn system() -> bool {
        false
    }
    static FORCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FORCED.get_or_init(|| std::env::var_os("OPENVIEW_STILL").is_some()) || system()
}

/// Seconds for light to turn to dark, and back.
const THEME: f32 = 0.2;

#[derive(Clone, Copy)]
struct Fade {
    shown: bool,
    asked: Option<u64>,
    since: f64,
}

#[derive(Clone)]
struct Picture(egui::TextureHandle);

/// The theme to draw this frame, when `dark` is wanted. A change photographs the window as
/// it is first, so that `fade_paint` can clear that picture away over the new theme.
pub fn fade_theme(ctx: &egui::Context, dark: bool) -> bool {
    let id = Id::unique("theme-fade");
    let picture = Id::unique("theme-picture");
    let (now, pass) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr());
    let mut fade = ctx.data(|d| d.get_temp::<Fade>(id)).unwrap_or(Fade { shown: dark, asked: None, since: 0.0 });
    let came = ctx.data(|d| d.get_temp::<Picture>(picture)).is_some();
    match fade.asked {
        Some(at) if came || pass > at + 6 => fade = Fade { shown: dark, asked: None, since: now },
        Some(_) => ctx.request_repaint(),
        None if fade.shown != dark && still(ctx) => fade.shown = dark,
        None if fade.shown != dark => {
            fade.asked = Some(pass);
            ctx.data_mut(|d| d.remove::<Picture>(picture));
            let keep = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |shot| {
                let texture = keep.load_texture("theme", shot, egui::TextureOptions::LINEAR);
                keep.data_mut(|d| d.insert_temp(Id::unique("theme-picture"), Picture(texture)));
                keep.request_repaint();
            })));
            ctx.request_repaint();
        }
        None => {}
    }
    ctx.data_mut(|d| d.insert_temp(id, fade));
    fade.shown
}

/// The old theme's picture, going. Call once, when everything else was painted.
pub fn fade_paint(ctx: &egui::Context) {
    let picture = Id::unique("theme-picture");
    let Some(fade) = ctx.data(|d| d.get_temp::<Fade>(Id::unique("theme-fade"))) else { return };
    if fade.asked.is_some() {
        return;
    }
    let Some(texture) = ctx.data(|d| d.get_temp::<Picture>(picture)) else { return };
    let t = entered(ctx, (ctx.input(|i| i.time) - fade.since) as f32, THEME);
    if t >= 1.0 {
        ctx.data_mut(|d| d.remove::<Picture>(picture));
        return;
    }
    let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    ctx.layer_painter(LayerId::new(Order::Debug, picture)).image(texture.0.id(), ctx.viewport_rect(), uv, Color32::WHITE.gamma_multiply(1.0 - t));
}

/// Seconds that the line of a reached alert swells and settles.
const PULSE: f32 = 0.9;

fn pulse_id(level: f64) -> Id {
    Id::unique(("alert-pulse", level.to_bits()))
}

/// The alert at `level` was reached: its line swells once.
pub fn pulse_start(ctx: &egui::Context, level: f64) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(pulse_id(level), now));
}

/// 0 to 1 and back to 0, once, after `pulse_start`; None when it is over.
pub fn pulse(ctx: &egui::Context, level: f64) -> Option<f32> {
    let since = ctx.data(|d| d.get_temp::<f64>(pulse_id(level)))?;
    let age = (ctx.input(|i| i.time) - since) as f32;
    if !(0.0..PULSE).contains(&age) {
        return None;
    }
    ctx.request_repaint();
    Some((std::f32::consts::PI * easing::sin_in_out(age / PULSE)).sin().max(0.0))
}

/// Draw a floating box `by` lower than its place, as while a sheet is pulled down. Before
/// `opened`, so that its picture on the way out starts from there.
pub fn lower(ctx: &egui::Context, layer: LayerId, by: f32) {
    if by != 0.0 {
        ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            let end = list.next_idx();
            list.transform_after_rounding_range(ShapeIdx(0), end, TSTransform::from_translation(vec2(0.0, by)));
        });
    }
}

/// A floating box `t` there, a little smaller about its middle until it is all there.
pub fn swell(res: &egui::Response, t: f32) {
    own(&res.ctx, res.layer_id);
    if t < 1.0 && !still(&res.ctx) {
        let by = about(res.rect.center(), 0.95 + 0.05 * t);
        res.ctx.graphics_mut(|g| {
            let list = g.entry(res.layer_id);
            let end = list.next_idx();
            list.transform_after_rounding_range(ShapeIdx(0), end, by);
        });
    }
}

/// A box that keeps its own movement; `Stage` leaves its layer alone.
fn own(ctx: &egui::Context, layer: LayerId) {
    ctx.data_mut(|d| d.insert_temp(layer.id.with("own-layer"), true));
}

/// What a floating box last looked like while open, for its way out.
#[derive(Clone)]
struct Kept {
    shapes: Arc<Vec<ClippedShape>>,
    rect: Rect,
    t: f32,
}

/// How a dialog comes: from the press that opened it, or up from the foot.
#[derive(Clone, Copy, PartialEq)]
pub enum From {
    Point(egui::Pos2),
    Below,
}

impl From {
    fn at(self, rect: Rect, t: f32) -> TSTransform {
        match self {
            // No smaller than this, or it would seem to come out of nothing.
            From::Point(p) => about(p, 0.95 + 0.05 * t),
            From::Below => TSTransform::from_translation(vec2(0.0, (1.0 - t) * rect.height())),
        }
    }

    /// A sheet is solid as it slides: it comes from outside the window.
    pub fn opacity(self, t: f32) -> f32 {
        if self == From::Below { (t * 3.0).min(1.0) } else { t }
    }
}

/// Call after a dialog was painted `t` open; says how it was moved.
pub fn opened(ctx: &egui::Context, layer: LayerId, rect: Rect, from: From, t: f32) -> TSTransform {
    own(ctx, layer);
    // The layer stays where it is: only its picture moves, and is put back by itself.
    let shapes = ctx.graphics(|g| g.get(layer).map(|l| l.all_entries().cloned().collect()).unwrap_or_default());
    ctx.data_mut(|d| d.insert_temp(layer.id.with("kept"), Kept { shapes: Arc::new(shapes), rect, t }));
    let by = if still(ctx) { TSTransform::IDENTITY } else { from.at(rect, t) };
    if t < 1.0 {
        ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            let end = list.next_idx();
            list.transform_after_rounding_range(ShapeIdx(0), end, by);
        });
    }
    by
}

/// Its last picture on the way out, whatever became of what it showed: where it is now, or
/// None when there is no picture.
pub fn closing(ctx: &egui::Context, layer: LayerId, from: From, t: f32) -> Option<Rect> {
    let kept = ctx.data(|d| d.get_temp::<Kept>(layer.id.with("kept")))?;
    let by = from.at(kept.rect, t);
    replay(&ctx.layer_painter(layer), &kept.shapes, (from.opacity(t) / from.opacity(kept.t).max(0.01)).min(1.0), by);
    Some(by * kept.rect)
}

pub fn closed(ctx: &egui::Context, layer: LayerId) {
    ctx.data_mut(|d| d.remove::<Kept>(layer.id.with("kept")));
}

/// Move the picture of a floating box that keeps its own time.
pub fn slide(res: &egui::Response, by: egui::Vec2) {
    own(&res.ctx, res.layer_id);
    if by != egui::Vec2::ZERO && !still(&res.ctx) {
        res.ctx.graphics_mut(|g| {
            let list = g.entry(res.layer_id);
            let end = list.next_idx();
            list.transform_after_rounding_range(ShapeIdx(0), end, TSTransform::from_translation(by));
        });
    }
}

/// How a button is painted now, and where that is going.
struct Touch {
    /// Its colour and edge without the pointer.
    rest: Color32,
    edge: egui::Stroke,
    from: Color32,
    to: Color32,
    shown: Color32,
    since: f64,
    down: (bool, f32, f64, f32),
}

/// A colour a little nearer to white, or to black where it is light.
fn lifted(c: Color32) -> Color32 {
    c.lerp_to_gamma(if c.intensity() < 0.6 { Color32::WHITE } else { Color32::BLACK }, 0.08)
}

struct Popup {
    since: f64,
    /// Where it grows from; None only fades, as what no press opened.
    from: Option<egui::Pos2>,
    shapes: Vec<ClippedShape>,
    rect: Rect,
}

/// egui changes a button's colour, opens a menu and removes one from one frame to the next.
/// This works on what was painted, after everything was: it fades the colours, presses the
/// buttons in, grows what opens and fades the last picture of what closed.
#[derive(Default)]
pub struct Stage {
    popups: HashMap<LayerId, Popup>,
    /// Per chart cell: what it showed, and a fingerprint of it.
    cells: HashMap<usize, (u64, Vec<ClippedShape>)>,
    /// When each was taken.
    taken: HashMap<usize, Instant>,
    fading: Vec<(Vec<ClippedShape>, Instant)>,
    /// Menus on their way out: the picture, where it shrinks to, its box.
    leaving: Vec<(Popup, f64)>,
    touches: HashMap<Id, Touch>,
    /// The last press, for what grows out of it.
    pressed: Option<(egui::Pos2, f64)>,
    /// The grounds of everything as high as a button, last frame.
    grounds: Vec<(LayerId, Rect, Color32, egui::Stroke)>,
}

/// Sizes a button can have.
fn like_a_button(r: Rect) -> bool {
    (12.0..=72.0).contains(&r.height()) && (12.0..=720.0).contains(&r.width())
}

fn same(a: Rect, b: Rect) -> bool {
    (a.min - b.min).abs().max_elem() < 1.6 && (a.max - b.max).abs().max_elem() < 1.6
}

impl Stage {
    /// Remember a cell's picture; a new fingerprint sends the old picture away.
    pub fn cell(&mut self, ctx: &egui::Context, index: usize, print: u64, shapes: impl FnOnce() -> Vec<ClippedShape>) {
        let same = self.cells.get(&index).is_some_and(|c| c.0 == print);
        // A picture is thousands of shapes, and every change comes from the person or an agent.
        // While nobody does anything one a second is enough; what moved since is a price.
        let quiet = ctx.input(|i| i.events.is_empty() && !i.pointer.any_down()) && !ctx.requested_repaint_last_pass();
        if same && quiet && self.taken.get(&index).is_some_and(|t| t.elapsed().as_secs_f32() < 1.0) {
            return;
        }
        self.taken.insert(index, Instant::now());
        let mut shapes = shapes();
        // Not its ground: half clear, that would dim what is the same in both pictures.
        shapes.retain(|s| {
            let r = s.shape.visual_bounding_rect();
            !(matches!(s.shape, Shape::Rect(_) | Shape::Mesh(_)) && r.width() > s.clip_rect.width() * 0.6 && r.height() > s.clip_rect.height() * 0.6)
        });
        if let Some((old, before)) = self.cells.insert(index, (print, shapes)) {
            if old != print && !before.is_empty() {
                self.fading.push((before, Instant::now()));
            }
        }
    }

    /// Cells from `count` on are no longer on screen.
    pub fn keep_cells(&mut self, count: usize) {
        let gone: Vec<usize> = self.cells.keys().copied().filter(|&i| i >= count).collect();
        for i in gone {
            if let Some((_, shapes)) = self.cells.remove(&i).filter(|c| !c.1.is_empty()) {
                self.fading.push((shapes, Instant::now()));
            }
        }
    }

    /// Draw fading chart pictures; call after the cells are painted.
    pub fn paint_cells(&self, painter: &egui::Painter) {
        for (shapes, since) in &self.fading {
            let gone = entered(painter.ctx(), since.elapsed().as_secs_f32(), CLOSE);
            replay(painter, shapes, 1.0 - gone, TSTransform::IDENTITY);
        }
    }

    /// Call once, when everything of the frame was painted.
    pub fn finish(&mut self, ctx: &egui::Context) {
        if still(ctx) {
            *self = Stage { cells: std::mem::take(&mut self.cells), ..Stage::default() };
            return;
        }
        self.buttons(ctx);
        self.boxes(ctx);
        self.fading.retain(|f| f.1.elapsed().as_secs_f32() < CLOSE);
        if !self.fading.is_empty() {
            ctx.request_repaint();
        }
    }

    fn buttons(&mut self, ctx: &egui::Context) {
        let (now, dt) = clock(ctx);
        let mut ids: Vec<Id> = ctx.interaction_snapshot(|s| s.hovered.iter().copied().collect());
        let hot = ids.len();
        ids.extend(self.touches.keys().copied().filter(|id| !ids[..hot].contains(id)).collect::<Vec<_>>());
        let mut moving = false;
        for (n, id) in ids.into_iter().enumerate() {
            let hot = n < hot;
            let Some(res) = ctx.read_response(id).filter(|r| r.sense.senses_click() && like_a_button(r.rect)) else {
                self.touches.remove(&id);
                continue;
            };
            let own = ctx.data(|d| d.get_temp::<bool>(id.with("own-hover"))).is_some();
            let place = |s: &ClippedShape| matches!(&s.shape, Shape::Rect(r) if same(r.rect, res.rect));
            let found = ctx.graphics(|g| {
                let list = g.get(res.layer_id)?;
                let at = list.all_entries().position(place)?;
                let Shape::Rect(r) = &list.all_entries().nth(at)?.shape else { return None };
                // The button's own words and icons follow its ground.
                let room = res.rect.expand(2.0);
                let end = at + 1 + list.all_entries().skip(at + 1).take(12).take_while(|s| matches!(s.shape, Shape::Noop) || room.contains_rect(s.shape.visual_bounding_rect())).count();
                Some((at, end, r.fill))
            });
            let Some((at, end, painted)) = found else {
                self.touches.remove(&id);
                continue;
            };
            // Before the pointer came: as it was painted in the frame before.
            let touch = self.touches.entry(id).or_insert_with(|| {
                let rest = self.grounds.iter().find(|g| g.0 == res.layer_id && same(g.1, res.rect)).map_or((Color32::TRANSPARENT, egui::Stroke::NONE), |g| (g.2, g.3));
                let (rest, edge) = rest;
                Touch { rest, edge, from: rest, to: rest, shown: rest, since: f64::MIN, down: (false, 0.0, f64::MIN, 0.0) }
            });
            let button = !res.sense.senses_drag();
            // One with a colour of its own answers too, though egui paints it the same.
            let to = if hot && button && painted == touch.rest && painted.a() > 200 { lifted(painted) } else { painted };
            if own {
                (touch.from, touch.to, touch.shown) = (painted, painted, painted);
            } else if to != touch.to {
                (touch.from, touch.to, touch.since) = (touch.shown, to, now - dt);
            }
            let t = eased((now - touch.since) as f32, if hot { HOVER } else { CLOSE });
            touch.shown = if t >= 1.0 { touch.to } else { touch.from.lerp_to_gamma(touch.to, t) };
            let down = button && res.is_pointer_button_down_on();
            let press = &mut touch.down;
            if press.0 != down {
                *press = (down, press.3, now - dt, press.3);
            }
            press.3 = glide(press.1, down, (now - press.2) as f32, (PRESS, CLOSE));
            let (shown, pressed) = (touch.shown, press.3);
            let busy = t < 1.0 || pressed != f32::from(u8::from(down));
            moving |= busy;
            // egui rings a pressed button as it rings the keyboard's; a press shows by itself.
            let ring = button && (down || res.clicked()) && !res.has_focus();
            let edge = touch.edge;
            if shown != painted || pressed > 0.0 || ring {
                ctx.graphics_mut(|g| {
                    let list = g.entry(res.layer_id);
                    list.mutate_shape(ShapeIdx(at), |s| {
                        if let Shape::Rect(r) = &mut s.shape {
                            r.fill = shown;
                            if ring {
                                r.stroke = edge;
                            }
                        }
                    });
                    if pressed > 0.0 {
                        // Under a press it gives a little; a long one no more than a short one.
                        let give = (4.0 / res.rect.width().max(1.0)).min(0.04) * pressed;
                        list.transform_after_rounding_range(ShapeIdx(at), ShapeIdx(end), about(res.rect.center(), 1.0 - give));
                    }
                });
            }
            if !hot && !busy {
                self.touches.remove(&id);
            }
        }
        if moving {
            ctx.request_repaint();
        }
        self.grounds.clear();
        let layers: Vec<LayerId> = ctx.memory(|m| m.layer_ids().collect());
        ctx.graphics(|g| {
            for layer in layers {
                let Some(list) = g.get(layer) else { continue };
                self.grounds.extend(list.all_entries().filter_map(|s| match &s.shape {
                    Shape::Rect(r) if like_a_button(r.rect) => Some((layer, r.rect, r.fill, r.stroke)),
                    _ => None,
                }));
            }
        });
    }

    /// Menus, lists, tooltips and floating bars.
    fn boxes(&mut self, ctx: &egui::Context) {
        let (now, dt) = clock(ctx);
        let quick = jumped(ctx);
        let screen = ctx.content_rect();
        let layers: Vec<(LayerId, Rect)> = ctx.memory(|m| {
            let floats = |l: &LayerId| matches!(l.order, Order::Middle | Order::Foreground | Order::Tooltip) && m.areas().is_visible(l);
            m.layer_ids().filter(floats).filter_map(|l| Some((l, m.area_rect(l.id)?))).collect()
        });
        if let Some(p) = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.latest_pos()).flatten()) {
            self.pressed = Some((p, now));
        }
        let press = self.pressed.filter(|p| now - p.1 < 0.6 || ctx.input(|i| i.pointer.any_down())).map(|p| p.0);
        let mut open = HashMap::new();
        let mut moving = false;
        for (layer, rect) in layers {
            if ctx.data(|d| d.get_temp::<bool>(layer.id.with("own-layer"))).is_some() || rect.width() > screen.width() * 0.95 && rect.height() > screen.height() * 0.95 {
                continue;
            }
            let end = ctx.graphics(|g| g.get(layer).map_or(ShapeIdx(0), |l| l.next_idx()));
            if end.0 == 0 {
                continue;
            }
            let mut popup = self.popups.remove(&layer).unwrap_or_else(|| Popup {
                since: if quick { f64::MIN } else { now - dt },
                from: press.filter(|p| layer.order != Order::Tooltip && rect.expand(80.0).contains(*p)).map(|p| rect.clamp(p)),
                shapes: Vec::new(),
                rect,
            });
            popup.rect = rect;
            let t = eased((now - popup.since) as f32, MENU);
            if t < 1.0 {
                moving = true;
                let by = popup.by(t);
                ctx.graphics_mut(|g| g.entry(layer).transform_after_rounding_range(ShapeIdx(0), end, by));
            }
            popup.shapes = ctx.graphics(|g| g.get(layer).map(|l| l.all_entries().cloned().collect()).unwrap_or_default());
            open.insert(layer, popup);
        }
        for (_, popup) in std::mem::replace(&mut self.popups, open) {
            if !quick {
                self.leaving.push((popup, now - dt));
            }
        }
        self.leaving.retain(|l| ((now - l.1) as f32) < MENU);
        let top = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("ghosts")));
        for (popup, since) in &self.leaving {
            let t = 1.0 - eased((now - since) as f32, MENU);
            let by = popup.by(t);
            replay(&top, &popup.shapes, t, by);
        }
        if moving || !self.leaving.is_empty() {
            ctx.request_repaint();
        }
    }

    /// The glass under each menu: its box as it is drawn this frame, and how clear it is.
    pub fn glass(&self, ctx: &egui::Context) -> Vec<(Rect, f32)> {
        let now = ctx.input(|i| i.time);
        let menu = |l: &&LayerId| l.order == Order::Foreground;
        let open = self.popups.iter().filter(|p| menu(&p.0)).map(|(_, p)| (p, eased((now - p.since) as f32, MENU)));
        let leaving = self.leaving.iter().map(|(p, since)| (p, 1.0 - eased((now - since) as f32, MENU)));
        open.chain(leaving).map(|(p, t)| (p.by(t) * p.rect, t)).collect()
    }
}

impl Popup {
    fn by(&self, t: f32) -> TSTransform {
        self.from.map_or(TSTransform::from_translation(vec2(0.0, -3.0 * (1.0 - t))), |p| about(p, 0.96 + 0.04 * t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIALOG: (f32, f32) = (TIME, CLOSE);

    #[test]
    fn an_interrupted_open_turns_round_without_a_jump() {
        let half = glide(0.0, true, TIME / 3.0, DIALOG);
        assert!(half > 0.5 && half < 1.0, "ease-out is past half early: {half}");
        assert_eq!(glide(half, false, 0.0, DIALOG), half);
        assert_eq!(glide(half, false, CLOSE, DIALOG), 0.0);
        assert_eq!(glide(0.0, true, TIME, DIALOG), 1.0);
        assert!((0..1000).all(|k| glide(k as f32 / 999.0, true, TIME, DIALOG) == 1.0));
    }

    #[test]
    fn nothing_overshoots_or_turns_back_and_all_settles() {
        for times in [DIALOG, (PRESS, CLOSE), (HOVER, CLOSE), (MENU, MENU)] {
            for from in [0.0, 0.31, 0.77, 1.0] {
                for on in [true, false] {
                    let steps: Vec<f32> = (0..=400).map(|k| glide(from, on, k as f32 * 0.001, times)).collect();
                    let end = if on { 1.0 } else { 0.0 };
                    assert!(steps.windows(2).all(|w| if on { w[1] >= w[0] } else { w[1] <= w[0] }), "{from} {on}");
                    assert!(steps.iter().all(|v| (0.0..=1.0).contains(v)));
                    assert_eq!(steps[400], end);
                }
            }
        }
    }

    #[test]
    fn a_follower_never_passes_its_target_and_ends_on_it() {
        for (from, to) in [(0.0, 100.0), (2650.0, 1.1), (-5.0, 0.0)] {
            for dt in [0.002_f32, 0.016, 0.05] {
                let mut v: f64 = from;
                for _ in 0..1000 {
                    let next = nearer(v, to, 14.0, dt);
                    assert!((next - to) * (from - to) >= 0.0 && (next - to).abs() <= (v - to).abs());
                    v = next;
                }
                assert_eq!(v, to);
            }
        }
    }

    /// Frames of 10 ms, as the app would run them.
    fn frames(count: usize, mut each: impl FnMut(&mut egui::Ui, usize)) -> Vec<bool> {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = MENU);
        (0..count)
            .map(|k| {
                let input = egui::RawInput { time: Some(1.0 + k as f64 * 0.01), predicted_dt: 0.01, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0))), ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| each(ui, k));
                out.textures_delta.clear();
                out.viewport_output.values().any(|v| v.repaint_delay.is_zero())
            })
            .collect()
    }

    #[test]
    fn the_mark_slides_straight_and_then_asks_for_nothing() {
        let (a, b) = (Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(40.0, 20.0)), Rect::from_min_size(egui::pos2(100.0, 0.0), vec2(60.0, 20.0)));
        let mut seen = Vec::new();
        let asked = frames(40, |ui, k| {
            let (key, to) = if k < 5 { (0, a) } else { (1, b) };
            seen.push(slid(ui.ctx(), Id::unique("t"), key, to));
        });
        assert_eq!((seen[4], seen[39]), (a, b));
        for w in seen.windows(2) {
            assert!(w[1].left() >= w[0].left() && w[1].right() >= w[0].right());
            // Between the two sizes all the way: no stretch, no squash.
            assert!((40.0 - 0.01..=60.01).contains(&w[1].width()), "{}", w[1].width());
        }
        assert!(asked[6] && !asked[39] && !asked[30], "{asked:?}");
    }

    #[test]
    fn a_key_skips_the_movement() {
        let mut seen = Vec::new();
        frames(10, |ui, k| {
            if k == 5 {
                jump(ui.ctx());
            }
            seen.push(presence(ui.ctx(), Id::unique("p"), k >= 5));
        });
        assert_eq!((seen[4], seen[5]), (0.0, 1.0));
    }

    #[test]
    fn a_moved_row_starts_where_it_was_drawn() {
        let mut l = List::default();
        l.take(&[1, 2, 3], 30.0, 0.0, f64::MIN);
        assert!(l.rows.values().all(|r| r.off(0.0) == 0.0));
        // The first closes: the others are still where they were, then glide up.
        l.take(&[2, 3], 30.0, 1.0, 1.0);
        assert_eq!((l.rows[&2].off(1.0), l.rows[&3].off(1.0)), (30.0, 30.0));
        let half = l.rows[&2].off(1.05);
        assert!(half > 0.0 && half < 30.0);
        // Another change on the way goes on from there.
        l.take(&[3, 2], 30.0, 1.05, 1.05);
        assert!((l.rows[&2].off(1.05) - (half - 30.0)).abs() < 0.01);
        assert_eq!(l.rows[&2].off(1.05 + f64::from(TIME)), 0.0);
    }

    #[test]
    fn revealed_content_grows_to_its_height_and_folds_to_nothing() {
        let mut tops = Vec::new();
        let asked = frames(80, |ui, k| {
            let start = ui.cursor().top();
            reveal(ui, "r", (10..45).contains(&k), |ui| ui.allocate_space(vec2(50.0, 40.0)));
            tops.push(ui.cursor().top() - start);
        });
        assert_eq!((tops[5], tops[79]), (0.0, 0.0));
        let full = tops[40];
        assert!(full >= 40.0);
        assert!(tops[10..40].windows(2).all(|w| w[1] >= w[0] - 0.01) && tops[45..].windows(2).all(|w| w[1] <= w[0] + 0.01), "{tops:?}");
        assert!(!asked[40] && !asked[79]);
    }

    #[test]
    fn a_tick_is_drawn_from_its_start() {
        let p = [egui::pos2(0.0, 0.0), egui::pos2(3.0, 4.0), egui::pos2(9.0, -4.0)];
        assert_eq!(part(p, 1.0), p.to_vec());
        assert_eq!(part(p, 1.0 / 3.0).last(), Some(&p[1]));
        assert_eq!(part(p, 0.0), vec![p[0], p[0]]);
    }

    #[test]
    fn only_changed_or_removed_cells_fade() {
        let ctx = egui::Context::default();
        let picture = || vec![ClippedShape { clip_rect: Rect::EVERYTHING, shape: Shape::Noop, transform_after_tessellation: TSTransform::IDENTITY }];
        let mut g = Stage::default();
        g.cell(&ctx, 0, 1, picture);
        g.cell(&ctx, 0, 1, picture);
        assert_eq!(g.fading.len(), 0);
        g.cell(&ctx, 0, 2, picture);
        g.cell(&ctx, 1, 7, picture);
        g.keep_cells(1);
        assert_eq!(g.fading.len(), 2);
    }
}
