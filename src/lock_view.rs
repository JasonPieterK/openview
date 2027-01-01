//! The child lock on screen, and the MetaTrader switches: what may come in and go out.

use super::*;
use openview::lock::{valid, Answer, Lock, DIGITS, OLD_LONGEST, OLD_SHORTEST};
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
    /// The present one, before what the lock holds may be changed.
    Mode,
}

#[derive(Default)]
pub(super) struct Guard {
    pub(super) lock: Lock,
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
    /// "Forgot PIN?" was pressed.
    forgot: bool,
    /// The choice waiting for the PIN: lock trading only.
    mode: bool,
    /// When a wrong PIN was typed, on the frame clock: the dots shake.
    wrong: Option<f64>,
}

/// Seconds the dots shake after a wrong PIN.
const SHAKE: f32 = 0.4;

/// How far to the side the dots are `age` seconds after a wrong PIN: three swings that die out.
fn shake(age: f32) -> f32 {
    let left = 1.0 - (age / SHAKE).clamp(0.0, 1.0);
    10.0 * left * left * (age / SHAKE * std::f32::consts::TAU * 3.0).sin()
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

    #[cfg(test)]
    pub fn set_trading_only(&mut self, only: bool) {
        self.lock.set_trading_only(only).unwrap();
    }

    #[cfg(test)]
    pub fn asking(&self) -> bool {
        self.asking.is_some()
    }

    /// Locked whole: the screen is hidden and takes nothing.
    pub fn full(&self) -> bool {
        self.on() && !self.lock.trading_only()
    }

    /// The app under it takes nothing: it is locked whole, or the PIN card is up.
    pub fn covers(&self) -> bool {
        self.full() || self.asking.is_some()
    }

    fn ask(&mut self, step: Option<Step>) {
        self.asking = step;
        self.shown = step.or(self.shown);
        self.typed.clear();
        self.said.clear();
        self.enter = false;
        self.forgot = false;
        self.wrong = None;
        self.heard = Some(Instant::now());
        if step != Some(Step::Again) {
            self.first.clear();
        }
    }

    /// The one asked for may be an older one of another length.
    fn older(&self) -> bool {
        matches!(self.asking, Some(Step::Old | Step::Unlock | Step::Mode)) && self.lock.old()
    }

    fn shortest(&self) -> usize {
        if self.older() { OLD_SHORTEST } else { DIGITS }
    }

    fn longest(&self) -> usize {
        if self.older() { OLD_LONGEST } else { DIGITS }
    }

    fn digit(&mut self, c: char) {
        if c.is_ascii_digit() && self.typed.len() < self.longest() {
            self.typed.push(c);
            self.said.clear();
            self.wrong = None;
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
        // With trading only, the orders themselves are also held at the last gate.
        let held = if self.full() { !READS.contains(&tool) } else { self.on() && ["trade", "pending", "settings"].contains(&tool) };
        held.then_some(LOCKED)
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

    /// Something locked was pressed: the PIN card comes up.
    pub(super) fn ask_unlock(&mut self) {
        if self.guard.on() && self.guard.asking.is_none() {
            self.guard.ask(Some(Step::Unlock));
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
        // The card frosts the whole window behind it, unless transparency is turned down.
        let frost = self.state.blur && self.guard.asking.is_some();
        let mut hide = (self.guard.full() || frost).then(|| blur::locked(ctx));
        // The card is clear until the picture is taken, so that it is not in it. It takes what
        // is typed all the same.
        let seen = self.guard.asking.is_some() && !matches!(hide, Some(blur::Cover::Photographing));
        let t = motion::presence(ctx, egui::Id::unique("pin-t"), seen);
        // The button rises when it locks and sinks when it opens.
        let locked = motion::presence(ctx, egui::Id::unique("lock-t"), self.guard.full());
        if !self.guard.covers() && t <= 0.0 && locked <= 0.0 {
            blur::unlocked(ctx);
            return;
        }
        // The frost fades with the card.
        if hide.is_none() && t > 0.0 && self.state.blur {
            hide = Some(blur::locked(ctx));
        }
        let full = self.guard.full();
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("child-lock")).order(egui::Order::Debug).fixed_pos(screen.min).movable(false).constrain(false).fade_in(false).show(ctx, |ui| {
            // Over all of the window, so that nothing below is hovered or pressed.
            let (all, back) = ui.allocate_exact_size(screen.size(), if self.guard.covers() || t > 0.0 { Sense::click_and_drag() } else { Sense::hover() });
            // Nothing under a lock can be read: a blurred picture of it, or until that is
            // there, a blank.
            let solid = if full { 1.0 } else { t };
            match &hide {
                Some(blur::Cover::Picture(picture)) => {
                    ui.painter().image(picture.id(), all, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(solid));
                    ui.painter().rect_filled(all, 0.0, pal.panel.to_opaque().gamma_multiply(0.35 * solid));
                }
                // Where no picture can be taken, only a locked app is blanked.
                Some(blur::Cover::Blank) if full => _ = ui.painter().rect_filled(all, 0.0, pal.panel.to_opaque()),
                Some(blur::Cover::Blank) => {}
                // The one frame that is photographed.
                Some(blur::Cover::Photographing) | None => {}
            }
            if locked > 0.0 && t < 1.0 && !matches!(hide, Some(blur::Cover::Photographing)) {
                self.lock_pill(ui, pal, all, locked * (1.0 - t));
            }
            if let Some(step) = self.guard.shown.filter(|_| t > 0.0 || self.guard.asking.is_some()) {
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
        let size = vec2(200.0, 56.0);
        let at = Rect::from_center_size(all.center() + vec2(0.0, 24.0 * (1.0 - t)), size);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(Layout::centered_and_justified(egui::Direction::LeftToRight)));
        ui.set_opacity(t);
        let text = RichText::new(format!("{}  Unlock", icon::LOCK_SIMPLE)).font(bold(16.0)).color(pal.ink);
        let button = egui::Button::new(text).fill(pal.panel2.to_opaque()).stroke(Stroke::new(1.0, pal.mute.gamma_multiply(0.6))).corner_radius(28).min_size(size);
        if named(ui.add(button), "Unlock OpenView").clicked() && self.guard.asking.is_none() {
            self.guard.ask(Some(Step::Unlock));
        }
    }

    /// The card with the keypad; says where it is.
    fn pin_card(&mut self, ui: &mut egui::Ui, pal: Palette, all: Rect, step: Step, t: f32) -> Rect {
        let low = all.height() < 540.0;
        // The keypad beside the title wherever there is the width for both.
        let wide = low || all.width() >= 720.0;
        let key = if low { vec2(64.0, 44.0) } else { vec2(84.0, 48.0) };
        let gap = 6.0;
        let between = 24.0;
        let pad = vec2(3.0 * key.x + 2.0 * gap, 4.0 * key.y + 3.0 * gap);
        let inner = if wide { vec2((all.width() - 56.0).min(pad.x + between + 300.0), pad.y.max(236.0).min(all.height() - 40.0)) } else { vec2(pad.x, pad.y + 236.0) };
        let place = Rect::from_center_size(all.center(), inner);
        let card = place.expand(if wide && !low { 28.0 } else { 18.0 });
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(Layout::top_down(Align::Center)));
        ui.set_opacity(t);
        let round = ui.visuals().window_corner_radius;
        ui.painter().rect(card, round, pal.panel.to_opaque(), Stroke::new(1.0, pal.mute.gamma_multiply(0.35)), egui::StrokeKind::Inside);
        let waits = self.guard.lock.waits(now());
        // A new PIN is not a try.
        let waits = if matches!(step, Step::Unlock | Step::Old | Step::Mode) { waits } else { 0 };
        let live = self.guard.asking == Some(step) && waits == 0;
        let (mut cancel, mut reveal) = (false, false);
        let name = self.state.name.trim().to_string();
        let words = |ui: &mut egui::Ui, guard: &Guard, cancel: &mut bool, reveal: &mut bool| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let (title, sub) = match step {
                Step::New => ("Choose a PIN", format!("{DIGITS} digits. It opens OpenView again.")),
                Step::Again => ("Type it again", "The same PIN once more.".to_string()),
                Step::Old => ("Your PIN now", "Then choose another one.".to_string()),
                Step::Unlock if guard.lock.trading_only() => ("Trading is locked", "Type the PIN to unlock it.".to_string()),
                Step::Unlock if !name.is_empty() => ("OpenView is locked", format!("{name}, type the PIN to open it.")),
                Step::Unlock => ("OpenView is locked", "Type the PIN to open it.".to_string()),
                Step::Mode => ("Your PIN", "To change what the lock holds.".to_string()),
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
            let slots = guard.typed.len().max(guard.shortest());
            let (mut r, _) = ui.allocate_exact_size(vec2(slots as f32 * 20.0, 22.0), Sense::hover());
            let age = guard.wrong.map(|at| (ui.input(|i| i.time) - at) as f32);
            if let Some(age) = age.filter(|a| *a < SHAKE && ui.style().animation_time > 0.0) {
                r = r.translate(vec2(shake(age), 0.0));
                ui.ctx().request_repaint();
            }
            for k in 0..slots {
                let c = pos2(r.left() + 10.0 + 20.0 * k as f32, r.center().y);
                // Each digit fills its place; the last one empties it again.
                let full = motion::over(ui.ctx(), egui::Id::unique(("pin-dot", k)), k < guard.typed.len(), 0.08, motion::CLOSE);
                ui.painter().circle_stroke(c, 5.0, Stroke::new(1.5, pal.mute.lerp_to_gamma(pal.ink, full)));
                ui.painter().circle_filled(c, 5.5 * full, pal.ink);
            }
            // Only where there is a PIN to have forgotten, and only once asked.
            if matches!(step, Step::Unlock | Step::Old | Step::Mode) {
                if !guard.forgot {
                    *reveal = ui.add(egui::Button::new(RichText::new("Forgot PIN?").size(12.0).underline()).frame(false)).clicked();
                } else {
                    let forgot = if cfg!(target_os = "android") {
                        "Clear OpenView's storage in Android's settings. That also clears its other settings.".to_string()
                    } else {
                        // Explorer opens the short name as it is.
                        let file = guard.lock.path();
                        let folder = file.parent().unwrap_or(file);
                        let folder = if cfg!(windows) && State::path().parent() == Some(folder) { r"%APPDATA%\OpenView".to_string() } else { folder.display().to_string() };
                        format!("Close OpenView, delete the file lock.json in the folder {folder}, and open it again.")
                    };
                    ui.add(egui::Label::new(RichText::new(forgot).size(11.0).color(pal.mute)).wrap());
                }
            }
            *cancel = ui.add(egui::Button::new("Cancel").min_size(vec2(120.0, if kit::finger() { 44.0 } else { 30.0 }))).clicked();
        };
        let keys = |ui: &mut egui::Ui, guard: &mut Guard| {
            let (r, _) = ui.allocate_exact_size(pad, Sense::hover());
            for (k, face) in ["1", "2", "3", "4", "5", "6", "7", "8", "9", icon::BACKSPACE, "0", icon::CHECK].into_iter().enumerate() {
                let at = Rect::from_min_size(r.min + vec2((k % 3) as f32 * (key.x + gap), (k / 3) as f32 * (key.y + gap)), key);
                let ok = k == 11;
                let ready = live && (!ok || guard.typed.len() >= guard.shortest());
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
        if wide {
            let words_wide = place.width() - pad.x - between;
            let mut left = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(place.min, vec2(words_wide, place.height()))).layout(Layout::top_down(Align::Center)));
            motion::page(&mut left, "pin-step", step as usize, |ui| words(ui, &self.guard, &mut cancel, &mut reveal));
            let at = pos2(place.right() - pad.x, place.center().y - pad.y / 2.0);
            let mut right = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(at, pad)));
            keys(&mut right, &mut self.guard);
        } else {
            let mut top = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(place.min, vec2(pad.x, 226.0))).layout(Layout::top_down(Align::Center)));
            motion::page(&mut top, "pin-step", step as usize, |ui| words(ui, &self.guard, &mut cancel, &mut reveal));
            let mut foot = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(place.left(), place.bottom() - pad.y), place.max)));
            keys(&mut foot, &mut self.guard);
        }
        if reveal {
            (self.guard.forgot, self.guard.heard) = (true, Some(Instant::now()));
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
        if matches!(step, Step::New | Step::Again) && !valid(&pin) {
            self.guard.said = format!("A PIN has {DIGITS} digits.");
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
                self.guard.wrong = Some(ctx.input(|i| i.time));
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
            Step::Old | Step::Unlock | Step::Mode => {
                let answer = if step != Step::Unlock { self.guard.lock.check(&pin, now()) } else { self.guard.lock.unlock(&pin, now()) };
                self.guard.typed.clear();
                match answer {
                    Answer::Right if step == Step::Old => self.guard.ask(Some(Step::New)),
                    Answer::Right if step == Step::Mode => {
                        self.guard.ask(None);
                        self.set_lock_mode(self.guard.mode);
                    }
                    Answer::Right => {
                        self.guard.ask(None);
                        self.switches();
                        // An older PIN is replaced now; cancelling keeps it until the next time.
                        if self.guard.lock.old() {
                            self.guard.then_lock = false;
                            self.guard.ask(Some(Step::New));
                            self.guard.said = format!("Choose a new PIN of {DIGITS} digits.");
                        }
                    }
                    Answer::Wrong => {
                        self.guard.said = "That is not the PIN.".into();
                        self.guard.wrong = Some(ctx.input(|i| i.time));
                    }
                    // Said with the seconds left, for as long as they last.
                    Answer::Wait(_) => self.guard.wrong = Some(ctx.input(|i| i.time)),
                }
            }
        }
    }

    fn set_lock_mode(&mut self, trading_only: bool) {
        if let Err(why) = self.guard.lock.set_trading_only(trading_only) {
            self.toast = Some((openview::errors::SAVE.report(&why), Instant::now()));
        }
    }

    /// Settings, MetaTrader.
    pub(super) fn metatrader_page(&mut self, ui: &mut egui::Ui) {
        settings::two(ui, |ui, side| {
            if side == 0 {
                kit::group(ui, "MetaTrader 5", |ui| {
                    let held = self.trade.held;
                    let mt5 = &mut self.trade.prefs.mt5;
                    ui.add_enabled_ui(!held, |ui| {
                        kit::toggle(ui, icon::CHART_LINE_UP, "Charts", "Prices, candles and alerts", &mut mt5.charts);
                        if !cfg!(target_os = "android") {
                            kit::toggle(ui, icon::CURRENCY_DOLLAR, "Trading", "Off: no order leaves OpenView", &mut mt5.trading);
                        }
                    });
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
            kit::group(ui, "Account", |ui| {
                let now = self.trade.account.as_ref().map_or("None connected".to_string(), |a| format!("{} · {}", a.login, a.server));
                if kit::link(ui, icon::ARROWS_LEFT_RIGHT, "Switch account", &now) {
                    self.switching.open = true;
                    self.settings = None;
                }
            });
        });
    }

    /// Settings, Child lock.
    pub(super) fn lock_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width().min(460.0));
            let set = self.guard.lock.has_pin();
            kit::group(ui, "Child lock", |ui| {
                let only = self.guard.lock.trading_only();
                let what = if only { "Holds orders and the account; charts stay in use" } else { "Blurs everything until the PIN is typed" };
                kit::row(ui, icon::LOCK_SIMPLE, "Lock OpenView", what, |ui| {
                    if self.guard.on() {
                        if ui.button("Unlock").clicked() {
                            self.ask_unlock();
                        }
                    } else if ui.button("Lock now").clicked() {
                        self.press_lock(&ctx);
                    }
                });
                let mut pick = only;
                kit::seg(ui, &mut pick, &[(false, "Whole app"), (true, "Trading only")]);
                if pick != only {
                    if set {
                        self.guard.mode = pick;
                        self.guard.ask(Some(Step::Mode));
                    } else {
                        self.set_lock_mode(pick);
                    }
                }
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


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_pin_shakes_and_comes_to_rest() {
        assert_eq!(shake(0.0), 0.0);
        assert_eq!(shake(SHAKE), 0.0);
        assert_eq!(shake(1.0), 0.0);
        let far: Vec<f32> = (0..40).map(|k| shake(k as f32 * 0.01)).collect();
        assert!(far.iter().any(|x| *x > 4.0) && far.iter().any(|x| *x < -2.0));
        assert!(far.iter().all(|x| x.abs() <= 10.0));
    }
}
