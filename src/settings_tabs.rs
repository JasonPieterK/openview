//! The Settings window's chart tabs, laid out as on TradingView: Symbol, Status line, Scales
//! and lines, Canvas, Trading, Alerts and Events, and the Template menu. Every change shows on
//! the chart at once.

use super::settings::two;
use super::*;
use crate::canvas;
use openview::chart_set::{self, Line, Rgba, Show, Template, DATES, TONES};

pub(super) const TABS: [(&str, &str); 7] = [
    (icon::CHART_BAR, "Symbol"),
    (icon::TEXT_ALIGN_LEFT, "Status line"),
    (icon::RULER, "Scales and lines"),
    (icon::PENCIL_SIMPLE, "Canvas"),
    (icon::TREND_UP, "Trading"),
    (icon::ALARM, "Alerts"),
    (icon::CALENDAR_BLANK, "Events"),
];
pub(super) const ABOUT: [&str; 7] = ["Candles, precision, time zone", "Title, values, indicators", "Price labels, bid and ask, dates", "Background, grid, watermark", "Orders, sounds, positions", "Lines, sound, notices", "Releases and session breaks"];

/// The state and the trading choices when the window opened. One-click is not among them:
/// switching it off is never undone without its warning.
pub(super) struct Before(chart_set::Before, f64, bool, bool, f64, openview::mt5::Switches);

impl Before {
    pub fn of(s: &State, p: &trade::Prefs) -> Before {
        Before(chart_set::Before::of(s), p.lots, p.panel, p.agent_trade, p.agent_max_lots, p.mt5)
    }
    pub fn restore(self, s: &mut State, p: &mut trade::Prefs) {
        self.0.restore(s);
        (p.lots, p.panel, p.agent_trade, p.agent_max_lots, p.mt5) = (self.1, self.2, self.3, self.4, self.5);
    }
}

fn high(ui: &egui::Ui) -> f32 {
    if kit::finger() || kit::phone(ui.ctx()) { 46.0 } else { ui.spacing().interact_size.y + 10.0 }
}

/// A setting's name at the left and its control in the column beside it.
fn line(ui: &mut egui::Ui, inset: f32, name: impl FnOnce(&mut egui::Ui), control: impl FnOnce(&mut egui::Ui)) {
    let (wide, high) = (ui.available_width(), high(ui));
    ui.allocate_ui_with_layout(vec2(wide, high), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(high);
        ui.spacing_mut().item_spacing.x = 6.0;
        let first = (wide * 0.45).min(176.0);
        ui.allocate_ui_with_layout(vec2(first, high), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(first);
            ui.add_space(inset);
            name(ui);
        });
        control(ui);
    });
}

fn named_line(ui: &mut egui::Ui, name: &str, control: impl FnOnce(&mut egui::Ui)) {
    line(ui, 0.0, |ui| _ = ui.add(egui::Label::new(name).wrap()), control);
}

/// A tick box as wide as the card; true when it changed.
fn tick(ui: &mut egui::Ui, inset: f32, on: &mut bool, name: &str) -> bool {
    let high = high(ui);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), high), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(high);
        ui.add_space(inset);
        motion::check(ui, on, name).changed()
    })
    .inner
}

fn note(ui: &mut egui::Ui, inset: f32, text: &str) {
    // Close under what it explains.
    ui.add_space(-10.0);
    ui.horizontal(|ui| {
        ui.add_space(inset);
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(ui.visuals().weak_text_color())).wrap());
    });
}

/// A tick box with a control beside it.
fn tick_with(ui: &mut egui::Ui, inset: f32, on: &mut bool, name: &str, control: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut changed = false;
    line(ui, inset, |ui| changed = motion::check(ui, on, name).changed(), control);
    changed
}

/// Two columns where both have room for a name, a menu and a line's look; else one.
fn halves(ui: &mut egui::Ui, mut side: impl FnMut(&mut egui::Ui, usize)) {
    if ui.available_width() >= 800.0 {
        two(ui, side);
    } else {
        side(ui, 0);
        side(ui, 1);
    }
}

/// The side of a colour button; one that shows a line too is 2.2 times as wide.
fn chip(ui: &egui::Ui) -> f32 {
    if kit::finger() || kit::phone(ui.ctx()) { 40.0 } else { 30.0 }
}

/// A menu that leaves `spare` for what stands beside it.
fn menu(ui: &mut egui::Ui, id: &str, shown: &str, spare: f32, stay: bool, body: impl FnOnce(&mut egui::Ui)) {
    let most = (ui.available_width() - spare - 8.0).max(60.0);
    let high = ui.spacing().interact_size.y;
    ui.allocate_ui_with_layout(vec2(most, high), Layout::left_to_right(Align::Center), |ui| {
        ui.set_max_width(most);
        let mut b = egui::ComboBox::from_id_salt(id).width(most.min(136.0)).selected_text(shown).truncate();
        if stay {
            b = b.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        }
        b.show_ui(ui, body);
    });
}

/// One of a list.
fn pick<T: PartialEq + Copy>(ui: &mut egui::Ui, id: &str, now: &mut T, all: &[(T, &str)]) -> bool {
    pick_beside(ui, id, now, all, 0.0)
}

fn pick_beside<T: PartialEq + Copy>(ui: &mut egui::Ui, id: &str, now: &mut T, all: &[(T, &str)], spare: f32) -> bool {
    let was = *now;
    let shown = all.iter().find(|a| a.0 == was).map_or("", |a| a.1);
    menu(ui, id, shown, spare, false, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        for (v, name) in all {
            ui.selectable_value(now, *v, *name);
        }
    });
    *now != was
}

/// Any of a list, each with a tick; "Hidden" when none. True when one changed.
fn several(ui: &mut egui::Ui, id: &str, all: &mut [(&mut bool, &str)]) -> bool {
    let mut words = all.iter().filter(|a| *a.0).map(|a| a.1.to_lowercase()).collect::<Vec<_>>().join(", ");
    if let Some(first) = words.get(..1).map(str::to_uppercase) {
        words.replace_range(..1, &first);
    } else {
        words = "Hidden".into();
    }
    let mut changed = false;
    let spare = chip(ui) * 2.2;
    menu(ui, id, &words, spare, true, |ui| {
        for (on, name) in all {
            changed |= motion::check(ui, on, *name).changed();
        }
    });
    changed
}

fn shows(ui: &mut egui::Ui, id: &str, now: &mut Show) {
    pick(ui, id, now, &Show::ALL);
}

/// The colours on offer: greys, then ten colours, three tints and two shades of each.
fn palette() -> Vec<[Color32; 10]> {
    let base = [0xF23645u32, 0xFF9800, 0xFFEB3B, 0x4CAF50, 0x089981, 0x00BCD4, 0x2962FF, 0x673AB7, 0x9C27B0, 0xE91E63].map(|v| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
    let mut rows = vec![std::array::from_fn(|k| Color32::WHITE.lerp_to_gamma(Color32::BLACK, k as f32 / 9.0)), base];
    rows.extend([0.75, 0.5, 0.25].map(|t| base.map(|c| c.lerp_to_gamma(Color32::WHITE, t))));
    rows.extend([0.3, 0.6].map(|t| base.map(|c| c.lerp_to_gamma(Color32::BLACK, t))));
    rows
}

/// A colour, and with `pen` the width and dash of its line, on a button that opens the choice.
/// `now` is what is drawn while no colour was chosen. True when something changed.
fn swatch(ui: &mut egui::Ui, name: &str, color: &mut Option<Rgba>, now: Color32, clear: bool, mut pen: Option<(&mut f32, &mut u8)>) -> bool {
    let side = chip(ui);
    let (r, res) = ui.allocate_exact_size(vec2(if pen.is_some() { side * 2.2 } else { side }, side), Sense::click());
    let shown = color.map_or(now, |c| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
    let faint = if ui.is_enabled() { 1.0 } else { 0.4 };
    let v = ui.visuals();
    let edge = v.weak_text_color().gamma_multiply(0.6).lerp_to_gamma(v.text_color(), motion::hover(&res));
    ui.painter().rect_stroke(r.shrink(0.5), 7.0, Stroke::new(1.0, edge.gamma_multiply(faint)), egui::StrokeKind::Inside);
    let chip = Rect::from_min_size(r.min, egui::Vec2::splat(side)).shrink(5.0);
    if shown.a() < 255 {
        // Squares that show through a clear colour.
        let part = chip.width() / 4.0;
        for k in 0..16 {
            let at = chip.min + vec2((k % 4) as f32 * part, (k / 4) as f32 * part);
            let grey = if (k % 4 + k / 4) % 2 == 0 { 160 } else { 230 };
            ui.painter().rect_filled(Rect::from_min_size(at, egui::Vec2::splat(part)), 0.0, Color32::from_gray(grey).gamma_multiply(faint));
        }
    }
    ui.painter().rect_filled(chip, 4.0, shown.gamma_multiply(faint));
    if let Some((width, dash)) = &pen {
        let y = r.center().y;
        crate::extras::stroked(ui.painter(), vec![pos2(chip.right() + 7.0, y), pos2(r.right() - 7.0, y)], Stroke::new(**width, shown.to_opaque().gamma_multiply(faint)), **dash);
    }
    kit::ring(ui, &res, r, 7);
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}: colour")));
    let res = res.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut changed = false;
    egui::Popup::menu(&res).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(232.0);
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.label(RichText::new(name).font(bold(12.0)));
        let alpha = shown.a();
        for row in palette() {
            ui.horizontal(|ui| {
                for c in row {
                    let (r, cell) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::click());
                    ui.painter().rect(r, 4.0, c, Stroke::new(1.0, ui.visuals().weak_text_color().gamma_multiply(0.35)), egui::StrokeKind::Inside);
                    let ring = if shown.to_opaque() == c { 1.0 } else { motion::hover(&cell) };
                    if ring > 0.0 {
                        ui.painter().rect_stroke(r.expand(1.0), 5.0, Stroke::new(1.5, ui.visuals().text_color().gamma_multiply(ring)), egui::StrokeKind::Outside);
                    }
                    cell.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Colour {:02X}{:02X}{:02X}", c.r(), c.g(), c.b())));
                    if cell.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        // A colour picked in place of a clear one is meant to be seen.
                        *color = Some([c.r(), c.g(), c.b(), if clear && alpha > 0 { alpha } else { 255 }]);
                        changed = true;
                    }
                }
            });
        }
        let mut c = shown.to_srgba_unmultiplied();
        ui.collapsing("Any colour", |ui| {
            let mut full = shown.to_opaque();
            if egui::color_picker::color_picker_color32(ui, &mut full, egui::color_picker::Alpha::Opaque) {
                *color = Some([full.r(), full.g(), full.b(), if clear { alpha.max(1) } else { 255 }]);
                changed = true;
            }
        });
        if clear {
            ui.label(RichText::new("Opacity").size(12.0));
            let mut percent = f32::from(alpha) / 2.55;
            if ui.add(egui::Slider::new(&mut percent, 0.0..=100.0).suffix("%").fixed_decimals(0)).changed() {
                c[3] = (percent * 2.55).round() as u8;
                *color = Some(c);
                changed = true;
            }
        }
        if let Some((width, dash)) = &mut pen {
            ui.label(RichText::new("Thickness and style").size(12.0));
            ui.horizontal(|ui| {
                for w in [1.0, 2.0, 3.0, 4.0] {
                    let (r, cell) = ui.allocate_exact_size(vec2(28.0, 26.0), Sense::click());
                    let on = (**width - w).abs() < 0.5;
                    ui.painter().rect_filled(r, 5.0, if on { ui.visuals().selection.bg_fill } else { ui.visuals().widgets.inactive.bg_fill.gamma_multiply(0.5) });
                    ui.painter().hline(r.x_range().shrink(6.0), r.center().y, Stroke::new(w, ui.visuals().text_color()));
                    cell.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("{w} px")));
                    if cell.clicked() {
                        **width = w;
                        changed = true;
                    }
                }
                let was = **dash;
                dash_picker(ui, dash);
                changed |= was != **dash;
            });
        }
        if color.is_some() && ui.button(format!("{}  Standard colour", icon::ARROW_COUNTER_CLOCKWISE)).clicked() {
            *color = None;
            changed = true;
        }
    });
    changed
}

fn pen(ui: &mut egui::Ui, name: &str, l: &mut Line, now: Color32) -> bool {
    swatch(ui, name, &mut l.color, now, true, Some((&mut l.width, &mut l.dash)))
}

/// Two switches under one that rules both: turning one on when the ruler is off must not
/// bring the other along.
fn under(ruler: &mut bool, own: &mut bool, other: &mut bool, on: bool) {
    if !*ruler {
        (*ruler, *own, *other) = (true, false, false);
    }
    *own = on;
}

fn loudness(ui: &mut egui::Ui, volume: &mut f32) {
    let glyph = if *volume <= 0.0 { icon::SPEAKER_X } else if *volume < 0.5 { icon::SPEAKER_LOW } else { icon::SPEAKER_HIGH };
    ui.label(glyph);
    ui.spacing_mut().slider_width = 110.0;
    ui.add(egui::Slider::new(volume, 0.0..=1.0).show_value(false).trailing_fill(true));
    ui.label(RichText::new(format!("{:.0}%", *volume * 100.0)).size(12.0));
}

/// The sounds to choose from, and a button to hear the one chosen.
fn tones(ui: &mut egui::Ui, id: &str, tone: &mut u8, volume: f32, cue: Cue) {
    let all: Vec<(u8, &str)> = TONES.iter().enumerate().map(|(k, n)| (k as u8, *n)).collect();
    let picked = pick_beside(ui, id, tone, &all, 44.0);
    if named(ui.button(icon::PLAY), "Play this sound").on_hover_text("Play").clicked() || picked {
        cue::play(cue, *tone, volume, false);
    }
}

impl App {
    pub(super) fn chart_tab(&mut self, ui: &mut egui::Ui, pal: Palette, tab: usize) {
        // Boxes, menus and fields have an edge, or an empty box is lost on its card.
        let edge = ui.visuals().weak_text_color().gamma_multiply(0.55);
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, edge);
        ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::new(1.0, edge.gamma_multiply(1.6));
        ui.visuals_mut().widgets.open.bg_stroke = Stroke::new(1.0, edge);
        match tab {
            0 => self.symbol_tab(ui),
            1 => self.status_tab(ui),
            2 => self.scales_tab(ui),
            3 => self.canvas_tab(ui),
            4 => self.trading_tab(ui, pal),
            5 => self.alerts_tab(ui),
            _ => self.events_tab(ui),
        }
        ui.add_space(8.0);
    }

    fn painted(&self) -> canvas::Paint {
        canvas::paint(&self.state, if self.state.dark { 0.0 } else { 1.0 })
    }

    fn symbol_tab(&mut self, ui: &mut egui::Ui) {
        let paint = self.painted();
        let candle = paint.pal.candle;
        halves(ui, |ui, side| {
            let s = &mut self.state.chart.symbol;
            if side == 0 {
                kit::group(ui, "CANDLES", |ui| {
                    tick(ui, 0.0, &mut s.by_previous, "Color bars based on previous close");
                    for (name, on, colors, at) in [("Body", &mut s.body, &mut s.body_color, 0), ("Borders", &mut s.border, &mut s.border_color, 2), ("Wick", &mut s.wick, &mut s.wick_color, 1)] {
                        tick_with(ui, 0.0, on, name, |ui| {
                            for (k, way) in ["rising", "falling"].into_iter().enumerate() {
                                swatch(ui, &format!("{name}, {way}"), &mut colors[k], candle[k][at], true, None);
                            }
                        });
                    }
                });
                kit::group(ui, "LINE AND AREA", |ui| {
                    named_line(ui, "Line", |ui| _ = pen(ui, "Line", &mut s.line, paint.pal.accent));
                    note(ui, 0.0, "For the chart types Line, Step line and Area.");
                });
                return;
            }
            kit::group(ui, "DATA MODIFICATION", |ui| {
                named_line(ui, "Precision", |ui| {
                    let names: Vec<(Option<u8>, String)> = (0..=8).map(|n| (Some(n), if n == 0 { "1".into() } else { format!("1/{}", 10u64.pow(n.into())) })).collect();
                    let all: Vec<(Option<u8>, &str)> = std::iter::once((None, "Default")).chain(names.iter().map(|n| (n.0, n.1.as_str()))).collect();
                    pick(ui, "precision", &mut s.precision, &all);
                });
                named_line(ui, "Timezone", |ui| {
                    let now = chrono::Utc::now().timestamp();
                    let mut zone = if self.state.utc { chart_set::UTC } else { s.zone };
                    let names: Vec<_> = chart_set::zones().map(|z| (z, chart_set::zone_name(z, now))).collect();
                    let all: Vec<_> = names.iter().map(|n| (n.0, n.1.as_str())).collect();
                    if pick(ui, "zone", &mut zone, &all) {
                        s.zone = zone;
                        self.state.utc = zone == chart_set::UTC;
                    }
                });
                note(ui, 0.0, "Decimals change only what the chart shows, never the price of an order.");
            });
        });
    }

    fn status_tab(&mut self, ui: &mut egui::Ui) {
        halves(ui, |ui, side| {
            let s = &mut self.state.chart.status;
            if side == 0 {
                kit::group(ui, "INSTRUMENT", |ui| {
                    tick(ui, 0.0, &mut s.logo, "Logo");
                    tick_with(ui, 0.0, &mut s.title, "Title", |ui| _ = pick(ui, "title-as", &mut s.title_as, &[(0, "Symbol and name"), (1, "Symbol"), (2, "Name")]));
                    tick(ui, 0.0, &mut s.market, "Open market status");
                    tick(ui, 0.0, &mut s.values, "Chart values");
                    tick(ui, 0.0, &mut s.change, "Bar change values");
                    tick(ui, 0.0, &mut s.volume, "Volume");
                    tick(ui, 0.0, &mut s.day_change, "Last day change values");
                    let mut buttons = !self.state.hide_ticket;
                    if tick(ui, 0.0, &mut buttons, "Buy/sell buttons") {
                        self.state.hide_ticket = !buttons;
                    }
                    note(ui, 0.0, "Displays buy and sell buttons directly on the chart, while MetaTrader is connected");
                });
                return;
            }
            kit::group(ui, "INDICATORS", |ui| {
                let mut titles = !self.state.hide_tags;
                if tick(ui, 0.0, &mut titles, "Titles") {
                    self.state.hide_tags = !titles;
                }
                ui.add_enabled_ui(titles, |ui| {
                    tick(ui, 24.0, &mut s.inputs, "Inputs");
                    tick(ui, 24.0, &mut s.study_values, "Values");
                });
                tick_with(ui, 0.0, &mut s.back, "Background", |ui| {
                    ui.spacing_mut().slider_width = 110.0;
                    ui.add(egui::Slider::new(&mut s.back_alpha, 0..=100).suffix("%"));
                });
                note(ui, 0.0, "Behind the words at the top of the chart.");
            });
        });
    }

    fn scales_tab(&mut self, ui: &mut egui::Ui) {
        let paint = self.painted();
        let ratio = self.views[self.active].ratio;
        halves(ui, |ui, side| {
            let s = &mut self.state.chart.scales;
            if side == 0 {
                kit::group(ui, "PRICE SCALE", |ui| {
                    named_line(ui, "Currency and Unit", |ui| shows(ui, "units", &mut s.units));
                    named_line(ui, "Scale modes (A and L)", |ui| shows(ui, "modes", &mut s.modes));
                    let locked = &mut self.state.layout.panes[self.active].ratio;
                    let mut on = locked.is_some();
                    let mut value = locked.unwrap_or(ratio);
                    let mut typed = false;
                    if tick_with(ui, 0.0, &mut on, "Lock price to bar ratio", |ui| {
                        let speed = (value.abs() * 0.01).max(1e-9);
                        typed = ui.add_enabled(locked.is_some(), egui::DragValue::new(&mut value).speed(speed).range(1e-9..=1e12).max_decimals(7)).changed();
                    }) || typed
                    {
                        *locked = on.then_some(value).filter(|v| *v > 0.0);
                    }
                    named_line(ui, "Scales placement", |ui| _ = pick(ui, "side", &mut s.side, &[(0, "Auto"), (1, "Left"), (2, "Right")]));
                    tick(ui, 0.0, &mut s.price_only, "Scale price chart only");
                    let p = &mut self.state.layout.panes[self.active];
                    tick(ui, 0.0, &mut p.log, "Logarithmic");
                    tick(ui, 0.0, &mut p.percent, "Percent");
                });
                kit::group(ui, "TIME SCALE", |ui| {
                    tick(ui, 0.0, &mut s.weekday, "Day of week on labels");
                    named_line(ui, "Date format", |ui| {
                        let all: Vec<(u8, &str)> = DATES.iter().enumerate().map(|(k, d)| (k as u8, d.0)).collect();
                        pick(ui, "date", &mut s.date, &all);
                    });
                    named_line(ui, "Time hours format", |ui| _ = pick(ui, "hours", &mut s.half_day, &[(false, "24 hours"), (true, "12 hours")]));
                });
                kit::group(ui, "LEVELS", |ui| {
                    tick(ui, 0.0, &mut self.state.long_levels, "Support, resistance and pivot across the chart");
                    tick(ui, 0.0, &mut self.state.past_levels, "Levels of the days before");
                });
                return;
            }
            kit::group(ui, "PRICE LABELS & LINES", |ui| {
                tick(ui, 0.0, &mut s.apart, "No overlapping labels");
                tick(ui, 0.0, &mut s.plus, "Plus button");
                note(ui, 24.0, "Beside the price under the pointer: alert, line or order there");
                tick(ui, 0.0, &mut s.countdown, "Countdown to bar close");
                named_line(ui, "Symbol", |ui| {
                    let l = &mut s.last;
                    several(ui, "last", &mut [(&mut l.name, "Name"), (&mut l.value, "Value"), (&mut l.line, "Line")]);
                    ui.add_enabled_ui(!s.last_follows, |ui| _ = pen(ui, "Symbol", &mut l.style, paint.last_pen.stroke.color));
                });
                named_line(ui, "", |ui| _ = pick(ui, "last-as", &mut s.last_as, &[(0, "Price and percentage value"), (1, "Price"), (2, "Percentage value")]));
                tick(ui, 24.0, &mut s.last_follows, "Colour of the newest candle");
                named_line(ui, "Previous day close", |ui| {
                    let l = &mut s.previous;
                    several(ui, "previous", &mut [(&mut l.name, "Name"), (&mut l.value, "Value"), (&mut l.line, "Line")]);
                    let on = l.any();
                    ui.add_enabled_ui(on, |ui| _ = pen(ui, "Previous day close", &mut l.style, paint.previous.stroke.color));
                });
                named_line(ui, "Indicators", |ui| {
                    let l = &mut s.studies;
                    several(ui, "studies", &mut [(&mut l.name, "Name"), (&mut l.value, "Value"), (&mut l.line, "Line")]);
                });
                named_line(ui, "High and low", |ui| {
                    let l = &mut s.high_low;
                    several(ui, "high-low", &mut [(&mut l.name, "Name"), (&mut l.value, "Value"), (&mut l.line, "Line")]);
                    let on = l.any();
                    ui.add_enabled_ui(on, |ui| _ = pen(ui, "High and low", &mut l.style, paint.high_low.stroke.color));
                });
                named_line(ui, "Bid and ask", |ui| {
                    let l = &mut s.bid_ask;
                    several(ui, "bid-ask", &mut [(&mut l.name, "Name"), (&mut l.value, "Value"), (&mut l.line, "Line")]);
                });
                let on = s.bid_ask.any();
                ui.add_enabled_ui(on, |ui| {
                    line(ui, 24.0, |ui| _ = ui.label("Bid"), |ui| _ = pen(ui, "Bid", &mut s.bid, paint.bid.stroke.color));
                    line(ui, 24.0, |ui| _ = ui.label("Ask"), |ui| _ = pen(ui, "Ask", &mut s.ask, paint.ask.stroke.color));
                });
            });
        });
    }

    fn canvas_tab(&mut self, ui: &mut egui::Ui) {
        let paint = self.painted();
        halves(ui, |ui, side| {
            let c = &mut self.state.chart.canvas;
            if side == 0 {
                kit::group(ui, "CHART BASIC STYLES", |ui| {
                    named_line(ui, "Background", |ui| {
                        let spare = (chip(ui) + 8.0) * if c.gradient { 2.0 } else { 1.0 };
                        pick_beside(ui, "back", &mut c.gradient, &[(false, "Solid"), (true, "Gradient")], spare);
                        swatch(ui, if c.gradient { "Background, top" } else { "Background" }, &mut c.back[0], paint.back[0], false, None);
                        if c.gradient {
                            swatch(ui, "Background, bottom", &mut c.back[1], paint.back[1], false, None);
                        }
                    });
                    let grid = &mut self.state.grid;
                    let mut on = *grid && c.vertical;
                    let ink = |p: &canvas::Pen, l: &Line| if p.stroke.width > 0.0 { p.stroke.color } else { l.color.map_or(paint.separators, |c| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])) };
                    let inks = [ink(&paint.vertical, &c.vertical_line), ink(&paint.horizontal, &c.horizontal_line)];
                    if tick_with(ui, 0.0, &mut on, "Vertical grid lines", |ui| _ = pen(ui, "Vertical grid lines", &mut c.vertical_line, inks[0])) {
                        under(grid, &mut c.vertical, &mut c.horizontal, on);
                    }
                    let mut on = *grid && c.horizontal;
                    if tick_with(ui, 0.0, &mut on, "Horizontal grid lines", |ui| _ = pen(ui, "Horizontal grid lines", &mut c.horizontal_line, inks[1])) {
                        under(grid, &mut c.horizontal, &mut c.vertical, on);
                    }
                    named_line(ui, "Pane separators", |ui| _ = swatch(ui, "Pane separators", &mut c.separators, paint.separators, true, None));
                    named_line(ui, "Cursor lines", |ui| _ = pen(ui, "Cursor lines", &mut c.cursor, paint.cursor.stroke.color));
                    named_line(ui, "Watermark", |ui| {
                        let mark = &mut self.state.smc.watermark;
                        let [mut a, mut b, mut d] = c.mark.map(|m| m && mark.on);
                        let mut source = mark.label && mark.on;
                        if several(ui, "mark", &mut [(&mut a, "Ticker"), (&mut b, "Interval"), (&mut d, "Description"), (&mut source, "Source")]) {
                            (c.mark, mark.label) = ([a, b, d], source);
                            mark.on = a || b || d || source;
                        }
                        let [r, g, blue] = mark.color;
                        let mut ink = Some([r, g, blue, (f32::from(c.mark_alpha.min(100)) * 2.55).round() as u8]);
                        if swatch(ui, "Watermark", &mut ink, Color32::GRAY, true, None) {
                            let [r, g, b, a] = ink.unwrap_or([120, 123, 134, 41]);
                            mark.color = [r, g, b];
                            c.mark_alpha = (f32::from(a) / 2.55).round() as u8;
                        }
                    });
                });
                return;
            }
            kit::group(ui, "SCALES", |ui| {
                named_line(ui, "Text", |ui| {
                    swatch(ui, "Text", &mut c.text, paint.text, true, None);
                    let sizes = [10.0, 11.0, 12.0, 13.0, 14.0, 16.0, 18.0, 20.0].map(|v: f32| (v, format!("{v}")));
                    pick(ui, "text-size", &mut c.text_size, &sizes.each_ref().map(|s| (s.0, s.1.as_str())));
                });
                named_line(ui, "Lines", |ui| _ = swatch(ui, "Lines", &mut c.lines, paint.lines, true, None));
            });
            kit::group(ui, "BUTTONS", |ui| {
                named_line(ui, "Navigation", |ui| shows(ui, "navigation", &mut c.navigation));
                named_line(ui, "Pane", |ui| shows(ui, "pane", &mut c.pane));
            });
            kit::group(ui, "MARGINS", |ui| {
                for (name, v, most, unit) in [("Top", &mut c.margin_top, 40.0, " %"), ("Bottom", &mut c.margin_bottom, 40.0, " %"), ("Right", &mut c.margin_right, 200.0, " bars")] {
                    named_line(ui, name, |ui| _ = ui.add(egui::DragValue::new(v).range(0.0..=most).speed(0.3).max_decimals(0).suffix(unit)));
                }
            });
        });
    }

    fn trading_tab(&mut self, ui: &mut egui::Ui, pal: Palette) {
        if cfg!(target_os = "android") {
            ui.label("Trading is on the Windows app only.");
            return;
        }
        halves(ui, |ui, side| {
            let t = &mut self.state.chart.trading;
            if side == 0 {
                kit::group(ui, "GENERAL", |ui| {
                    let mut buttons = !self.state.hide_ticket;
                    if tick(ui, 0.0, &mut buttons, "Buy/sell buttons") {
                        self.state.hide_ticket = !buttons;
                    }
                    note(ui, 24.0, "Displays buy and sell buttons directly on the chart");
                    let mut one = self.trade.one_click();
                    ui.add_enabled_ui(self.trade.account.is_some(), |ui| {
                        if tick(ui, 0.0, &mut one, "One-click trading") {
                            self.trade.want_one_click(one);
                            // Its warning opens in place of this window; what was set here stays.
                            if one {
                                self.settings = None;
                            }
                        }
                    });
                    note(ui, 24.0, if self.trade.account.is_some() { "Instantly place, edit, cancel orders, or close positions without confirmation" } else { "Needs MetaTrader 5 connected" });
                    tick(ui, 0.0, &mut t.flip, "Switch between limit and stop orders on drag");
                    note(ui, 24.0, "Changes the order type based on where you drag it relative to the current price");
                    let mut on = self.state.sound && t.sound;
                    if tick_with(ui, 0.0, &mut on, "Execution sound", |ui| loudness(ui, &mut t.volume)) {
                        under(&mut self.state.sound, &mut t.sound, &mut self.state.chart.alerts.sound, on);
                    }
                    named_line(ui, "", |ui| tones(ui, "exec-tone", &mut t.tone, t.volume, Cue::Filled));
                    tick(ui, 0.0, &mut t.only_rejections, "Show only rejection notifications");
                });
                kit::group(ui, "ORDERS", |ui| {
                    named_line(ui, "Default volume", |ui| _ = ui.add(egui::DragValue::new(&mut self.trade.prefs.lots).speed(0.01).range(0.001..=10_000.0).max_decimals(3).suffix(" lots")));
                });
                return;
            }
            kit::group(ui, "APPEARANCE", |ui| {
                named_line(ui, "Buy and sell", |ui| {
                    swatch(ui, "Buy", &mut t.buy, theme::BUY, false, None);
                    ui.label("Buy");
                    ui.add_space(10.0);
                    swatch(ui, "Sell", &mut t.sell, theme::SELL, false, None);
                    ui.label("Sell");
                });
                note(ui, 0.0, "Order buttons, positions and their lines on the chart");
                tick(ui, 0.0, &mut t.positions, "Positions and orders");
                ui.add_enabled_ui(t.positions, |ui| {
                    tick(ui, 24.0, &mut t.reverse, "Reverse position button");
                    note(ui, 48.0, "Beside the open position on the chart, while the pointer is on it");
                    line(ui, 24.0, |ui| _ = ui.label("Trading controls"), |ui| _ = pick(ui, "controls", &mut t.controls, &Show::ALL));
                    note(ui, 24.0, "Sets visibility of elements for trade actions");
                    line(ui, 24.0, |ui| _ = ui.label("Profit and loss"), |ui| _ = pick(ui, "result", &mut t.result, &[(0, "Money"), (1, "Percent"), (2, "Money and percent")]));
                    tick(ui, 24.0, &mut t.full, "Lines across the whole chart");
                });
                ui.add_enabled_ui(t.positions, |ui| {
                    line(ui, 24.0, |ui| _ = ui.label("Layered trades"), |ui| _ = pick(ui, "layers", &mut t.all_lines, &[(false, "Average"), (true, "All")]));
                    note(ui, 24.0, "Several trades on one side: one average line, or a line for each");
                });
                tick(ui, 0.0, &mut t.marks, "Executions");
                ui.add_enabled_ui(t.marks, |ui| tick(ui, 24.0, &mut t.mark_text, "Execution labels"));
            });
            kit::group(ui, "LOCAL AGENT", |ui| {
                ui.add_enabled_ui(self.state.agent_control, |ui| tick(ui, 0.0, &mut self.trade.prefs.agent_trade, "Agent may trade through MetaTrader 5"));
                if !self.state.agent_control {
                    note(ui, 24.0, "Switch agent control on under OpenView, Security first.");
                }
                named_line(ui, "Largest agent order", |ui| _ = ui.add(egui::DragValue::new(&mut self.trade.prefs.agent_max_lots).speed(0.01).range(0.01..=100.0).max_decimals(2).suffix(" lots")));
                note(ui, 0.0, "With One-click on, the agent's orders go without a confirmation box.");
            });
        });
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width().min(560.0));
            ui.label(RichText::new(format!("{}  Trading is risky: you can lose money. Try a demo account first. OpenView gives no financial advice.", icon::WARNING)).color(pal.down).size(12.0));
        });
    }

    fn alerts_tab(&mut self, ui: &mut egui::Ui) {
        let paint = self.painted();
        halves(ui, |ui, side| {
            let a = &mut self.state.chart.alerts;
            if side == 0 {
                kit::group(ui, "CHART LINE VISIBILITY", |ui| {
                    tick_with(ui, 0.0, &mut a.lines, "Alert lines", |ui| {
                        for (k, name) in ["Alert above the price", "Alert below the price"].into_iter().enumerate() {
                            swatch(ui, name, &mut a.colors[k], paint.alerts[k], true, None);
                        }
                    });
                    note(ui, 24.0, "The first colour waits above the price, the second below it");
                    tick(ui, 0.0, &mut a.only_active, "Only active alerts");
                });
                return;
            }
            kit::group(ui, "NOTIFICATIONS", |ui| {
                let mut on = self.state.sound && a.sound;
                if tick_with(ui, 0.0, &mut on, "Alert volume", |ui| loudness(ui, &mut a.volume)) {
                    under(&mut self.state.sound, &mut a.sound, &mut self.state.chart.trading.sound, on);
                }
                named_line(ui, "", |ui| tones(ui, "alert-tone", &mut a.tone, a.volume, Cue::Alert));
                tick(ui, 0.0, &mut a.hide, "Automatically hide toasts");
                note(ui, 24.0, "After 8 seconds. Off, an alert's message stays until you close it.");
            });
        });
    }

    fn events_tab(&mut self, ui: &mut egui::Ui) {
        let paint = self.painted();
        halves(ui, |ui, side| {
            let e = &mut self.state.chart.events;
            if side == 1 {
                kit::group(ui, "NEWS", |ui| {
                    tick(ui, 0.0, &mut e.latest, "Latest news");
                    note(ui, 24.0, "The newest release for this symbol, marked at the last candle for a day");
                    tick(ui, 0.0, &mut e.notify, "News notification");
                    note(ui, 24.0, "A message and the alert sound when a release comes out");
                });
                return;
            }
            kit::group(ui, "EVENTS", |ui| {
                tick_with(ui, 0.0, &mut e.breaks, "Session breaks", |ui| _ = pen(ui, "Session breaks", &mut e.break_line, paint.breaks.stroke.color));
                tick(ui, 0.0, &mut e.economic, "Economic events");
                ui.add_enabled_ui(e.economic, |ui| {
                    tick(ui, 24.0, &mut e.only_future, "Only future events");
                    tick_with(ui, 24.0, &mut e.event_breaks, "Events breaks", |ui| _ = pen(ui, "Events breaks", &mut e.event_line, paint.event.stroke.color));
                });
                note(ui, 0.0, "Medium and high importance, for the symbol on the chart. From biquote.io, asked while one of these is on.");
            });
        });
    }

    /// Ready-made looks, the person's own, and a name to save the present one under.
    pub(super) fn template_menu(&mut self, ui: &mut egui::Ui, high: f32) {
        let button = ui.add(egui::Button::new(format!("Template  {}", icon::CARET_DOWN)).stroke(Stroke::new(1.0, ui.visuals().weak_text_color())).min_size(vec2(104.0, high)));
        let state = &mut self.state;
        let name = &mut self.template_name;
        egui::Popup::menu(&button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(250.0);
            let row = |ui: &mut egui::Ui, text: &str| ui.add(egui::Button::new(text).right_text("").min_size(vec2(ui.available_width(), if kit::finger() { 44.0 } else { 28.0 }))).clicked();
            if row(ui, "Apply default") {
                chart_set::standard(state);
                ui.close();
            }
            for (name, t) in chart_set::ready() {
                if row(ui, name) {
                    // The watermark is the person's own words, not part of these.
                    Template { mark: state.smc.watermark, ..t }.put(state);
                    ui.close();
                }
            }
            if !state.chart_templates.is_empty() {
                ui.separator();
            }
            let (mut use_, mut gone) = (None, None);
            for (name, t) in &state.chart_templates {
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(name.as_str()).truncate().right_text("").min_size(vec2(206.0, 28.0))).clicked() {
                        use_ = Some(*t);
                    }
                    if named(ui.button(icon::TRASH), &format!("Delete the template {name}")).on_hover_text("Delete this template").clicked() {
                        gone = Some(name.clone());
                    }
                });
            }
            if let Some(t) = use_ {
                t.put(state);
                ui.close();
            }
            if let Some(g) = gone {
                state.chart_templates.remove(&g);
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(name).hint_text("Name this look").desired_width(150.0));
                if ui.button(format!("{}  Save", icon::FLOPPY_DISK)).clicked() && !name.trim().is_empty() {
                    let kept = Template::of(state);
                    state.chart_templates.insert(name.trim().to_string(), kept);
                    name.clear();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_switch_does_not_bring_the_other_along() {
        // The grid was off as a whole; only the vertical lines are wanted now.
        let (mut grid, mut vertical, mut horizontal) = (false, true, true);
        under(&mut grid, &mut vertical, &mut horizontal, true);
        assert_eq!((grid, vertical, horizontal), (true, true, false));
        under(&mut grid, &mut vertical, &mut horizontal, false);
        assert_eq!((grid, vertical, horizontal), (true, false, false));
    }

    #[test]
    fn cancel_covers_the_trading_choices() {
        let (mut s, mut p) = (State::default(), trade::Prefs::default());
        let before = Before::of(&s, &p);
        (p.lots, p.panel, p.agent_trade, p.agent_max_lots) = (5.0, false, true, 9.0);
        s.chart.trading.flip = true;
        before.restore(&mut s, &mut p);
        assert!(p == trade::Prefs::default() && !s.chart.trading.flip);
    }
}
