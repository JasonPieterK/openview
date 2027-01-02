//! The one settings window for the whole app.

use super::*;
use crate::kit;
use crate::theme;
use openview::update;

use super::settings_tabs::{self, Before, TABS};

/// The first page that is the app's own and not the chart's.
pub(super) const OWN: usize = TABS.len();
const LOOK: usize = OWN + 1;
const LAYOUT: usize = OWN + 2;
const DATA: usize = OWN + 3;
const KEYS_PAGE: usize = OWN + 4;
pub(super) const ACCOUNT: usize = OWN + 5;
pub(super) const SECURITY: usize = OWN + 6;
const LEGAL: usize = OWN + 7;
pub(super) const METATRADER: usize = OWN + 8;
const LOCK: usize = OWN + 9;

/// The list at the left, and the phone's first page.
const GROUPS: [(&str, &[usize]); 4] = [
    ("Chart", &[0, 1, 2, 3, 6]),
    ("Trading", &[4, 5, METATRADER, LOCK]),
    ("App", &[OWN, LOOK, LAYOUT, DATA, KEYS_PAGE]),
    ("You", &[ACCOUNT, SECURITY, LEGAL]),
];

const PAGES: [(&str, &str); 10] = [
    (icon::GEAR_SIX, "General"),
    (icon::PALETTE, "Appearance"),
    (icon::LAYOUT, "Layout"),
    (icon::PLUGS, "Data"),
    (icon::KEYBOARD, "Keys"),
    (icon::USER_CIRCLE, "Account"),
    (icon::SHIELD_CHECK, "Security"),
    (icon::SCALES, "Legal"),
    (icon::CHART_LINE_UP, "MetaTrader"),
    (icon::LOCK_SIMPLE, "Child lock"),
];

fn page_of(k: usize) -> (&'static str, &'static str) {
    TABS.get(k).or_else(|| PAGES.get(k.wrapping_sub(OWN))).copied().unwrap_or(TABS[0])
}

const KEYS: [(&str, &str); 17] = [
    ("Wheel", "Zoom about the newest candle"),
    ("Ctrl + wheel or pinch", "Zoom about the pointer"),
    ("Shift + wheel, drag", "Move the chart"),
    ("Drag price or time axis", "Stretch that axis"),
    ("Double-click an axis", "Back to automatic"),
    ("Right click", "Buy, sell, alert and chart actions"),
    ("Letters", "Search symbols"),
    ("Digits, then Enter", "Change timeframe (15, 1h, 4h, 1d, 1w)"),
    ("Arrows, Ctrl + arrows", "Move; faster or zoom"),
    ("Ctrl + K", "Symbol search"),
    ("Ctrl + Z", "Undo a drawing"),
    ("Del", "Delete the selected drawing"),
    ("Esc", "Cancel the tool"),
    ("Alt + R", "Reset the chart"),
    ("Alt + L / P", "Log / percent scale"),
    ("Alt + T, H, V, C, F", "Trend, horizontal, vertical, cross, Fibonacci"),
    ("Alt + Shift + R", "Rectangle"),
];

/// The phone's first page: the list of the others. On a wide screen it shows the first tab.
pub(super) const HOME: usize = OWN + PAGES.len();

/// How the window's footer was left.
#[derive(PartialEq)]
enum Left {
    Stay,
    Ok,
    Cancel,
}

impl App {
    pub(super) fn app_settings_window(&mut self, ctx: &egui::Context, pal: Palette) {
        // Changes show at once; Cancel goes back to how things were when the window opened.
        match (&self.settings, &self.before) {
            (Some(_), None) => self.before = Some(Before::of(&self.state, &self.trade.prefs)),
            (None, Some(_)) => self.before = None,
            _ => {}
        }
        self.settings_page = self.settings.unwrap_or(self.settings_page);
        let Some(t) = dialog_open(ctx, "app-settings", self.settings.is_some()) else { return };
        let mut page = self.settings_page;
        let mut open = true;
        let mut left = Left::Stay;
        dialog(ctx, "Settings", "app-settings", t, &mut open, |ui| {
            let screen = ui.ctx().content_rect().size();
            if kit::phone(ui.ctx()) {
                // The whole screen, with the buttons at its foot.
                let tall = (screen.y - if kit::short(ui.ctx()) { 150.0 } else { 200.0 }).max(120.0);
                egui::ScrollArea::vertical().id_salt(("phone-page", page)).max_height(tall).min_scrolled_height(tall).auto_shrink([false, false]).show(ui, |ui| {
                    // The list lies left of every page.
                    let turn = motion::Page::start(ui, "settings-phone", if page == HOME { 0 } else { page + 1 });
                    if page == HOME {
                        self.settings_list(ui, &mut page);
                        turn.end(ui);
                        return;
                    }
                    if ui.add(egui::Button::new(format!("{}  All settings", icon::CARET_LEFT)).min_size(vec2(0.0, 44.0))).clicked() {
                        page = HOME;
                        turn.end(ui);
                        return;
                    }
                    ui.label(RichText::new(page_of(page).1).font(bold(18.0)));
                    self.settings_body(ui, pal, page);
                    turn.end(ui);
                });
                left = self.settings_foot(ui);
                return;
            }
            // Landscape: at most 1040 by 660, and 24 clear of the window.
            kit::width(ui, (screen.x - 80.0).min(1008.0));
            // The frame, the header and the footer add 140 to the body.
            let tall = ((screen.y - 48.0).min(660.0) - 140.0).max(120.0);
            let shown = if page >= HOME { 0 } else { page };
            ui.with_layout(Layout::left_to_right(Align::TOP), |ui| {
                ui.allocate_ui_with_layout(vec2(158.0, tall), Layout::top_down_justified(Align::LEFT), |ui| {
                    ui.spacing_mut().button_padding = vec2(10.0, 1.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.spacing_mut().interact_size.y = 20.0;
                    ui.spacing_mut().item_spacing.y = 1.0;
                    egui::ScrollArea::vertical().id_salt("settings-list").max_height(tall).auto_shrink([false, false]).show(ui, |ui| {
                        let mut mark = motion::Choice::new(ui);
                        for (title, pages) in GROUPS {
                            ui.add_space(3.0);
                            ui.label(RichText::new(title).size(11.0).color(pal.mute));
                            // A touch screen has no keys to list.
                            for &k in pages.iter().filter(|&&k| k != KEYS_PAGE || !kit::finger()) {
                                let (glyph, name) = page_of(k);
                                let on = k == shown;
                                let res = ui.add(egui::Button::selectable(on, format!("{glyph}   {name}")).right_text("").min_size(vec2(0.0, 22.0)));
                                res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                                mark.saw(&res, on);
                                if res.clicked() && !on {
                                    page = k;
                                }
                            }
                        }
                        mark.end(ui, "settings-tab");
                    });
                });
                ui.add_space(10.0);
                let wide = ui.available_width();
                ui.allocate_ui_with_layout(vec2(wide, tall), Layout::top_down(Align::LEFT), |ui| {
                    // One size for every page; only this column scrolls.
                    ui.set_min_size(vec2(wide, tall));
                    egui::ScrollArea::vertical().id_salt(("page", shown)).auto_shrink([false, false]).show(ui, |ui| {
                        motion::page(ui, "settings-page", shown, |ui| {
                            let top = ui.cursor().top();
                            self.settings_body(ui, pal, shown);
                            // What a short page leaves free shows the chart, as it changes.
                            // Appearance has a picture of its own.
                            let room = tall - (ui.cursor().top() - top) - 8.0;
                            if shown != LOOK && room >= 130.0 {
                                self.chart_preview(ui, pal, room);
                            }
                        });
                    });
                });
            });
            left = self.settings_foot(ui);
        });
        if left == Left::Cancel {
            if let Some(before) = self.before.take() {
                before.restore(&mut self.state, &mut self.trade.prefs);
                self.refresh();
            }
        }
        self.settings_page = page;
        self.settings = (open && left == Left::Stay && self.settings.is_some()).then_some(page);
    }

    /// The active chart, small, in the colours and shape chosen.
    fn chart_preview(&self, ui: &mut egui::Ui, pal: Palette, high: f32) {
        let pane = &self.state.layout.panes[self.active];
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover());
        let bars = self.bars.get(&self.key(self.active)).map_or(&[][..], Vec::as_slice);
        if super::symbols::mini_chart(ui.painter(), rect, &self.state, self.styled.0, bars, pane.kind, &[]).is_none() {
            ui.painter().rect_filled(rect, 8.0, pal.panel2);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Loading chart", theme::ui_font(12.0), pal.mute);
        }
        let name = format!("{}  {}", pane.symbol.name, openview::core::label(pane.tf));
        let ink = crate::canvas::paint(&self.state, self.styled.0).text;
        ui.painter().text(rect.min + vec2(10.0, 8.0), Align2::LEFT_TOP, name, bold(12.0), ink);
    }

    /// Template at the left, Cancel and Ok at the right.
    fn settings_foot(&mut self, ui: &mut egui::Ui) -> Left {
        let mut left = Left::Stay;
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let high = if kit::finger() || kit::phone(ui.ctx()) { 44.0 } else { 32.0 };
            self.template_menu(ui, high);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ink = ui.visuals().text_color();
                let ground = ui.visuals().panel_fill;
                if ui.add(egui::Button::new(RichText::new("Ok").font(bold(14.0)).color(ground)).fill(ink).min_size(vec2(64.0, high))).clicked() {
                    left = Left::Ok;
                }
                if ui.add(egui::Button::new("Cancel").stroke(Stroke::new(1.0, ink)).min_size(vec2(78.0, high))).on_hover_text("Back to how it was when this window opened").clicked() {
                    left = Left::Cancel;
                }
            });
        });
        left
    }

    fn settings_list(&mut self, ui: &mut egui::Ui, page: &mut usize) {
        let look = format!("{}, {}", if self.state.dark { "Dark" } else { "Light" }, theme::FAMILIES[usize::from(self.state.theme) % 4]);
        let account = self.account.as_ref().and_then(|a| a.email.clone()).unwrap_or_else(|| "Sign in to sync".into());
        for (title, pages) in GROUPS {
            kit::group(ui, title, |ui| {
                for &k in pages.iter().filter(|&&k| k != KEYS_PAGE || !kit::finger()) {
                    let sub = match k {
                        0..OWN => settings_tabs::ABOUT[k],
                        OWN => "Second currency, updates",
                        LOOK => &look,
                        LAYOUT => "What is on screen",
                        DATA => "Sources",
                        KEYS_PAGE => "Keyboard and mouse",
                        ACCOUNT => &account,
                        SECURITY => "Password, two-step, agent",
                        LEGAL => "Terms, privacy",
                        METATRADER => "Charts, trading, account",
                        _ => "PIN and what it holds",
                    };
                    let (glyph, name) = page_of(k);
                    if kit::link(ui, glyph, name, sub) {
                        *page = k;
                    }
                }
            });
        }
    }

    fn settings_body(&mut self, ui: &mut egui::Ui, pal: Palette, page: usize) {
        match page {
            0..OWN => self.chart_tab(ui, pal, page),
            OWN => two(ui, |ui, side| {
                if side == 0 {
                    self.currency_group(ui);
                } else {
                    self.update_settings(ui);
                }
            }),
            METATRADER => self.metatrader_page(ui),
            LOCK => self.lock_page(ui),
            LOOK => self.appearance_page(ui, pal),
            DATA => self.data_page(ui, pal),
            KEYS_PAGE => two(ui, |ui, side| {
                kit::card(ui, |ui| {
                    egui::Grid::new(("keys", side)).num_columns(2).striped(true).spacing([16.0, 8.0]).show(ui, |ui| {
                        let half = KEYS.len().div_ceil(2);
                        for (key, what) in KEYS.iter().skip(side * half).take(half) {
                            ui.label(RichText::new(*key).font(mono(12.0)));
                            ui.add(egui::Label::new(*what).wrap());
                            ui.end_row();
                        }
                    });
                });
            }),
            ACCOUNT => self.account_body(ui),
            SECURITY => two(ui, |ui, side| {
                if side == 0 {
                    kit::group(ui, "Password", |ui| self.password_body(ui));
                    kit::group(ui, "Address and devices", |ui| self.owner_body(ui));
                    kit::group(ui, "Local agent", |ui| {
                        kit::toggle(ui, icon::ROBOT, "Agent control", "A local program may drive this app", &mut self.state.agent_control);
                        ui.add_enabled_ui(self.state.agent_control && !cfg!(target_os = "android"), |ui| {
                            kit::toggle(ui, icon::LIGHTNING, "Agent may trade", "In MetaTrader", &mut self.trade.prefs.agent_trade);
                        });
                    });
                } else {
                    kit::group(ui, "Two-step sign-in", |ui| self.two_step_body(ui));
                    kit::group(ui, "Recent sign-ins", |ui| self.recent_body(ui));
                }
            }),
            LAYOUT => self.layout_page(ui),
            _ => {
                // About 75 letters to a line. The licence lines are longer, so they scroll sideways.
                let wide = ui.available_width().min(500.0);
                egui::ScrollArea::horizontal().id_salt("legal").max_width(wide).show(ui, |ui| {
                    ui.set_max_width(wide);
                    self.legal_page(ui);
                });
            }
        }
    }

    fn data_page(&mut self, ui: &mut egui::Ui, pal: Palette) {
        two(ui, |ui, side| {
            if side == 1 {
                return;
            }
            kit::group(ui, "Sources", |ui| {
                for (src, (ok, text)) in &self.status {
                    let name = if *src == src_id(Source::Binance) { src_name(Source::Binance) } else { "MetaTrader 5" };
                    let glyph = if *ok { icon::PLUGS_CONNECTED } else { icon::PLUGS };
                    kit::row(ui, glyph, name, text, |ui| {
                        ui.label(RichText::new(if *ok { icon::CHECK_CIRCLE } else { icon::WARNING_CIRCLE }).size(18.0).color(if *ok { pal.up } else { pal.down }));
                    });
                }
            });
            ui.scope(|ui| {
                ui.set_max_width(ui.available_width().min(460.0));
                ui.label(RichText::new("Binance gives crypto with no account, and Bybit takes over when Binance does not answer. MetaTrader 5 gives gold, forex, indices and stocks from your broker: install it, open it and log in once. News comes from biquote.io. It is fetched while News is open or while a setting under Events uses it.").size(12.0));
            });
        });
    }

    /// The second currency money is also shown in.
    pub(super) fn currency_group(&mut self, ui: &mut egui::Ui) {
        kit::group(ui, "Second currency", |ui| {
            let code = self.state.second_currency.clone();
            let name = openview::convert::CURRENCIES.iter().find(|c| c.0 == code).map_or("Off", |c| c.1);
            kit::row(ui, icon::CURRENCY_CIRCLE_DOLLAR, "Also show money in", name, |ui| {
                if !code.is_empty() {
                    ui.label(RichText::new(&code).font(mono(12.0)));
                    flags::flag(ui, &code);
                }
            });
            if flags::currency_list(ui, "settings-currency", &mut self.state.second_currency, 168.0) {
                // A typed rate was for the currency picked before.
                self.state.second_rate = 0.0;
            }
            if !self.state.second_currency.is_empty() {
                let from = self.trade.account.as_ref().map_or("account currency".to_string(), |a| a.currency.clone());
                let sub = if self.state.second_rate > 0.0 {
                    "Your own rate".to_string()
                } else {
                    match &self.second.known {
                        Some(r) => format!("Daily rate {}, {}", openview::convert::rate_text(r.rate), r.day),
                        None if self.second.failed => "No rate yet: no connection to frankfurter.dev".to_string(),
                        None => "Daily rate, shown once MetaTrader is connected".to_string(),
                    }
                };
                kit::row(ui, icon::ARROWS_LEFT_RIGHT, &format!("1 {from} ="), &sub, |ui| {
                    ui.add(egui::DragValue::new(&mut self.state.second_rate).speed(1.0).range(0.0..=1e9).max_decimals(12).custom_formatter(|v, _| if v > 0.0 { format!("{v}") } else { "Daily".into() }));
                });
            }
        });
        kit::group(ui, "First-run setup", |ui| {
            if kit::link(ui, icon::HAND_WAVING, "Run it again", "Name, look, currency, chart and lock") {
                self.state.onboarded = false;
                self.settings = None;
            }
        });
    }

    fn appearance_page(&mut self, ui: &mut egui::Ui, pal: Palette) {
        // A low window needs the room for the settings themselves.
        if kit::phone(ui.ctx()) || ui.ctx().content_rect().height() >= 640.0 {
            preview(ui, crate::canvas::paint(&self.state, if self.state.dark { 0.0 } else { 1.0 }).pal);
        }
        two(ui, |ui, side| {
            if side == 0 {
                kit::group(ui, "Theme", |ui| {
                    kit::row(ui, icon::MOON, "Mode", "", |ui| {
                        kit::seg(ui, &mut self.state.dark, &[(false, "Light"), (true, "Dark")]);
                    });
                    kit::row(ui, icon::PALETTE, "Colours", theme::FAMILIES[usize::from(self.state.theme) % 4], |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        // Right to left, so the last is painted first.
                        for (k, name) in theme::FAMILIES.iter().enumerate().rev() {
                            let color = theme::family(k as u8, self.state.dark).accent;
                            let on = usize::from(self.state.theme) == k;
                            if dot(ui, color, on, name) {
                                self.state.theme = k as u8;
                                self.state.look.remove("accent");
                                // The candles come with the theme.
                                self.state.chart.symbol.body_color = [None; 2];
                                self.state.chart.symbol.border_color = [None; 2];
                                self.state.chart.symbol.wick_color = [None; 2];
                            }
                        }
                    });
                    kit::row(ui, icon::EYEDROPPER, "Your own accent", "Any colour", |ui| {
                        let now = pal.accent;
                        let mut c = [now.r(), now.g(), now.b()];
                        let picker = ui.color_edit_button_srgb(&mut c);
                        if picker.changed() {
                            self.state.look.insert("accent".into(), c);
                        }
                        kit::name(picker, "Your own accent colour");
                        if self.state.look.contains_key("accent") && kit::name(ui.button(icon::ARROW_COUNTER_CLOCKWISE), "Back to the theme colour").on_hover_text("Back to the theme colour").clicked() {
                            self.state.look.remove("accent");
                        }
                    });
                    if kit::link(ui, icon::SLIDERS_HORIZONTAL, "Every colour", "Candles, lines, background") {
                        self.colours_open = true;
                        self.settings = None;
                    }
                });
                return;
            }
            kit::group(ui, "Size and shape", |ui| {
                kit::row(ui, icon::TEXT_AA, "Size", "", |ui| {
                    kit::seg(ui, &mut self.state.size, &[(1, "S"), (0, "M"), (2, "L")]);
                });
                kit::row(ui, icon::ROWS, "Spacing", "", |ui| {
                    kit::seg(ui, &mut self.state.compact, &[(false, "Roomy"), (true, "Compact")]);
                });
                kit::row(ui, icon::SQUARE, "Corners", "", |ui| {
                    kit::seg(ui, &mut self.state.corners, &[(0, "Round"), (1, "Soft"), (2, "Square")]);
                });
            });
            kit::group(ui, "Glass", |ui| {
                let mut solid = !self.state.blur;
                kit::toggle(ui, icon::DROP_HALF, "Reduce transparency", "Solid popups and messages, no frosted glass", &mut solid);
                self.state.blur = !solid;
            });
            kit::group(ui, "Feedback", |ui| {
                kit::toggle(ui, icon::SPEAKER_HIGH, "Sounds", "All of them; each kind is under Trading and Alerts", &mut self.state.sound);
                if cfg!(target_os = "android") {
                    kit::toggle(ui, icon::VIBRATE, "Vibrate", "On taps and alerts", &mut self.state.vibrate);
                }
            });
        });
    }

    fn layout_page(&mut self, ui: &mut egui::Ui) {
        two(ui, |ui, side| {
            if side == 0 {
                kit::group(ui, "Show", |ui| {
                    kit::toggle(ui, icon::SIDEBAR_SIMPLE, "Watchlist", "", &mut self.state.show_watch);
                    if kit::toggle(ui, icon::PENCIL_RULER, "Drawing tools", "", &mut self.state.show_tools) {
                        // No tool stays picked with its button out of sight.
                        self.tool = None;
                        self.pending.clear();
                    }
                    kit::toggle(ui, icon::PERCENT, "Change in the watchlist", "The day's move under each price", &mut self.state.watch_change);
                    let mut tags = !self.state.hide_tags;
                    kit::toggle(ui, icon::TAG, "Indicator names", "On the chart", &mut tags);
                    self.state.hide_tags = !tags;
                    if !cfg!(target_os = "android") {
                        kit::toggle(ui, icon::BRIEFCASE, "Positions and history", "", &mut self.trade.prefs.panel);
                        let mut order = self.trade.prefs.order && self.trade.prefs.seen;
                        if kit::toggle(ui, icon::RECEIPT, "Order ticket", "Beside the chart", &mut order) {
                            (self.trade.prefs.order, self.trade.prefs.seen) = (order, true);
                        }
                    }
                });
                return;
            }
            kit::group(ui, "Start", |ui| {
                kit::row(ui, icon::CLOCK, "Timeframe", "At start", |ui| {
                    let name = self.state.opening_tf.map_or("Last used".to_string(), openview::core::label);
                    egui::ComboBox::from_id_salt("opening-tf").selected_text(name).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.state.opening_tf, None, "Last used");
                        for (k, t) in TIMEFRAMES.iter().enumerate() {
                            ui.selectable_value(&mut self.state.opening_tf, Some(k), t.0);
                        }
                        for k in self.state.custom_tfs.clone() {
                            ui.selectable_value(&mut self.state.opening_tf, Some(k), openview::core::label(k));
                        }
                    });
                });
            });
            // A phone has no panels to size.
            if !super::phone::compact(ui.ctx()) {
                kit::group(ui, "Panel sizes", |ui| {
                    ui.label("Drag the line between two panels to size them. The arrows fold a panel to a strip; the switches above take one off the screen.");
                    if kit::secondary(ui, true, &format!("{}  Usual sizes", icon::ARROW_COUNTER_CLOCKWISE)) {
                        self.state.docks = Default::default();
                        self.state.folded = Default::default();
                        self.state.tiles = None;
                    }
                });
            }
        });
    }
}

/// The two halves of a settings page: side by side with level tops from 640 wide, else one after the other.
pub(super) fn two(ui: &mut egui::Ui, mut side: impl FnMut(&mut egui::Ui, usize)) {
    let wide = ui.available_width();
    if wide < 640.0 {
        side(ui, 0);
        side(ui, 1);
        return;
    }
    let (gap, within) = (16.0, ui.spacing().item_spacing.x);
    let half = (wide - gap) / 2.0;
    ui.with_layout(Layout::left_to_right(Align::TOP), |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for k in 0..2 {
            ui.allocate_ui_with_layout(vec2(half, 0.0), Layout::top_down(Align::LEFT), |ui| {
                ui.set_width(half);
                ui.spacing_mut().item_spacing.x = within;
                side(ui, k);
            });
        }
    });
}

/// A few candles in the colours being chosen.
fn preview(ui: &mut egui::Ui, pal: Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, ui.visuals().window_corner_radius, pal.panel);
    const C: [(f32, f32, bool); 14] = [(34., 22., true), (28., 18., true), (32., 16., false), (24., 22., true), (18., 20., true), (22., 14., false), (26., 18., false), (20., 20., true), (14., 18., true), (10., 22., true), (16., 14., false), (8., 20., true), (6., 18., true), (12., 16., false)];
    let step = (r.width() - 24.0) / C.len() as f32;
    for (i, (y, h, up)) in C.into_iter().enumerate() {
        let x = r.left() + 12.0 + step * (i as f32 + 0.5);
        let color = pal.candle[usize::from(!up)][0];
        p.vline(x, r.top() + y + 4.0..=r.top() + y + h + 14.0, egui::Stroke::new(1.5, color));
        p.rect_filled(Rect::from_min_size(pos2(x - 4.0, r.top() + y + 8.0), vec2(8.0, h)), 2.0, color);
    }
}

/// A colour to pick, ringed when chosen.
fn dot(ui: &mut egui::Ui, color: egui::Color32, on: bool, name: &str) -> bool {
    let side = if kit::finger() { 44.0 } else { 30.0 };
    let (r, res) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let ring = motion::presence(ui.ctx(), res.id, on);
    ui.painter().circle_filled(r.center(), 10.0, color);
    ui.painter().circle_stroke(r.center(), 12.0 + ring, egui::Stroke::new(1.5 * ring, ui.visuals().text_color()));
    kit::ring(ui, &res, r, 15);
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Where an update is, shared with the thread that fetches it.
#[derive(Clone, Default, PartialEq)]
pub(super) enum Step {
    #[default]
    Idle,
    Checking,
    Latest,
    Found(update::Release),
    Loading(update::Release, f32),
    Ready(update::Release, std::path::PathBuf),
    Failed(Option<update::Release>, String),
}

#[derive(Default)]
pub(super) struct Updates {
    step: std::sync::Arc<std::sync::Mutex<Step>>,
    checked: Option<Instant>,
    open: bool,
    /// The version already offered on its own, so "Later" is respected.
    offered: String,
}

impl Updates {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
    fn step(&self) -> Step {
        self.step.lock().map(|s| s.clone()).unwrap_or_default()
    }
    fn run(&self, ctx: &egui::Context, work: impl FnOnce(&dyn Fn(Step)) + Send + 'static) {
        let (step, ctx) = (self.step.clone(), ctx.clone());
        std::thread::spawn(move || {
            work(&|next| {
                if let Ok(mut s) = step.lock() {
                    *s = next;
                }
                ctx.request_repaint();
            })
        });
    }
}

impl App {
    fn check_for_update(&mut self, ctx: &egui::Context) {
        self.updates.checked = Some(Instant::now());
        if matches!(self.updates.step(), Step::Checking | Step::Loading(..)) {
            return;
        }
        if let Ok(mut s) = self.updates.step.lock() {
            *s = Step::Checking;
        }
        self.updates.run(ctx, |tell| {
            tell(match update::check() {
                Ok(Some(found)) => Step::Found(found),
                Ok(None) => Step::Latest,
                Err(e) => Step::Failed(None, e),
            })
        });
    }

    fn get_update(&mut self, ctx: &egui::Context, release: update::Release) {
        if let Ok(mut s) = self.updates.step.lock() {
            *s = Step::Loading(release.clone(), 0.0);
        }
        self.updates.run(ctx, move |tell| {
            let dir = if cfg!(target_os = "android") { std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("update") } else { std::env::temp_dir().join("openview-update") };
            let mut shown = 0.0;
            let got = update::download(&release, &dir, &mut |at| {
                if at - shown >= 0.02 {
                    shown = at;
                    tell(Step::Loading(release.clone(), at));
                }
            });
            tell(match got {
                Ok(path) => Step::Ready(release.clone(), path),
                Err(e) => Step::Failed(Some(release.clone()), e),
            });
        });
    }

    /// Hand the checked file to the system. The app closes on Windows so it can be replaced.
    fn install_update(&mut self, ctx: &egui::Context, path: &std::path::Path) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            let _ = ctx;
            crate::android::install(&path.to_string_lossy())
        }
        #[cfg(not(target_os = "android"))]
        {
            std::process::Command::new(path).args(["/S", "/R"]).spawn().map_err(|e| e.to_string())?;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            Ok(())
        }
    }

    /// The "Update ready" chip's state, for the status bar.
    pub(super) fn update_chip(&mut self, ui: &mut egui::Ui) {
        if matches!(self.updates.step(), Step::Found(_) | Step::Loading(..) | Step::Ready(..)) && ui.button(format!("{}  Update ready", icon::DOWNLOAD_SIMPLE)).clicked() {
            self.updates.open = true;
        }
    }

    pub(super) fn update_settings(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        kit::group(ui, "Updates", |ui| {
            let set_up = update::key().is_some();
            let said = match self.updates.step() {
                _ if !set_up => "Not set up in this build yet".into(),
                Step::Checking => "Checking".into(),
                Step::Latest => "You have the newest version".into(),
                Step::Failed(_, e) => e,
                Step::Found(r) | Step::Loading(r, _) | Step::Ready(r, _) => format!("Version {} is ready", r.version),
                Step::Idle => format!("Version {}", env!("CARGO_PKG_VERSION")),
            };
            ui.add_enabled_ui(set_up, |ui| {
                kit::toggle(ui, icon::CLOCK_CLOCKWISE, "Check for updates", "At start and once a day", &mut self.state.check_updates);
                kit::row(ui, icon::DOWNLOAD_SIMPLE, "This app", &said, |ui| {
                    if ui.button("Check now").clicked() {
                        self.check_for_update(&ctx);
                        self.updates.offered.clear();
                    }
                });
            });
        });
    }

    pub(super) fn update_window(&mut self, ctx: &egui::Context) {
        let day = std::time::Duration::from_secs(86_400);
        if self.state.check_updates && update::key().is_some() && self.updates.checked.is_none_or(|t| t.elapsed() > day) {
            self.check_for_update(ctx);
        }
        let step = self.updates.step();
        // Offered once on its own; after "Later" it waits in the status bar.
        if let Step::Found(r) = &step {
            if self.updates.offered != r.version {
                self.updates.offered = r.version.clone();
                self.updates.open = true;
            }
        }
        let Some(t) = dialog_open(ctx, "update", self.updates.open) else { return };
        let release = match &step {
            Step::Found(r) | Step::Loading(r, _) | Step::Ready(r, _) | Step::Failed(Some(r), _) => r.clone(),
            _ => return,
        };
        let (mut open, mut get, mut put, mut later) = (true, false, None, false);
        dialog(ctx, "Update ready", "update", t, &mut open, |ui| {
            kit::width(ui, 360.0);
            kit::card(ui, |ui| {
                kit::row(ui, icon::SPARKLE, &format!("Version {}", release.version), &format!("You have {}", env!("CARGO_PKG_VERSION")), |_| ());
                if !release.notes.is_empty() {
                    theme::need_glyphs(ui.ctx(), &release.notes);
                    ui.add(egui::Label::new(release.notes.as_str()).wrap());
                }
            });
            ui.add_space(8.0);
            match &step {
                Step::Loading(_, at) => {
                    kit::progress(ui, *at);
                    ui.label(RichText::new(format!("{:.0}%", at * 100.0)).size(12.0));
                }
                Step::Failed(_, e) => {
                    ui.label(format!("{}  {e}", icon::WARNING));
                    get = kit::primary(ui, true, "Try again");
                }
                Step::Ready(_, path) => {
                    if kit::primary(ui, true, "Install now") {
                        put = Some(path.clone());
                    }
                }
                _ => get = kit::primary_enter(ui, true, &format!("{}  Update", icon::DOWNLOAD_SIMPLE)),
            }
            later = kit::secondary(ui, true, "Later");
        });
        if get {
            self.get_update(ctx, release.clone());
        }
        if let Some(path) = put {
            if let Err(e) = self.install_update(ctx, &path) {
                if let Ok(mut s) = self.updates.step.lock() {
                    *s = Step::Failed(Some(release), e);
                }
            }
        }
        self.updates.open &= open && !later;
    }
}
