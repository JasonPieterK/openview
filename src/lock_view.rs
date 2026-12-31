//! The child lock on screen, and the MetaTrader switches: what may come in and go out.

use super::*;
use openview::lock::{valid, Answer, Lock, LONGEST, SHORTEST};
use openview::mt5::{CHARTS_OFF, LOCKED};

/// What the PIN is asked for.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// The first PIN, or another one, and the same again.
    New,
    Again,
    /// The present one, before it may be changed.
    Old,
    Unlock,
}

#[derive(Default)]
pub(super) struct Guard {
    lock: Lock,
    asking: Option<Step>,
    /// The last one asked for, while its card fades out.
    shown: Option<Step>,
    typed: String,
    /// The new PIN as it was typed first.
    first: String,
    said: String,
    /// Lock as soon as the PIN is set.
    then_lock: bool,
    enter: bool,
    /// When something was last pressed on the card.
    heard: Option<Instant>,
}

/// What an agent may still ask while the app is locked: reading, nothing else.
const READS: [&str; 10] = ["get_chart", "account", "candles", "symbols", "watchlist", "news", "history", "indicator_history", "risk_size", "screenshot"];

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

impl Guard {
    pub fn load(state: &std::path::Path) -> Guard {
        Guard { lock: Lock::load(state), ..Guard::default() }
    }

    pub fn on(&self) -> bool {
        self.lock.on()
    }

    /// The app under it takes nothing: it is locked, or the PIN card is up.
    pub fn covers(&self) -> bool {
        self.on() || self.asking.is_some()
    }

    fn ask(&mut self, step: Option<Step>) {
        self.asking = step;
        self.shown = step.or(self.shown);
        self.typed.clear();
        self.said.clear();
        self.enter = false;
        self.heard = Some(Instant::now());
        if step != Some(Step::Again) {
            self.first.clear();
        }
    }

    fn digit(&mut self, c: char) {
        if c.is_ascii_digit() && self.typed.len() < LONGEST {
            self.typed.push(c);
            self.said.clear();
        }
        self.heard = Some(Instant::now());
    }

    /// Everything typed, scrolled, pinched or dropped ends here; only the pointer goes on, to
    /// the card and the button above the app.
    pub fn swallow(&mut self, raw: &mut egui::RawInput) {
        use egui::{Event, Key};
        if !self.covers() {
            return;
        }
        for e in &raw.events {
            match e {
                Event::Text(t) if t.chars().all(|c| c.is_ascii_digit()) => {
                    if self.asking.is_none() {
                        self.ask(Some(Step::Unlock));
                    }
                    t.chars().for_each(|c| self.digit(c));
                }
                Event::Key { key: Key::Backspace, pressed: true, .. } => _ = self.typed.pop(),
                Event::Key { key: Key::Enter, pressed: true, .. } if self.asking.is_some() => self.enter = true,
                Event::Key { key: Key::Escape, pressed: true, .. } => self.ask(None),
                _ => {}
            }
        }
        // A key let go is told, or it would count as held down after the lock.
        raw.events.retain(|e| matches!(e, Event::PointerMoved(_) | Event::PointerGone | Event::WindowFocused(_) | Event::Key { pressed: false, .. } | Event::PointerButton { button: egui::PointerButton::Primary, .. }));
        raw.events.push(Event::ModifiersChanged(egui::Modifiers::NONE));
        raw.hovered_files.clear();
        raw.dropped_files.clear();
    }

    /// Why an agent's call is refused.
    pub fn refuses(&self, tool: &str) -> Option<&'static str> {
        (self.on() && !READS.contains(&tool)).then_some(LOCKED)
    }
}

/// The market a price or candle is of.
fn market(e: &Event) -> Option<&Symbol> {
    match e {
        Event::History(k, _) | Event::Loading(k, _) | Event::NoData(k, _) | Event::Bar(k, _) | Event::Older(k, ..) | Event::Extend(k, _) => Some(&k.0),
        Event::Quote(s, ..) | Event::BidAsk(s, ..) => Some(s),
        _ => None,
    }
}

impl App {
    /// Whether charts and prices of this market are switched off.
    pub(super) fn dark(&self, src: Source) -> bool {
        src == Source::Mt5 && !self.trade.prefs.mt5.charts
    }

    /// A price or candle that was on its way when its charts were switched off.
    pub(super) fn unwanted(&self, e: &Event) -> bool {
        market(e).is_some_and(|s| self.dark(s.src))
    }

    /// Passes the switches and the lock on, and clears the charts just switched off.
    pub(super) fn switches(&mut self) {
        self.trade.held = self.guard.on();
        if !self.feeds.guard(self.trade.gate()) {
            return;
        }
        let src = Source::Mt5;
        self.bars.retain(|k, _| k.0.src != src);
        self.nodata.retain(|k, _| k.0.src != src);
        self.loading.retain(|k, _| k.0.src != src);
        self.depth.retain(|k, _| k.0.src != src);
        self.quotes.retain(|s, _| s.src != src);
        self.books.retain(|s, _| s.src != src);
        self.ticks.retain(|s, _| s.src != src);
        self.first_quote.retain(|s, _| s.src != src);
        self.needed.clear();
        self.refresh();
    }

    /// What of MetaTrader is switched off, in a word.
    pub(super) fn mt5_off(&self) -> Option<&'static str> {
        let on = self.trade.prefs.mt5;
        // A phone has only the charts.
        match (on.charts, on.trading || cfg!(target_os = "android")) {
            (true, true) => None,
            (true, false) => Some("trading off"),
            (false, _) if cfg!(target_os = "android") || !on.trading => Some("off"),
            (false, _) => Some("charts off"),
        }
    }

    /// The padlock: locks at once, or asks for a first PIN.
    pub(super) fn press_lock(&mut self, ctx: &egui::Context) {
        if self.guard.lock.has_pin() {
            self.lock_now(ctx);
        } else {
            self.guard.then_lock = true;
            self.guard.ask(Some(Step::New));
        }
    }

    fn lock_now(&mut self, ctx: &egui::Context) {
        self.guard.ask(None);
        self.guard.shown = None;
        if let Err(why) = self.guard.lock.lock() {
            self.toast = Some((openview::errors::SAVE.report(&why), Instant::now()));
        }
        // An order box, a menu or a tool in hand does not stay open under it.
        self.close_dialogs(u32::MAX);
        egui::Popup::close_all(ctx);
        self.tool = None;
        self.pending.clear();
        self.selected = None;
        self.typed_tf.clear();
        ctx.memory_mut(|m| m.stop_text_input());
        self.switches();
    }

    /// Takes the pointer from the app for this frame when something lies over it.
    pub(super) fn hold_pointer(&self, ctx: &egui::Context) -> Option<egui::PointerState> {
        self.guard.covers().then(|| {
            ctx.input_mut(|i| {
                i.smooth_scroll_delta = egui::Vec2::ZERO;
                std::mem::take(&mut i.pointer)
            })
        })
    }

    pub(super) fn lock_layer(&mut self, ctx: &egui::Context, pal: Palette, held: Option<egui::PointerState>) {
        if let Some(pointer) = held {
            ctx.input_mut(|i| i.pointer = pointer);
        }
        // Left alone, the card goes away and the chart is free to see again.
        if self.guard.on() && self.guard.asking.is_some() && self.guard.heard.is_some_and(|t| t.elapsed() > Duration::from_secs(20)) {
            self.guard.ask(None);
        }
        let t = motion::presence(ctx, egui::Id::unique("pin-t"), self.guard.asking.is_some());
        // The pill rises when it locks and sinks when it opens.
        let locked = motion::presence(ctx, egui::Id::unique("lock-t"), self.guard.on());
        if !self.guard.covers() && t <= 0.0 && locked <= 0.0 {
            return;
        }
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("child-lock")).order(egui::Order::Debug).fixed_pos(screen.min).movable(false).constrain(false).fade_in(false).show(ctx, |ui| {
            // Over all of the window, so that nothing below is hovered or pressed.
            let (all, back) = ui.allocate_exact_size(screen.size(), if self.guard.covers() || t > 0.0 { Sense::click_and_drag() } else { Sense::hover() });
            if locked > 0.0 && t < 1.0 {
                self.lock_pill(ui, pal, all, locked * (1.0 - t));
            }
            if let Some(step) = self.guard.shown.filter(|_| t > 0.0) {
                ui.painter().rect_filled(all, 0.0, Color32::from_black_alpha((90.0 * t) as u8));
                let from = motion::next_shape(ui);
                let card = self.pin_card(ui, pal, all, step, t);
                motion::grow(ui, from, all.center(), t);
                if back.clicked() && back.interact_pointer_pos().is_some_and(|p| !card.contains(p)) {
                    self.guard.ask(None);
                }
            }
        });
    }

    fn lock_pill(&mut self, ui: &mut egui::Ui, pal: Palette, all: Rect, t: f32) {
        let size = vec2(170.0, 44.0);
        let at = Rect::from_center_size(pos2(all.center().x, all.bottom() - 40.0 - size.y / 2.0 + 24.0 * (1.0 - t)), size);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(Layout::centered_and_justified(egui::Direction::LeftToRight)));
        ui.set_opacity(t);
        let text = RichText::new(format!("{}  Locked  ·  Unlock", icon::LOCK_SIMPLE)).font(bold(14.0)).color(pal.ink);
        let button = egui::Button::new(text).fill(pal.panel2.to_opaque()).stroke(Stroke::new(1.0, pal.mute.gamma_multiply(0.6))).corner_radius(22).min_size(size);
        if named(ui.add(button), "Unlock OpenView").clicked() && self.guard.asking.is_none() {
            self.guard.ask(Some(Step::Unlock));
        }
    }

    /// The card with the keypad; says where it is.
    fn pin_card(&mut self, ui: &mut egui::Ui, pal: Palette, all: Rect, step: Step, t: f32) -> Rect {
        let low = all.height() < 540.0;
        let key = if low { vec2(64.0, 44.0) } else { vec2(84.0, 48.0) };
        let gap = 6.0;
        let pad = vec2(3.0 * key.x + 2.0 * gap, 4.0 * key.y + 3.0 * gap);
        let inner = if low { vec2((all.width() - 56.0).min(2.0 * pad.x + 40.0), pad.y) } else { vec2(pad.x, pad.y + 236.0) };
        let place = Rect::from_center_size(all.center(), inner);
        let card = place.expand(18.0);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(Layout::top_down(Align::Center)));
        ui.set_opacity(t);
        let round = ui.visuals().window_corner_radius;
        ui.painter().rect(card, round, pal.panel.to_opaque(), Stroke::new(1.0, pal.mute.gamma_multiply(0.35)), egui::StrokeKind::Inside);
        let waits = self.guard.lock.waits(now());
        // A new PIN is not a try.
        let waits = if matches!(step, Step::Unlock | Step::Old) { waits } else { 0 };
        let live = self.guard.asking == Some(step) && waits == 0;
        let mut cancel = false;
        let words = |ui: &mut egui::Ui, guard: &Guard, cancel: &mut bool| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let (title, sub) = match step {
                Step::New => ("Choose a PIN", format!("{SHORTEST} to {LONGEST} digits. It opens OpenView again.")),
                Step::Again => ("Type it again", "The same PIN once more.".to_string()),
                Step::Old => ("Your PIN now", "Then choose another one.".to_string()),
                Step::Unlock => ("OpenView is locked", "Type the PIN to open it.".to_string()),
            };
            ui.label(RichText::new(icon::LOCK_SIMPLE).size(24.0).color(pal.accent));
            ui.label(RichText::new(title).font(bold(18.0)).color(pal.ink));
            let (line, ink) = if waits > 0 {
                (format!("Too many wrong tries. Wait {waits} s."), pal.down)
            } else if guard.said.is_empty() {
                (sub, pal.mute)
            } else {
                (guard.said.clone(), pal.down)
            };
            ui.add(egui::Label::new(RichText::new(line).size(12.5).color(ink)).wrap());
            let slots = guard.typed.len().max(SHORTEST);
            let (r, _) = ui.allocate_exact_size(vec2(slots as f32 * 20.0, 22.0), Sense::hover());
            for k in 0..slots {
                let c = pos2(r.left() + 10.0 + 20.0 * k as f32, r.center().y);
                // Each digit fills its place; the last one empties it again.
                let full = motion::over(ui.ctx(), egui::Id::unique(("pin-dot", k)), k < guard.typed.len(), 0.08, motion::CLOSE);
                ui.painter().circle_stroke(c, 5.0, Stroke::new(1.5, pal.mute.lerp_to_gamma(pal.ink, full)));
                ui.painter().circle_filled(c, 5.5 * full, pal.ink);
            }
            let file = guard.lock.path();
            let forgot = if cfg!(target_os = "android") {
                "Forgot the PIN? Clear OpenView's storage in Android's settings. That also clears its other settings.".to_string()
            } else {
                // Explorer opens the short name as it is.
                let folder = file.parent().unwrap_or(file);
                let folder = if cfg!(windows) && State::path().parent() == Some(folder) { r"%APPDATA%\OpenView".to_string() } else { folder.display().to_string() };
                format!("Forgot the PIN? Close OpenView, delete the file lock.json in the folder {folder}, and open it again.")
            };
            ui.add(egui::Label::new(RichText::new(forgot).size(11.0).color(pal.mute)).wrap());
            *cancel = ui.add(egui::Button::new("Cancel").min_size(vec2(120.0, if kit::finger() { 44.0 } else { 30.0 }))).clicked();
        };
        let keys = |ui: &mut egui::Ui, guard: &mut Guard| {
            let (r, _) = ui.allocate_exact_size(pad, Sense::hover());
            for (k, face) in ["1", "2", "3", "4", "5", "6", "7", "8", "9", icon::BACKSPACE, "0", icon::CHECK].into_iter().enumerate() {
                let at = Rect::from_min_size(r.min + vec2((k % 3) as f32 * (key.x + gap), (k / 3) as f32 * (key.y + gap)), key);
                let ok = k == 11;
                let ready = live && (!ok || guard.typed.len() >= SHORTEST);
                let text = RichText::new(face).font(bold(18.0)).color(if ok && ready { pal.on } else { pal.ink });
                let button = egui::Button::new(text).fill(if ok && ready { pal.accent } else { pal.panel2 });
                let mut one = ui.new_child(egui::UiBuilder::new().max_rect(at).id_salt(k));
                one.add_enabled_ui(ready, |ui| {
                    let name = match k {
                        9 => "Delete the last digit",
                        11 => "OK",
                        _ => face,
                    };
                    if named(ui.add_sized(key, button), name).clicked() {
                        match k {
                            9 => _ = guard.typed.pop(),
                            11 => guard.enter = true,
                            _ => face.chars().for_each(|c| guard.digit(c)),
                        }
                        guard.heard = Some(Instant::now());
                    }
                });
            }
        };
        if low {
            let words_wide = place.width() - pad.x - 20.0;
            let mut left = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(place.min, vec2(words_wide, pad.y))).layout(Layout::top_down(Align::Center)));
            words(&mut left, &self.guard, &mut cancel);
            let mut right = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(place.min + vec2(words_wide + 20.0, 0.0), pad)));
            keys(&mut right, &mut self.guard);
        } else {
            let mut top = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(place.min, vec2(pad.x, 226.0))).layout(Layout::top_down(Align::Center)));
            motion::page(&mut top, "pin-step", step as usize, |ui| words(ui, &self.guard, &mut cancel));
            let mut foot = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(place.left(), place.bottom() - pad.y), place.max)));
            keys(&mut foot, &mut self.guard);
        }
        if cancel {
            self.guard.ask(None);
        } else if std::mem::take(&mut self.guard.enter) && live {
            self.pin_typed(ui.ctx(), step);
        }
        card
    }

    fn pin_typed(&mut self, ctx: &egui::Context, step: Step) {
        let pin = self.guard.typed.clone();
        if !valid(&pin) {
            self.guard.said = format!("A PIN has {SHORTEST} to {LONGEST} digits.");
            return;
        }
        match step {
            Step::New => {
                self.guard.ask(Some(Step::Again));
                self.guard.first = pin;
            }
            Step::Again if pin != self.guard.first => {
                self.guard.ask(Some(Step::New));
                self.guard.said = "The two were not the same. Choose again.".into();
            }
            Step::Again => match self.guard.lock.set_pin(&pin) {
                Ok(()) if self.guard.then_lock => self.lock_now(ctx),
                Ok(()) => {
                    self.guard.ask(None);
                    self.toast = Some(("The PIN is set.".into(), Instant::now()));
                }
                Err(why) => {
                    self.guard.ask(Some(Step::New));
                    self.guard.said = openview::errors::SAVE.report(&why);
                }
            },
            Step::Old | Step::Unlock => {
                let answer = if step == Step::Old { self.guard.lock.check(&pin, now()) } else { self.guard.lock.unlock(&pin, now()) };
                self.guard.typed.clear();
                match answer {
                    Answer::Right if step == Step::Old => self.guard.ask(Some(Step::New)),
                    Answer::Right => {
                        self.guard.ask(None);
                        self.switches();
                    }
                    Answer::Wrong => self.guard.said = "That is not the PIN.".into(),
                    // Said with the seconds left, for as long as they last.
                    Answer::Wait(_) => {}
                }
            }
        }
    }

    /// Settings, OpenView, General.
    pub(super) fn general_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        settings::two(ui, |ui, side| {
            if side == 0 {
                kit::group(ui, "MetaTrader 5", |ui| {
                    let mt5 = &mut self.trade.prefs.mt5;
                    kit::toggle(ui, icon::CHART_LINE_UP, "Charts", "Prices, candles and alerts", &mut mt5.charts);
                    if !cfg!(target_os = "android") {
                        kit::toggle(ui, icon::CURRENCY_DOLLAR, "Trading", "Off: no order leaves OpenView", &mut mt5.trading);
                    }
                });
                let on = self.trade.prefs.mt5;
                let note = match (on.charts, on.trading) {
                    _ if cfg!(target_os = "android") => "Gold and forex from your PC.",
                    (true, true) => "",
                    (true, false) => "Your open trades stay as they are at the broker. Auto close and split targets do not act while Trading is off.",
                    (false, true) => "Open trades and orders still work. MT5 charts, prices and price alerts stand still.",
                    (false, false) => "OpenView does not talk to MetaTrader at all. Auto close and split targets do not act.",
                };
                if !note.is_empty() {
                    ui.add(egui::Label::new(RichText::new(note).size(12.0)).wrap());
                }
                return;
            }
            let set = self.guard.lock.has_pin();
            kit::group(ui, "Child lock", |ui| {
                kit::row(ui, icon::LOCK_SIMPLE, "Lock OpenView", "Charts stay live, nothing can be pressed", |ui| {
                    if ui.button("Lock now").clicked() {
                        self.press_lock(&ctx);
                    }
                });
                kit::row(ui, icon::PASSWORD, "PIN", if set { "Set" } else { "Not set yet" }, |ui| {
                    if ui.button(if set { "Change" } else { "Set" }).clicked() {
                        self.guard.then_lock = false;
                        self.guard.ask(Some(if set { Step::Old } else { Step::New }));
                    }
                });
            });
            ui.add(egui::Label::new(RichText::new("It keeps children and passers-by out of the app, also after a restart. Auto close goes on while it is locked, unless Trading is off.").size(12.0)).wrap());
        });
    }

    /// Said on a MetaTrader chart whose charts are off.
    pub(super) fn why_empty(&self, src: Source) -> Option<&'static str> {
        self.dark(src).then_some(CHARTS_OFF)
    }
}

