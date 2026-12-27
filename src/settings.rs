//! The one settings window for the whole app.

use super::*;
use crate::kit;
use crate::theme;
use openview::update;

pub(super) const ACCOUNT: usize = 6;
pub(super) const SECURITY: usize = 7;

const PAGES: [(&str, &str); 9] = [
    (icon::PALETTE, "Appearance"),
    (icon::CHART_LINE, "Chart"),
    (icon::LAYOUT, "Layout"),
    (icon::BRIEFCASE, "Trading"),
    (icon::PLUGS, "Data"),
    (icon::KEYBOARD, "Keys"),
    (icon::USER_CIRCLE, "Account"),
    (icon::SHIELD_CHECK, "Security"),
    (icon::SCALES, "Legal"),
];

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

/// The phone's first page: the list of the others. On a wide screen it shows Appearance.
pub(super) const HOME: usize = 9;
const DATA: usize = 4;

impl App {
    pub(super) fn app_settings_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let t = motion::presence(ctx, egui::Id::unique("app-settings-t"), self.settings.is_some());
        self.settings_page = self.settings.unwrap_or(self.settings_page);
        if t <= 0.0 {
            return;
        }
        let mut page = self.settings_page;
        let mut open = true;
        dialog(ctx, "Settings", "app-settings", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            kit::width(ui, 600.0);
            let screen = ui.ctx().content_rect().size();
            let tall = (screen.y - 170.0).clamp(220.0, 620.0);
            if kit::phone(ui.ctx()) {
                if page == HOME {
                    self.settings_list(ui, &mut page);
                    return;
                }
                if ui.button(format!("{}  All settings", icon::CARET_LEFT)).clicked() {
                    page = HOME;
                    return;
                }
                ui.label(RichText::new(PAGES[page].1).font(bold(18.0)));
                self.settings_body(ui, pal, page);
                return;
            }
            let shown = page.min(PAGES.len() - 1) % HOME;
            let shown = if page == HOME { 0 } else { shown };
            ui.with_layout(Layout::left_to_right(Align::TOP), |ui| {
                ui.allocate_ui_with_layout(vec2(150.0, tall), Layout::top_down_justified(Align::LEFT), |ui| {
                    ui.spacing_mut().button_padding = vec2(10.0, 9.0);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let slot = ui.painter().add(egui::Shape::Noop);
                    let color = ui.visuals().selection.bg_fill;
                    let mut chosen = None;
                    ui.visuals_mut().selection.bg_fill = egui::Color32::TRANSPARENT;
                    for (k, (glyph, name)) in PAGES.iter().enumerate() {
                        let res = ui.add(egui::Button::selectable(shown == k, format!("{glyph}   {name}")).right_text(""));
                        if shown == k {
                            chosen = Some(res.rect);
                        }
                        if res.clicked() {
                            page = k;
                        }
                    }
                    motion::pill(ui, "settings-page", slot, chosen, color);
                });
                ui.add_space(10.0);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), tall), Layout::top_down(Align::LEFT), |ui| {
                    ui.label(RichText::new(PAGES[shown].1).font(bold(18.0)));
                    egui::ScrollArea::vertical().id_salt(("page", shown)).auto_shrink([false, false]).show(ui, |ui| self.settings_body(ui, pal, shown));
                });
            });
        });
        self.settings_page = page;
        self.settings = (open && self.settings.is_some() && !(self.account_open && self.account.as_ref().is_some_and(|a| a.email.is_none()))).then_some(page);
    }

    fn settings_list(&mut self, ui: &mut egui::Ui, page: &mut usize) {
        let look = format!("{}, {}", if self.state.dark { "Dark" } else { "Light" }, theme::FAMILIES[usize::from(self.state.theme) % 4]);
        let trading = if self.trade.one_click() { "One-click on" } else { "One-click off" };
        let account = self.account.as_ref().and_then(|a| a.email.clone()).unwrap_or_else(|| "Sign in to sync".into());
        let groups: [(&str, &[(usize, &str)]); 3] = [
            ("Look and feel", &[(0, &look), (1, "Time, scale, sound"), (2, "What is on screen")]),
            ("Trading and data", &[(3, trading), (DATA, "Sources and updates")]),
            ("You", &[(ACCOUNT, &account), (SECURITY, "Password, two-step, agent"), (5, "Keyboard and mouse"), (8, "Terms, privacy")]),
        ];
        for (title, rows) in groups {
            kit::group(ui, title, |ui| {
                for &(k, sub) in rows {
                    if kit::link(ui, PAGES[k].0, PAGES[k].1, sub) {
                        *page = k;
                    }
                }
            });
        }
    }

    fn settings_body(&mut self, ui: &mut egui::Ui, pal: Palette, page: usize) {
        match page {
            0 => self.appearance_page(ui, pal),
            1 => self.chart_page(ui),
            2 => self.layout_page(ui),
            3 => self.trading_page(ui, pal),
            DATA => self.data_page(ui, pal),
            5 => {
                kit::card(ui, |ui| {
                    egui::Grid::new("keys").num_columns(2).striped(true).spacing([20.0, 8.0]).show(ui, |ui| {
                        for (key, what) in KEYS {
                            ui.label(RichText::new(key).font(mono(12.0)));
                            ui.add(egui::Label::new(what).wrap());
                            ui.end_row();
                        }
                    });
                });
            }
            ACCOUNT => {
                kit::card(ui, |ui| self.account_body(ui));
            }
            SECURITY => {
                kit::group(ui, "Password", |ui| self.password_body(ui));
                kit::group(ui, "Two-step sign-in", |ui| self.two_step_body(ui));
                kit::group(ui, "Local agent", |ui| {
                    kit::toggle(ui, icon::ROBOT, "Agent control", "A local program may drive this app", &mut self.state.agent_control);
                    ui.add_enabled_ui(self.state.agent_control && !cfg!(target_os = "android"), |ui| {
                        kit::toggle(ui, icon::LIGHTNING, "Agent may trade", "In MetaTrader", &mut self.trade.prefs.agent_trade);
                    });
                });
            }
            _ => self.legal_page(ui),
        }
    }

    fn data_page(&mut self, ui: &mut egui::Ui, pal: Palette) {
        kit::group(ui, "Sources", |ui| {
            for (src, (ok, text)) in &self.status {
                let name = if *src == src_id(Source::Binance) { src_name(Source::Binance) } else { "MetaTrader 5" };
                let glyph = if *ok { icon::PLUGS_CONNECTED } else { icon::PLUGS };
                kit::row(ui, glyph, name, text, |ui| {
                    ui.label(RichText::new(if *ok { icon::CHECK_CIRCLE } else { icon::WARNING_CIRCLE }).size(18.0).color(if *ok { pal.up } else { pal.down }));
                });
            }
        });
        ui.label(RichText::new("Binance gives crypto with no account, and Bybit takes over when Binance does not answer. MetaTrader 5 gives gold, forex, indices and stocks from your broker: install it, open it and log in once. News comes from biquote.io and is fetched only while News is open.").size(12.0));
        self.update_settings(ui);
    }

    fn chart_page(&mut self, ui: &mut egui::Ui) {
        kit::group(ui, "Time", |ui| {
            kit::row(ui, icon::GLOBE, "Time zone", "", |ui| {
                kit::seg(ui, &mut self.state.utc, &[(true, "UTC"), (false, "This device")]);
            });
            kit::row(ui, icon::CLOCK, "Opens on", "Timeframe at start", |ui| {
                let name = self.state.opening_tf.map_or("Last used", |k| TIMEFRAMES[k.min(12)].0);
                egui::ComboBox::from_id_salt("opening-tf").selected_text(name).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.state.opening_tf, None, "Last used");
                    for (k, t) in TIMEFRAMES.iter().enumerate() {
                        ui.selectable_value(&mut self.state.opening_tf, Some(k), t.0);
                    }
                });
            });
        });
        kit::group(ui, "Scale", |ui| {
            let p = &mut self.state.layout.panes[self.active];
            kit::toggle(ui, icon::CHART_LINE_UP, "Logarithmic", "Equal steps for equal percent", &mut p.log);
            kit::toggle(ui, icon::PERCENT, "Percent", "Change from the first candle shown", &mut p.percent);
            kit::toggle(ui, icon::GRID_FOUR, "Grid lines", "", &mut self.state.grid);
        });
        kit::group(ui, "Feedback", |ui| {
            kit::toggle(ui, icon::SPEAKER_HIGH, "Sounds", "Orders, stops, targets and alerts", &mut self.state.sound);
            if cfg!(target_os = "android") {
                kit::toggle(ui, icon::VIBRATE, "Vibrate", "On taps and alerts", &mut self.state.vibrate);
            }
        });
        kit::group(ui, "On the chart", |ui| {
            if kit::link(ui, icon::STACK, "Structure and zones", "Levels, order blocks, Fibonacci") {
                self.smc_open = true;
                self.settings = None;
            }
            if kit::link(ui, icon::SIGNPOST, "Buy and sell signals", "Marks from closed candles") {
                self.signals_open = true;
                self.settings = None;
            }
        });
    }

    fn appearance_page(&mut self, ui: &mut egui::Ui, pal: Palette) {
        preview(ui, theme::chart(if self.state.dark { 0.0 } else { 1.0 }).with(&self.state.look));
        kit::group(ui, "Theme", |ui| {
            kit::row(ui, icon::MOON, "Mode", "", |ui| {
                kit::seg(ui, &mut self.state.dark, &[(false, "Light"), (true, "Dark")]);
            });
            kit::row(ui, icon::PALETTE, "Colours", theme::FAMILIES[usize::from(self.state.theme) % 4], |ui| {
                // Right to left, so the last is painted first.
                for (k, name) in theme::FAMILIES.iter().enumerate().rev() {
                    let color = theme::family(k as u8, self.state.dark).accent;
                    let on = usize::from(self.state.theme) == k;
                    if dot(ui, color, on, name) {
                        self.state.theme = k as u8;
                        self.state.look.remove("accent");
                    }
                }
            });
            kit::row(ui, icon::EYEDROPPER, "Your own accent", "Any colour", |ui| {
                let now = pal.accent;
                let mut c = [now.r(), now.g(), now.b()];
                if ui.color_edit_button_srgb(&mut c).changed() {
                    self.state.look.insert("accent".into(), c);
                }
                if self.state.look.contains_key("accent") && ui.button(icon::ARROW_COUNTER_CLOCKWISE).on_hover_text("Back to the theme colour").clicked() {
                    self.state.look.remove("accent");
                }
            });
            if kit::link(ui, icon::SLIDERS_HORIZONTAL, "Every colour", "Candles, lines, background") {
                self.colours_open = true;
                self.settings = None;
            }
        });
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
        kit::group(ui, "Motion", |ui| {
            kit::toggle(ui, icon::SPARKLE, "Animations", "Popups slide and fade", &mut self.state.motion);
            kit::toggle(ui, icon::DROP_HALF, "Popup blur", "Frosted glass behind popups", &mut self.state.blur);
        });
    }

    fn layout_page(&mut self, ui: &mut egui::Ui) {
        kit::group(ui, "Show", |ui| {
            kit::toggle(ui, icon::SIDEBAR_SIMPLE, "Watchlist", "", &mut self.state.show_watch);
            kit::toggle(ui, icon::PERCENT, "Change in the watchlist", "The day's move under each price", &mut self.state.watch_change);
            let mut tags = !self.state.hide_tags;
            kit::toggle(ui, icon::TAG, "Indicator names", "On the chart", &mut tags);
            self.state.hide_tags = !tags;
            let mut ticket = !self.state.hide_ticket;
            kit::toggle(ui, icon::ARROWS_DOWN_UP, "Buy and sell buttons", "On the chart", &mut ticket);
            self.state.hide_ticket = !ticket;
            if !cfg!(target_os = "android") {
                kit::toggle(ui, icon::BRIEFCASE, "Positions and history", "", &mut self.trade.prefs.panel);
            }
        });
        kit::group(ui, "Start", |ui| {
            kit::row(ui, icon::HOUSE, "Opens on", "", |ui| {
                kit::seg(ui, &mut self.state.start_home, &[(true, "Home"), (false, "Chart")]);
            });
        });
        kit::group(ui, "Arrange", |ui| {
            ui.label("Drag the dots on a part to move it. It snaps to a side or an edge.");
            if kit::secondary(ui, true, &format!("{}  Put everything back", icon::ARROW_COUNTER_CLOCKWISE)) {
                self.state.docks = Default::default();
            }
        });
    }

    fn trading_page(&mut self, ui: &mut egui::Ui, pal: Palette) {
        if cfg!(target_os = "android") {
            ui.label("Trading is on the Windows app only.");
            return;
        }
        kit::group(ui, "Orders", |ui| {
            kit::row(ui, icon::SCALES, "Default volume", "Lots", |ui| {
                ui.add(egui::DragValue::new(&mut self.trade.prefs.lots).speed(0.01).range(0.001..=10_000.0).max_decimals(3));
            });
            let mut one = self.trade.one_click();
            ui.add_enabled_ui(self.trade.account.is_some(), |ui| {
                if kit::toggle(ui, icon::LIGHTNING, "One-click trading", "No confirmation box", &mut one) {
                    self.trade.want_one_click(one);
                    self.settings = None;
                }
            });
        });
        kit::group(ui, "Local agent", |ui| {
            ui.add_enabled_ui(self.state.agent_control, |ui| {
                kit::toggle(ui, icon::ROBOT, "Agent may trade", "Switch agent control on under Security first", &mut self.trade.prefs.agent_trade);
            });
            kit::row(ui, icon::GAUGE, "Largest agent order", "Lots", |ui| {
                ui.add(egui::DragValue::new(&mut self.trade.prefs.agent_max_lots).speed(0.01).range(0.01..=100.0).max_decimals(2));
            });
            ui.label(RichText::new("With One-click on, the agent's orders go without a confirmation box.").size(12.0));
        });
        ui.label(RichText::new(format!("{}  Trading is risky: you can lose money. Try a demo account first. OpenView gives no financial advice.", icon::WARNING)).color(pal.down).size(12.0));
    }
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
    let (r, res) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let ring = ui.ctx().animate_bool(res.id, on);
    ui.painter().circle_filled(r.center(), 10.0, color);
    ui.painter().circle_stroke(r.center(), 12.0 + ring, egui::Stroke::new(1.5 * ring, ui.visuals().text_color()));
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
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
        let t = motion::presence(ctx, egui::Id::unique("update-t"), self.updates.open);
        let release = match &step {
            Step::Found(r) | Step::Loading(r, _) | Step::Ready(r, _) | Step::Failed(Some(r), _) => r.clone(),
            _ => return,
        };
        if t <= 0.0 {
            return;
        }
        let (mut open, mut get, mut put, mut later) = (true, false, None, false);
        dialog(ctx, "Update ready", "update", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            kit::width(ui, 360.0);
            kit::card(ui, |ui| {
                kit::row(ui, icon::SPARKLE, &format!("Version {}", release.version), &format!("You have {}", env!("CARGO_PKG_VERSION")), |_| ());
                if !release.notes.is_empty() {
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
                _ => get = kit::primary(ui, true, &format!("{}  Update", icon::DOWNLOAD_SIMPLE)),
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
