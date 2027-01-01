//! The first run: a few short questions on one card, each of them skippable, and each
//! changeable later in Settings. What is picked applies at once.

use super::*;

const STEPS: usize = 6;

#[derive(Default)]
pub(super) struct Setup {
    step: usize,
    pin: [String; 2],
    said: String,
    /// The mode, theme and window size the glass was pictured for, and when.
    pictured: Option<(bool, u8, u32, u32)>,
    since: u64,
}

/// A segmented row with an icon on each choice; the one pressed, when another one was.
fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, now: T, of: &[(T, &str, &str)]) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        let id = ui.next_auto_id();
        let mut mark = motion::Choice::new(ui);
        for &(value, glyph, text) in of {
            let res = ui.selectable_label(now == value, format!("{glyph}  {text}"));
            if res.clicked() && now != value {
                picked = Some(value);
            }
            mark.saw(&res, picked.unwrap_or(now) == value);
        }
        mark.end(ui, id);
    });
    picked
}

fn title(ui: &mut egui::Ui, pal: Palette, glyph: &str, text: &str, sub: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 24.0, pal.accent.gamma_multiply(0.18));
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, theme::ui_font(24.0), pal.accent);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            theme::need_glyphs(ui.ctx(), text);
            ui.label(RichText::new(text).font(bold(20.0)));
            ui.label(RichText::new(sub).size(12.0).color(pal.mute));
        });
    });
    ui.add_space(8.0);
}

fn label(ui: &mut egui::Ui, pal: Palette, glyph: &str, text: &str) {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(glyph).size(14.0).color(pal.accent));
        ui.label(RichText::new(text).size(12.0).color(pal.mute));
    });
}

/// A picture to press, with its name under it.
fn card(ui: &mut egui::Ui, pal: Palette, on: bool, size: egui::Vec2, glyph: &str, name: &str, paint: impl FnOnce(&egui::Painter, Rect)) -> bool {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let picture = rect.shrink(5.0).with_max_y(rect.bottom() - 24.0);
    paint(&ui.painter().with_clip_rect(picture), picture);
    let line = if on { Stroke::new(2.0, pal.accent) } else { Stroke::new(1.0, pal.line) };
    ui.painter().rect_stroke(rect, 8.0, line, egui::StrokeKind::Inside);
    let text = if on { pal.ink } else { pal.mute };
    ui.painter().text(pos2(rect.center().x, rect.bottom() - 13.0), Align2::CENTER_CENTER, format!("{glyph}  {name}"), theme::ui_font(12.0), text);
    named(response.on_hover_cursor(egui::CursorIcon::PointingHand), name).clicked()
}

/// A few candles, as the chart would draw them.
fn mini(paint: &egui::Painter, room: Rect, back: Color32, up: Color32, down: Color32, edge: Color32) {
    paint.rect_filled(room, 6.0, back);
    // Where each opens and closes, from the top (0) to the bottom (1).
    const PATH: [f32; 11] = [0.75, 0.62, 0.68, 0.52, 0.58, 0.42, 0.30, 0.45, 0.38, 0.24, 0.30];
    let w = room.width() / 11.0;
    let y = |v: f32| room.top() + room.height() * v;
    for (i, pair) in PATH.windows(2).enumerate() {
        let (open, close) = (pair[0], pair[1]);
        let x = room.left() + w * (i as f32 + 1.0);
        let colour = if close < open { up } else { down };
        paint.vline(x, y(open.min(close) - 0.08)..=y(open.max(close) + 0.08), Stroke::new(1.0, colour));
        let body = Rect::from_x_y_ranges(x - w * 0.32..=x + w * 0.32, y(open.min(close))..=y(open.max(close)));
        paint.rect(body, 1.0, colour, Stroke::new(1.0, if edge == Color32::TRANSPARENT { colour } else { edge }), egui::StrokeKind::Inside);
    }
}

/// What setup offers to draw on the chart: the indicator, its icon and its name.
const INDICATORS: [(&str, &str, &str); 16] = [
    ("ema9", icon::WAVE_SINE, "Exponential moving average 9"),
    ("ema21", icon::WAVE_SINE, "Exponential moving average 21"),
    ("ema34", icon::WAVE_SINE, "Exponential moving average 34"),
    ("ema90", icon::WAVE_SINE, "Exponential moving average 90"),
    ("sma_cross", icon::SHUFFLE, "Moving average crossover"),
    ("vwap", icon::SCALES, "VWAP, the day's average price"),
    ("supertrend", icon::TREND_UP, "Supertrend"),
    ("bb", icon::ARROWS_OUT_LINE_VERTICAL, "Bollinger bands"),
    ("sr", icon::EQUALS, "Support and resistance"),
    ("autofib", icon::STAIRS, "Fibonacci retracement"),
    ("smc", icon::BANK, "Smart money concepts"),
    ("rsi", icon::GAUGE, "Relative strength index"),
    ("stoch", icon::WAVES, "Stochastic"),
    ("macd", icon::CHART_BAR, "MACD"),
    ("atr", icon::RULER, "Average true range"),
    ("volume", icon::CHART_BAR, "Volume"),
];

/// An indicator's own first colour, or one that tells it from its neighbours.
fn colour_of(pal: Palette, at: usize, id: &str) -> Color32 {
    openview::indicators::look(id, 0).map_or(pal.series[at % pal.series.len()], |l| Color32::from_rgb(l.0[0], l.0[1], l.0[2]))
}

impl App {
    /// The first run is on screen.
    pub(super) fn setup_up(&self) -> bool {
        !self.state.onboarded && !self.guard.lock.on()
    }

    pub(super) fn setup_window(&mut self, ctx: &egui::Context, pal: Palette) {
        if !self.setup_up() {
            return;
        }
        let screen = ctx.content_rect();
        let wide = (screen.width() - 56.0).min(880.0);
        let high = (screen.height() - 56.0).min(580.0);
        // The same glass as every other box. A new mode or theme needs a new picture of what
        // is behind, and the box stays out of sight while it is taken.
        let now = ctx.cumulative_frame_nr();
        let look = (self.state.dark, self.state.theme, screen.width() as u32, screen.height() as u32);
        if self.setup.pictured != Some(look) {
            if self.setup.pictured.is_some() {
                blur::forget(ctx);
            }
            self.setup.pictured = Some(look);
            self.setup.since = now;
        }
        let blurred = self.state.blur && blur::ready(ctx);
        // The first frames are the app still drawing itself.
        let waiting = self.state.blur && !blur::ready(ctx) && now - self.setup.since < 6;
        if waiting {
            ctx.request_repaint();
        }
        let clear = if waiting { 0.0 } else { 1.0 };
        let dim = Color32::from_black_alpha(if self.state.dark { 90 } else { 40 });
        let mut frame = egui::Frame::window(&ctx.global_style()).fill(pal.panel.to_opaque()).inner_margin(20);
        frame.fill = frame.fill.gamma_multiply(if blurred { theme::GLASS } else { 0.96 });
        if blurred {
            ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("blur-layer"))).rect_filled(screen, 0.0, dim);
        }
        let step = self.setup.step;
        let (mut next, mut back, mut done) = (false, false, false);
        let typed_pin = step + 1 == STEPS && self.setup.pin.iter().any(|p| !p.is_empty()) && !self.guard.lock.has_pin();
        let enter = kit::entered(ctx);
        let shown = egui::Modal::new(egui::Id::unique("setup")).backdrop_color(if blurred || waiting { Color32::TRANSPARENT } else { dim }).frame(frame.multiply_with_opacity(clear)).show(ctx, |ui| {
            ui.set_opacity(clear);
            ui.set_width(wide);
            ui.set_height(high);
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                // The foot first, so it stays put whatever the step holds.
                ui.horizontal(|ui| {
                    if step == 0 {
                        done = ui.button(format!("{}  Skip all", icon::SKIP_FORWARD)).clicked();
                    } else {
                        back = ui.button(format!("{}  Back", icon::ARROW_LEFT)).clicked();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let text = if step + 1 == STEPS { format!("{}  Start", icon::CHECK) } else { format!("Next  {}", icon::ARROW_RIGHT) };
                        let fill = pal.ink;
                        next = ui.add(egui::Button::new(RichText::new(text).font(bold(14.0)).color(pal.panel.to_opaque())).fill(fill).min_size(vec2(140.0, 34.0))).clicked();
                        if step > 0 && step + 1 < STEPS && ui.button("Skip").clicked() {
                            next = true;
                        }
                    });
                });
                ui.add_space(8.0);
                let (dots, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                let dot = |at: f32| pos2(dots.center().x + (at - (STEPS - 1) as f32 / 2.0) * 16.0, dots.center().y);
                for i in 0..STEPS {
                    ui.painter().circle_filled(dot(i as f32), 4.0, pal.line);
                }
                let at = motion::measure(ui.ctx(), egui::Id::unique("setup-dot"), step as f32, step as f32, false);
                ui.painter().circle_filled(dot(at), 4.0, pal.accent);
                ui.add_space(8.0);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    egui::ScrollArea::vertical().id_salt(("setup", step)).auto_shrink([false, false]).show(ui, |ui| {
                        let page = motion::Page::start(ui, "setup-step", step).far(48.0);
                        self.setup_step(ui, pal, step);
                        page.end(ui);
                    });
                });
            });
        });
        if blurred {
            blur::paint(ctx, shown.response.rect, ctx.global_style().visuals.window_corner_radius.nw, 1.0);
        }
        // Enter is the button that is filled; with a PIN typed, it sets the PIN first.
        if enter && typed_pin {
            self.set_setup_pin();
        } else {
            next |= enter;
        }
        if next {
            done |= step + 1 == STEPS;
            self.setup.step = (step + 1).min(STEPS - 1);
        }
        if back {
            self.setup.step = step.saturating_sub(1);
        }
        if done {
            self.state.onboarded = true;
            self.setup = Default::default();
            blur::forget(ctx);
            self.trade.save();
        }
    }

    fn set_setup_pin(&mut self) {
        self.setup.said = if self.setup.pin[0] != self.setup.pin[1] {
            "The two do not match.".into()
        } else {
            match self.guard.lock.set_pin(&self.setup.pin[0]) {
                Ok(()) => String::new(),
                Err(e) => e,
            }
        };
    }

    /// The broker's own names for the markets most people start with, where it has them.
    fn broker_symbols(&self) -> Vec<Symbol> {
        let names = self.symbols.get(&src_id(Source::Mt5)).map_or(&[][..], Vec::as_slice);
        let offers: Vec<_> = if self.trade.specs.is_empty() { names.iter().map(|n| openview::core::Offer { name: n, ..Default::default() }).collect() } else { self.trade.specs.values().map(|s| s.offer()).collect() };
        ["XAUUSD", "EURUSD", "GBPUSD", "BTCUSD", "USOIL"].iter().filter_map(|id| openview::core::best(id, &offers)).map(|n| Symbol::new(Source::Mt5, n)).collect()
    }

    /// The chart that will open, with its real candles once they are in.
    fn setup_preview(&self, ui: &mut egui::Ui, pal: Palette) {
        let high = (ui.clip_rect().bottom() - ui.cursor().top() - 22.0).min(260.0);
        if high < 90.0 {
            return;
        }
        ui.add_space(14.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover());
        let with = pal.with(&self.state.look);
        let back = self.state.look.get("background").map_or(with.bg.to_opaque(), |c| Color32::from_rgb(c[0], c[1], c[2]));
        let paint = ui.painter().with_clip_rect(rect);
        paint.rect_filled(rect, 8.0, back);
        paint.rect_stroke(rect, 8.0, Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
        let key = self.key(0);
        let bars = self.bars.get(&key).map_or(&[][..], Vec::as_slice);
        let room = rect.shrink2(vec2(12.0, 10.0)).with_min_y(rect.top() + 30.0);
        let name = format!("{}  {}", key.0.name, TIMEFRAMES[key.1].0);
        paint.text(rect.min + vec2(12.0, 10.0), Align2::LEFT_TOP, name, theme::ui_font(13.0), pal.mute);
        if bars.len() < 2 {
            mini(&paint, room, Color32::TRANSPARENT, with.candle[0][0], with.candle[1][0], Color32::TRANSPARENT);
            return;
        }
        let shown = &bars[bars.len() - bars.len().min((room.width() / 9.0) as usize)..];
        let (low, top) = shown.iter().fold((f64::MAX, f64::MIN), |(l, h), b| (l.min(b.l), h.max(b.h)));
        let y = |v: f64| room.bottom() - ((v - low) / (top - low).max(f64::EPSILON)) as f32 * room.height();
        let w = room.width() / shown.len() as f32;
        for (i, b) in shown.iter().enumerate() {
            let x = room.left() + w * (i as f32 + 0.5);
            let colour = if b.c >= b.o { with.candle[0][0] } else { with.candle[1][0] };
            paint.vline(x, y(b.h)..=y(b.l), Stroke::new(1.0, colour));
            let body = Rect::from_x_y_ranges(x - w * 0.33..=x + w * 0.33, y(b.o.max(b.c))..=y(b.o.min(b.c)).max(y(b.o.max(b.c)) + 1.0));
            paint.rect_filled(body, 1.0, colour);
        }
        let last = shown[shown.len() - 1].c;
        paint.text(rect.right_top() + vec2(-12.0, 10.0), Align2::RIGHT_TOP, chart::price(last), mono(13.0), pal.ink);
    }

    fn setup_step(&mut self, ui: &mut egui::Ui, pal: Palette, step: usize) {
        let name = self.state.name.trim().to_string();
        let columns = if ui.available_width() >= 640.0 { 2 } else { 1 };
        match step {
            0 => {
                let hello = if name.is_empty() { "Welcome to OpenView".to_string() } else { format!("Hi {name}") };
                title(ui, pal, icon::HAND_WAVING, &hello, "A minute to make it yours. Skip anything.");
                ui.columns(columns, |col| {
                    let ui = &mut col[0];
                    label(ui, pal, icon::USER, "What should we call you?");
                    ui.add(egui::TextEdit::singleline(&mut self.state.name).char_limit(30).hint_text("Your name").margin(8).desired_width(f32::INFINITY));
                    let ui = &mut col[columns - 1];
                    label(ui, pal, icon::LIST_CHECKS, "What comes next");
                    for (at, (glyph, text)) in [(icon::PALETTE, "Look: mode, theme and candles"), (icon::CURRENCY_CIRCLE_DOLLAR, "Your money in your own currency"), (icon::CHART_LINE_UP, "The chart that opens first"), (icon::LIGHTNING, "How you trade"), (icon::LOCK_SIMPLE, "Child lock and your phone")].into_iter().enumerate() {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(glyph).size(18.0).color(pal.series[at % pal.series.len()]));
                            ui.label(text);
                        });
                    }
                });
                self.setup_preview(ui, pal);
            }
            1 => {
                title(ui, pal, icon::PALETTE, "Make it look right", "You see each change at once.");
                ui.columns(columns, |col| {
                    let ui = &mut col[0];
                    let size = vec2((ui.available_width() - 3.0 * ui.spacing().item_spacing.x) / 4.0, 92.0);
                    label(ui, pal, icon::MOON, "Mode");
                    ui.horizontal(|ui| {
                        for (dark, glyph, text) in [(true, icon::MOON, "Dark"), (false, icon::SUN, "Light")] {
                            let p = theme::family(self.state.theme, dark);
                            let with = p.with(&self.state.look);
                            if card(ui, pal, self.state.dark == dark, vec2(size.x * 2.0 + ui.spacing().item_spacing.x, 110.0), glyph, text, |paint, r| mini(paint, r, p.bg.to_opaque(), with.candle[0][0], with.candle[1][0], Color32::TRANSPARENT)) {
                                self.state.dark = dark;
                            }
                        }
                    });
                    label(ui, pal, icon::DROP, "Theme");
                    ui.horizontal(|ui| {
                        for (i, name) in theme::FAMILIES.iter().enumerate() {
                            let p = theme::family(i as u8, self.state.dark);
                            let short = if i == 1 { "Yellow" } else { name };
                            if card(ui, pal, self.state.theme == i as u8, size, "", short, |paint, r| mini(paint, r, p.bg.to_opaque(), p.candle[0][0], p.candle[1][0], Color32::TRANSPARENT)) {
                                self.state.theme = i as u8;
                            }
                        }
                    });
                    let ui = &mut col[columns - 1];
                    label(ui, pal, icon::CHART_BAR, "Candles");
                    let size = vec2((ui.available_width() - ui.spacing().item_spacing.x) / 2.0, 110.0);
                    let looks = openview::look::builtin();
                    for pair in looks.chunks(2) {
                        ui.horizontal(|ui| {
                            for (name, look) in pair {
                                let with = theme::family(self.state.theme, self.state.dark).with(look);
                                let back = look.get("background").map_or(with.bg.to_opaque(), |c| Color32::from_rgb(c[0], c[1], c[2]));
                                let edge = if look.contains_key("background") { Color32::BLACK } else { Color32::TRANSPARENT };
                                if card(ui, pal, self.state.look == *look, size, "", name, |paint, r| mini(paint, r, back, with.candle[0][0], with.candle[1][0], edge)) {
                                    self.state.look = look.clone();
                                }
                            }
                        });
                    }
                });
            }
            2 => {
                title(ui, pal, icon::CURRENCY_CIRCLE_DOLLAR, "Show money in", "Beside your broker's currency, at the day's rate. Yours is on top.");
                if flags::currency_list(ui, "setup-currency", &mut self.state.second_currency, ui.available_height() - 44.0) {
                    self.state.second_rate = 0.0;
                }
            }
            3 => {
                title(ui, pal, icon::CHART_LINE_UP, "Your chart", "What opens first.");
                let now = self.state.layout.panes[0].symbol.clone();
                let broker = self.broker_symbols();
                ui.columns(columns, |col| {
                    let ui = &mut col[0];
                    label(ui, pal, icon::COINS, "Symbol");
                    let symbols = broker.iter().cloned().chain([Symbol::new(Source::Binance, "BTCUSDT"), Symbol::new(Source::Binance, "ETHUSDT")]);
                    ui.horizontal_wrapped(|ui| {
                        let mut mark = motion::Choice::new(ui);
                        for s in symbols {
                            let glyph = if s.src == Source::Mt5 { icon::PLUGS_CONNECTED } else { icon::CURRENCY_BTC };
                            let res = ui.selectable_label(now == s, format!("{glyph}  {}", s.name));
                            mark.saw(&res, now == s);
                            if res.clicked() && now != s {
                                self.set_symbol(s);
                            }
                        }
                        mark.end(ui, "setup-symbol");
                    });
                    if broker.is_empty() {
                        ui.label(RichText::new("Your broker's symbols show here once MetaTrader is connected.").size(12.0).color(pal.mute));
                    }
                    let ui = &mut col[columns - 1];
                    label(ui, pal, icon::CLOCK, "Timeframe");
                    let tfs: Vec<(usize, &str, &str)> = ["1m", "5m", "15m", "1H", "4H", "1D"].iter().filter_map(|n| TIMEFRAMES.iter().position(|t| t.0 == *n).map(|i| (i, if i < 5 { icon::TIMER } else { icon::CALENDAR_BLANK }, *n))).collect();
                    if let Some(tf) = choice(ui, self.state.layout.panes[0].tf, &tfs) {
                        self.state.layout.panes[0].tf = tf;
                    }
                });
                // Across the whole box, so that all of them are in view at once.
                label(ui, pal, icon::FUNCTION, "Indicators. Tick any number, or none.");
                let studies = &mut self.state.layout.panes[0].studies;
                let across = ((ui.available_width() / 270.0) as usize).clamp(1, 3);
                let down = INDICATORS.len().div_ceil(across);
                ui.columns(across, |col| {
                    for (at, (id, glyph, text)) in INDICATORS.into_iter().enumerate() {
                        let ui = &mut col[at / down];
                        let mut on = studies.iter().any(|s| s.id == id);
                        ui.horizontal(|ui| {
                            let changed = motion::check(ui, &mut on, "").changed();
                            ui.label(RichText::new(glyph).size(15.0).color(colour_of(pal, at, id)));
                            let word = ui.add(egui::Label::new(text).sense(Sense::click()));
                            if word.clicked() {
                                on = !on;
                            }
                            if changed || word.clicked() {
                                if on {
                                    studies.push(Study::standard(id));
                                } else {
                                    studies.retain(|s| s.id != id);
                                }
                            }
                        });
                    }
                });
            }
            4 => {
                title(ui, pal, icon::LIGHTNING, "How you trade", "Orders, and what the chart shows of them.");
                ui.columns(columns, |col| {
                    let ui = &mut col[0];
                    label(ui, pal, icon::SCALES, "Default lot size");
                    ui.add(egui::DragValue::new(&mut self.trade.prefs.lots).speed(0.01).range(0.001..=10_000.0).max_decimals(3).suffix(" lots"));
                    label(ui, pal, icon::STACK_SIMPLE, "Open trades on the chart");
                    ui.horizontal(|ui| {
                        let size = vec2((ui.available_width() - ui.spacing().item_spacing.x) / 2.0, 110.0);
                        for (all, glyph, text) in [(false, icon::MINUS, "Average"), (true, icon::LIST, "All of them")] {
                            if card(ui, pal, self.state.chart.trading.all_lines == all, size, glyph, text, |paint, r| {
                                mini(paint, r, pal.bg.to_opaque(), pal.candle[0][0].gamma_multiply(0.6), pal.candle[1][0].gamma_multiply(0.6), Color32::TRANSPARENT);
                                for at in if all { &[0.3, 0.45, 0.62][..] } else { &[0.46][..] } {
                                    paint.hline(r.x_range(), r.top() + r.height() * at, Stroke::new(2.0, theme::side(true)));
                                }
                            }) {
                                self.state.chart.trading.all_lines = all;
                            }
                        }
                    });
                    let ui = &mut col[columns - 1];
                    label(ui, pal, icon::SIDEBAR, "Panels");
                    motion::check(ui, &mut self.state.show_watch, format!("{}  Watchlist", icon::LIST_STAR));
                    motion::check(ui, &mut self.state.show_tools, format!("{}  Drawing tools", icon::PENCIL_SIMPLE));
                    label(ui, pal, icon::LIGHTNING, "One-click trading");
                    if self.trade.one_click() {
                        if ui.button(format!("{}  On. Turn it off", icon::TOGGLE_RIGHT)).clicked() {
                            self.trade.set_one_click(false);
                        }
                    } else if self.trade.account.is_some() {
                        ui.label(RichText::new("Off. When on, Buy, Sell and dragged lines are sent with no question.").size(12.0));
                        if ui.button(format!("{}  Turn one-click on", icon::TOGGLE_LEFT)).clicked() {
                            self.trade.set_one_click(true);
                        }
                    } else {
                        ui.label(RichText::new("Off. You can turn it on once MetaTrader is connected.").size(12.0));
                    }
                });
            }
            _ => {
                let ready = if name.is_empty() { "Last step".to_string() } else { format!("Last step, {name}") };
                title(ui, pal, icon::LOCK_SIMPLE, &ready, "Keep the trading for yourself.");
                ui.columns(columns, |col| {
                    let ui = &mut col[0];
                    label(ui, pal, icon::BABY, "Child lock");
                    if self.guard.lock.has_pin() {
                        ui.label(format!("{}  A PIN is set. Change it under Settings, Child lock.", icon::CHECK_CIRCLE));
                    } else {
                        for (field, hint) in self.setup.pin.iter_mut().zip(["6 digit PIN", "The same again"]) {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icon::PASSWORD).size(16.0).color(pal.mute));
                                ui.add(egui::TextEdit::singleline(field).password(true).char_limit(6).hint_text(hint).margin(8).desired_width(160.0));
                            });
                            field.retain(|c| c.is_ascii_digit());
                        }
                        if ui.button(format!("{}  Set PIN", icon::LOCK_KEY)).clicked() {
                            self.set_setup_pin();
                        }
                        motion::reveal(ui, "setup-pin-said", !self.setup.said.is_empty(), |ui| {
                            ui.label(RichText::new(&self.setup.said).color(pal.down));
                        });
                    }
                    let ui = &mut col[columns - 1];
                    label(ui, pal, icon::DEVICE_MOBILE, "Phone");
                    motion::check(ui, &mut self.state.phone_relay, format!("{}  Send gold and forex prices to my phone", icon::BROADCAST));
                    ui.label(RichText::new("Needs the same sign-in on both, under Account.").size(12.0).color(pal.mute));
                });
            }
        }
    }
}
