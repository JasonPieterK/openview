//! The account window, and the background thread that keeps devices in step.

use super::*;
use crate::theme::mono;
use openview::cloud::{self, Client};
use openview::oauth;
use openview::feed::Want;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

/// Set to end the wait for a confirmation mail, so another sign-in can listen.
static STOP_WAITING: AtomicBool = AtomicBool::new(false);

pub(super) enum Ask {
    /// Email, password, and the two-step code or nothing.
    SignIn(String, String, String),
    SignUp(String, String),
    SignOut,
    /// Which browser sign-ins are on.
    Providers,
    /// Sign in with Google or GitHub.
    Browser(&'static str),
    /// Send a password reset mail and wait for its link.
    Recover(String),
    NewPassword(String),
    TwoStep(Step),
    /// The sign-up mail's link was opened: its code and our secret.
    Code(String, String),
    /// Replace the settings kept in the account with these.
    Wipe(Value),
    /// The settings as they are now, and what the PC can offer a phone.
    Tick(Value, Option<Offer>),
}

pub(super) enum Step {
    Look,
    Start,
    Confirm(String),
    Off(String),
}

/// Where two-step sign-in stands, for the Security page.
#[derive(Default)]
pub(super) struct TwoStep {
    /// None until the server has said.
    on: Option<bool>,
    secret: String,
    backup: Vec<String>,
}

pub(super) struct Offer {
    bars: HashMap<Key, Vec<Bar>>,
    quotes: HashMap<Symbol, (f64, f64)>,
    pub pc: Option<cloud::PcAccount>,
}

pub(super) enum Told {
    Who(Option<String>),
    Message(String),
    Settings(Value),
    Wanted(Want),
    Providers(bool, bool, bool),
    NeedCode,
    Two(TwoStep),
    /// A reset link was followed: ask for the new password.
    Choose,
}

pub(super) struct Account {
    ask: Sender<Ask>,
    told: Receiver<Told>,
    pub email: Option<String>,
    pub message: String,
    pub wanted: Want,
    ticked: Instant,
    /// (Google, GitHub), once the server has said.
    providers: Option<(bool, bool, bool)>,
    /// The server asked for a two-step code.
    need_code: bool,
    code: String,
    two: TwoStep,
    choose: bool,
}

impl Account {
    pub fn start(ctx: egui::Context) -> Account {
        let (ask, jobs) = mpsc::channel();
        let (tx, told) = mpsc::channel();
        let again = ask.clone();
        std::thread::spawn(move || {
            let web = ctx.clone();
            work(cloud::load(&cloud::session_path()), jobs, again, move |url| web.open_url(egui::OpenUrl::new_tab(url)), move |t| {
                let ok = tx.send(t).is_ok();
                ctx.request_repaint();
                ok
            })
        });
        Account { ask, told, email: None, message: String::new(), wanted: Want::default(), ticked: Instant::now(), providers: None, need_code: false, code: String::new(), two: TwoStep::default(), choose: false }
    }
}

/// Open the listener, send the person to the browser, and trade the code that comes back.
fn through_browser(c: &mut Client, tell: &impl Fn(Told) -> bool, minutes: u64, start: impl FnOnce(&Client, &str) -> Result<(), String>) -> Result<(), String> {
    let (verifier, challenge) = oauth::pkce().ok_or_else(|| openview::errors::SIGN_IN.report("no random numbers"))?;
    let waiting = oauth::listen(oauth::PORT).map_err(|e| openview::errors::SIGN_IN.report(&e))?;
    start(c, &challenge)?;
    let code = waiting.code(Duration::from_secs(minutes * 60)).map_err(|e| openview::errors::SIGN_IN.report(&e))?;
    let done = c.exchange(&code, &verifier)?;
    tell(Told::Message(done));
    Ok(())
}

fn work(mut c: Client, jobs: Receiver<Ask>, again: Sender<Ask>, browse: impl Fn(&str), tell: impl Fn(Told) -> bool) {
    // What the server and this device last agreed on.
    let mut agreed: Option<Value> = None;
    let mut stamp = String::new();
    let mut checked = Instant::now();
    let mut sent_charts = Vec::new();
    let mut sent_pc = false;
    let mut sent_login = 0;
    tell(Told::Who(c.session.as_ref().map(|s| s.email.clone())));
    for job in jobs {
        let signed_before = c.session.is_some();
        if matches!(job, Ask::SignIn(..) | Ask::SignUp(..) | Ask::Browser(_) | Ask::Recover(_) | Ask::SignOut) {
            STOP_WAITING.store(true, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(250));
            STOP_WAITING.store(false, Ordering::Relaxed);
        }
        // A phone first asks Android itself, so that Google's own sheet appears. Where that
        // cannot work (older Android, no Google client for this app yet, or it was closed),
        // the browser sign-in below runs as before.
        #[cfg(target_os = "android")]
        if matches!(job, Ask::Browser("google")) {
            let native = oauth::pkce().zip(c.google_client_id()).and_then(|((nonce, _), client)| {
                let token = crate::android::google_id_token(&client, &oauth::fingerprint(&nonce)).ok()?;
                c.id_token(&token, &nonce).ok()
            });
            if let Some(done) = native {
                agreed = None;
                stamp.clear();
                tell(Told::Message(done));
                if !tell(Told::Who(c.session.as_ref().map(|s| s.email.clone()))) {
                    return;
                }
                continue;
            }
        }
        let result: Result<(), String> = match job {
            Ask::SignIn(e, p, code) => c.sign_in(&e, &p, &code).inspect_err(|why| {
                if why == cloud::NEEDS_CODE {
                    tell(Told::NeedCode);
                }
            }).map(|m| {
                agreed = None;
                stamp.clear();
                tell(Told::Message(m));
            }),
            Ask::SignUp(e, p) => (|| {
                let (verifier, challenge) = oauth::pkce().ok_or_else(|| openview::errors::SIGN_IN.report("no random numbers"))?;
                let waiting = oauth::listen(oauth::PORT).map_err(|e| openview::errors::SIGN_IN.report(&e))?;
                if c.sign_up(&e, &p, &challenge)? {
                    tell(Told::Message("Account made".into()));
                    return Ok(());
                }
                tell(Told::Message("Check your email and press the link on this device. OpenView signs you in by itself. Opened it elsewhere? Come back and press Sign in.".into()));
                let again = again.clone();
                // Waiting apart, so that signing in by password still works meanwhile.
                std::thread::spawn(move || {
                    if let Ok(code) = waiting.code_unless(Duration::from_secs(30 * 60), &STOP_WAITING) {
                        let _ = again.send(Ask::Code(code, verifier));
                    }
                });
                Ok(())
            })(),
            Ask::Code(code, verifier) => c.exchange(&code, &verifier).map(|m| {
                agreed = None;
                stamp.clear();
                tell(Told::Message(m));
            }),
            Ask::SignOut => {
                c.sign_out();
                agreed = None;
                tell(Told::Message("Signed out".into()));
                Ok(())
            }
            Ask::Providers => c.providers().map(|(g, h, two)| {
                tell(Told::Providers(g, h, two));
            }),
            Ask::TwoStep(step) => (|| {
                let two = match step {
                    Step::Look => TwoStep { on: Some(c.two_step_on()?), ..TwoStep::default() },
                    Step::Start => TwoStep { on: Some(false), secret: c.two_step_start()?, ..TwoStep::default() },
                    Step::Confirm(code) => {
                        let backup = c.two_step_confirm(&code)?;
                        tell(Told::Message("Two-step sign-in is on".into()));
                        TwoStep { on: Some(true), backup, ..TwoStep::default() }
                    }
                    Step::Off(code) => {
                        c.two_step_off(&code)?;
                        tell(Told::Message("Two-step sign-in is off".into()));
                        TwoStep { on: Some(false), ..TwoStep::default() }
                    }
                };
                tell(Told::Two(two));
                Ok(())
            })(),
            Ask::Browser("google") if oauth::google_direct() => (|| {
                let none = || openview::errors::SIGN_IN.report("no random numbers");
                let (verifier, challenge) = oauth::pkce().ok_or_else(none)?;
                let (nonce, _) = oauth::pkce().ok_or_else(none)?;
                let waiting = oauth::listen(oauth::PORT).map_err(|e| openview::errors::SIGN_IN.report(&e))?;
                browse(&oauth::google_url(oauth::GOOGLE_CLIENT_ID, &challenge, &nonce));
                tell(Told::Message("Finish in your browser".into()));
                let code = waiting.code(Duration::from_secs(180)).map_err(|e| openview::errors::SIGN_IN.report(&e))?;
                let done = c.google(oauth::GOOGLE_TOKEN_URL, (oauth::GOOGLE_CLIENT_ID, oauth::GOOGLE_CLIENT_SECRET), &code, &verifier, &nonce)?;
                agreed = None;
                stamp.clear();
                tell(Told::Message(done));
                Ok(())
            })(),
            Ask::Browser(provider) => through_browser(&mut c, &tell, 3, |c, challenge| {
                browse(&c.authorize_url(provider, challenge));
                tell(Told::Message("Finish in your browser".into()));
                Ok(())
            })
            .map(|()| {
                agreed = None;
                stamp.clear();
            }),
            Ask::Recover(email) => through_browser(&mut c, &tell, 10, |c, challenge| {
                c.recover(&email, challenge)?;
                tell(Told::Message("Press the link in the mail, on this computer, within 10 minutes. OpenView waits.".into()));
                Ok(())
            })
            .map(|()| {
                agreed = None;
                stamp.clear();
                tell(Told::Choose);
            }),
            Ask::NewPassword(p) => c.set_password(&p).map(|m| {
                tell(Told::Message(m));
            }),
            Ask::Wipe(data) => c.push(&data).map(|at| {
                stamp = at;
                agreed = Some(data);
                tell(Told::Message("Account settings reset".into()));
            }),
            Ask::Tick(now, offer) => (|| {
                if c.session.is_none() {
                    return Ok(());
                }
                // First tick after signing in: the account wins; an empty account takes this device's.
                if agreed.is_none() {
                    match c.pull()? {
                        Some((data, at)) => {
                            stamp = at;
                            agreed = Some(data.clone());
                            tell(Told::Settings(data));
                        }
                        None => {
                            stamp = c.push(&now)?;
                            agreed = Some(now.clone());
                        }
                    }
                } else if agreed.as_ref() != Some(&now) {
                    stamp = c.push(&now)?;
                    agreed = Some(now);
                } else if checked.elapsed() > Duration::from_secs(30) {
                    checked = Instant::now();
                    if c.changed_at()?.is_some_and(|at| at != stamp) {
                        if let Some((data, at)) = c.pull()? {
                            stamp = at;
                            agreed = Some(data.clone());
                            tell(Told::Settings(data));
                        }
                    }
                }
                let has = offer.as_ref().is_some_and(|o| o.pc.is_some());
                // Switched off since: what went up is written over, not left behind.
                if sent_pc && !has {
                    cloud::forget_phone(&mut c)?;
                    sent_pc = false;
                }
                if let Some(o) = offer {
                    let login = o.pc.as_ref().map_or(0, |p| p.login);
                    if std::mem::replace(&mut sent_login, login) != login {
                        sent_charts.clear();
                    }
                    tell(Told::Wanted(cloud::serve_phone(&mut c, &o.bars, &o.quotes, &mut sent_charts, o.pc.as_ref())?));
                    sent_pc |= has;
                }
                Ok(())
            })(),
        };
        if let Err(e) = result {
            tell(Told::Message(e));
        }
        if signed_before != c.session.is_some() {
            tell(Told::Who(c.session.as_ref().map(|s| s.email.clone())));
        }
    }
}

impl App {
    pub(super) fn sync(&mut self, ctx: &egui::Context) {
        let Some(a) = &mut self.account else { return };
        let mut settings = None;
        for t in a.told.try_iter() {
            match t {
                Told::Who(w) => {
                    if w.is_some() {
                        self.login[1].clear();
                        a.need_code = false;
                    } else {
                        a.two = TwoStep::default();
                    }
                    a.email = w;
                }
                Told::Message(m) => a.message = m,
                Told::Settings(v) => settings = Some(v),
                Told::Wanted(w) => a.wanted = w,
                Told::Providers(g, h, two) => a.providers = Some((g, h, two)),
                Told::NeedCode => a.need_code = true,
                Told::Two(two) => a.two = two,
                Told::Choose => {
                    a.choose = true;
                    self.account_open = true;
                }
            }
        }
        if a.email.is_some() {
            if a.ticked.elapsed() >= Duration::from_secs(3) && settings.is_none() {
                a.ticked = Instant::now();
                let offer = (cfg!(not(target_os = "android")) && self.state.phone_relay).then(|| {
                    // Only MetaTrader data ever goes up.
                    Offer {
                        bars: self.bars.iter().filter(|(k, _)| k.0.src == Source::Mt5 && a.wanted.charts.contains(k)).map(|(k, v)| (k.clone(), v.clone())).collect(),
                        quotes: self.quotes.iter().filter(|(s, _)| s.src == Source::Mt5 && self.trade.specs.get(&s.name).is_none_or(|x| x.live != Some(false))).map(|(s, q)| (s.clone(), *q)).collect(),
                        pc: (self.state.phone_account || self.state.phone_switch).then(|| cloud::PcAccount {
                            account: self.trade.account.clone().filter(|_| self.state.phone_account),
                            positions: if self.state.phone_account { self.trade.positions.clone() } else { Vec::new() },
                            login: self.trade.account.as_ref().filter(|_| self.state.phone_switch).map_or(0, |a| a.login),
                            accounts: if self.state.phone_switch { super::accounts::shown(&self.trade.prefs.accounts, self.trade.account.as_ref().map_or(0, |a| a.login)).map(|k| (k.login, k.server.clone())).collect() } else { Vec::new() },
                            names: if self.state.phone_switch { super::accounts::shown(&self.trade.prefs.accounts, self.trade.account.as_ref().map_or(0, |a| a.login)).map(|k| k.name.clone()).collect() } else { Vec::new() },
                            switched: self.switching.answer.clone(),
                        }),
                    }
                });
                let _ = a.ask.send(Ask::Tick(cloud::shareable(&self.state), offer));
            }
            ctx.request_repaint_after(Duration::from_secs(3));
            // A change of account the phone asked for.
            if let Some((id, login)) = a.wanted.switch.filter(|s| self.state.phone_relay && self.state.phone_switch && s.0 != self.switching.asked) {
                self.switching.asked = id;
                self.switching.phone = Some(id);
                let server = self.trade.prefs.accounts.iter().find(|k| k.login == login).map(|k| k.server.clone());
                let done = match server {
                    Some(server) => self.switch_account(login, &server),
                    None => Err("This PC has not been on that account."),
                };
                if let Err(why) = done {
                    self.switching.phone = None;
                    self.switching.answer = Some((id, false, why.to_string()));
                }
            }
        } else {
            a.wanted = Want::default();
        }
        if let Some(next) = settings.and_then(|v| cloud::merged(&self.state, &v)) {
            self.state = next;
            self.active = self.active.min(self.state.layout.count - 1);
            self.views.iter_mut().for_each(|v| v.dirty = true);
        }
    }

    pub(super) fn account_window(&mut self, ctx: &egui::Context) {
        let t = motion::presence(ctx, egui::Id::unique("account-t"), self.account_open);
        if t <= 0.0 {
            return;
        }
        // Signed out, this is a full page; signed in, a page of the settings.
        if self.account.as_ref().is_some_and(|a| a.email.is_none()) {
            self.sign_in_page(ctx, t);
        } else if self.account_open {
            self.account_open = false;
            let choose = self.account.as_ref().is_some_and(|a| a.choose);
            self.settings = Some(if choose { crate::app::settings::SECURITY } else { crate::app::settings::ACCOUNT });
        }
    }

    /// Who is signed in, and what the account does.
    pub(super) fn account_body(&mut self, ui: &mut egui::Ui) {
        let email = self.account.as_ref().and_then(|a| a.email.clone());
        let Some(email) = email else {
            // One group: two thirds of the box, not one long line.
            ui.set_max_width(ui.available_width().min(520.0));
            kit::group(ui, "Your account", |ui| {
                if self.account.is_none() {
                    ui.label("The demo has no account.");
                    return;
                }
                ui.label("Sign in to keep layouts, drawings and settings on all your devices.");
                if ui.button(format!("{}  Sign in or create an account", icon::USER_CIRCLE)).clicked() {
                    self.account_open = true;
                }
            });
            return;
        };
        super::settings::two(ui, |ui, side| {
            if side == 0 {
                kit::group(ui, "Your account", |ui| {
                    ui.label(format!("{}  Signed in as {email}", icon::USER_CIRCLE));
                    ui.label(RichText::new("Layouts, drawings and settings follow you to your other devices.").size(12.0));
                    if cfg!(not(target_os = "android")) {
                        let help_text = "Sign in on the phone with this same account. While its app is open, this PC sends it your MetaTrader prices. Keep OpenView and MetaTrader open here. Crypto reaches the phone without the PC. Orders never go through the account. Money, trades and account numbers go up only if you switch on the two rows below. A password never does.";
                        kit::toggle(ui, icon::DEVICE_MOBILE, "Send prices to my phone", "Gold and forex, while this PC is on", &mut self.state.phone_relay);
                        if self.state.phone_relay {
                            kit::toggle(ui, icon::WALLET, "Send my money and trades", "Balance, profit and open positions", &mut self.state.phone_account);
                            ui.add_enabled_ui(!self.trade.held, |ui| kit::toggle(ui, icon::ARROWS_LEFT_RIGHT, "Phone can switch account", "Between accounts this PC has been on", &mut self.state.phone_switch));
                        }
                        // Under the row: the row takes the whole width.
                        ui.horizontal(|ui| {
                            help(ui, help_text);
                            ui.label(RichText::new("How the phone gets prices").size(12.0));
                        });
                    }
                });
            } else {
                kit::group(ui, "Manage", |ui| self.account_actions(ui));
            }
        });
    }

    fn account_actions(&mut self, ui: &mut egui::Ui) {
        let Some(a) = &mut self.account else { return };
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("{}  Delete account", icon::TRASH)).on_hover_text("Opens a mail that asks us to delete the account and its data").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab("mailto:support@360framed.com?subject=Delete%20my%20OpenView%20account"));
            }
            if ui.button(format!("{}  Sign out", icon::SIGN_OUT)).on_hover_text("Your settings stay on this device").clicked() {
                let _ = a.ask.send(Ask::SignOut);
            }
            let label = if self.wipe_armed { "Press again to reset" } else { "Reset account" };
            if ui.button(RichText::new(format!("{}  {label}", icon::ARROW_COUNTER_CLOCKWISE)).color(if self.wipe_armed { Color32::from_rgb(242, 54, 69) } else { ui.visuals().text_color() }))
                .on_hover_text("Puts layouts, drawings and settings back to new, here and on your other devices. It cannot be undone.")
                .clicked()
            {
                if self.wipe_armed {
                    let fresh = State { agent_control: self.state.agent_control, phone_relay: self.state.phone_relay, ..State::default() };
                    let _ = a.ask.send(Ask::Wipe(cloud::shareable(&fresh)));
                    self.state = fresh;
                    self.active = 0;
                    self.views.iter_mut().for_each(View::reset);
                }
                self.wipe_armed = !self.wipe_armed;
            }
        });
        if !a.message.is_empty() {
            ui.label(RichText::new(&a.message).size(12.0));
        }
    }

    /// Two-step sign-in with an authenticator app, where the server has it.
    pub(super) fn two_step_body(&mut self, ui: &mut egui::Ui) {
        let Some(a) = self.account.as_mut().filter(|a| a.email.is_some()) else {
            ui.label("Sign in first, on the Account page.");
            return;
        };
        match a.providers {
            None => {
                a.providers = Some((false, false, false));
                let _ = a.ask.send(Ask::Providers);
                return;
            }
            Some((_, _, false)) => {
                ui.label("Arrives when accounts move to your own server.");
                return;
            }
            _ => {}
        }
        let Some(on) = a.two.on else {
            a.two.on = Some(false);
            let _ = a.ask.send(Ask::TwoStep(Step::Look));
            return;
        };
        if !a.two.backup.is_empty() {
            ui.label("Keep these backup codes somewhere safe. Each works once, and they are not shown again.");
            let mut all = a.two.backup.join("\n");
            ui.add(egui::TextEdit::multiline(&mut all).font(mono(13.0)).desired_rows(8));
        }
        let code_box = |ui: &mut egui::Ui, code: &mut String| ui.add(egui::TextEdit::singleline(code).hint_text("6-digit code").desired_width(120.0));
        if on {
            ui.label(format!("{}  On. Signing in asks for a code from your authenticator app.", icon::SHIELD_CHECK));
            ui.horizontal(|ui| {
                code_box(ui, &mut a.code);
                if ui.add_enabled(!a.code.is_empty(), egui::Button::new("Switch off")).clicked() {
                    let _ = a.ask.send(Ask::TwoStep(Step::Off(std::mem::take(&mut a.code))));
                }
            });
        } else if a.two.secret.is_empty() {
            ui.label("Off. A code from an authenticator app keeps others out, even with your password.");
            if ui.button(format!("{}  Switch on", icon::SHIELD_CHECK)).clicked() {
                let _ = a.ask.send(Ask::TwoStep(Step::Start));
            }
        } else {
            ui.label("In your authenticator app, add an account by key and type this one:");
            ui.add(egui::Label::new(RichText::new(&a.two.secret).font(mono(15.0))).selectable(true));
            if ui.button(format!("{}  Copy key", icon::COPY)).clicked() {
                ui.ctx().copy_text(a.two.secret.clone());
            }
            ui.horizontal(|ui| {
                code_box(ui, &mut a.code);
                if ui.add_enabled(a.code.len() >= 6, egui::Button::new("Confirm")).clicked() {
                    let _ = a.ask.send(Ask::TwoStep(Step::Confirm(std::mem::take(&mut a.code))));
                }
            });
        }
    }

    /// Change the password, or choose one after following a reset link.
    pub(super) fn password_body(&mut self, ui: &mut egui::Ui) {
        let Some(a) = self.account.as_mut().filter(|a| a.email.is_some()) else {
            ui.label("Sign in first, on the Account page.");
            return;
        };
        ui.label(if a.choose { "Type your new password" } else { "Change password" });
        ui.horizontal_wrapped(|ui| {
            let eye_id = egui::Id::unique("show-password");
            let shown: bool = ui.ctx().data(|d| d.get_temp(eye_id)).unwrap_or(false);
            ui.add(egui::TextEdit::singleline(&mut self.login[1]).hint_text("New password (8 or more)").password(!shown).desired_width(200.0));
            if kit::name(ui.button(if shown { icon::EYE_SLASH } else { icon::EYE }), "Show or hide the password").on_hover_text("Show or hide the password").clicked() {
                ui.ctx().data_mut(|d| d.insert_temp(eye_id, !shown));
            }
            if ui.add_enabled(self.login[1].len() >= 8, egui::Button::new(format!("{}  Save", icon::KEY))).clicked() {
                let _ = a.ask.send(Ask::NewPassword(std::mem::take(&mut self.login[1])));
                a.choose = false;
            }
        });
        if !a.message.is_empty() {
            ui.label(RichText::new(&a.message).size(12.0));
        }
    }

    fn sign_in_page(&mut self, ctx: &egui::Context, t: f32) {
        let pal = theme::blend(if self.state.dark { 0.0 } else { 1.0 }).with(&self.state.look);
        let screen = ctx.content_rect();
        let mut close = false;
        egui::Area::new(egui::Id::unique("sign-in-page")).order(egui::Order::Foreground).fixed_pos(screen.min).fade_in(false).show(ctx, |ui| {
            ui.set_opacity(t);
            // The page's colour runs under the system's bars; its content does not.
            let mut behind = ui.painter().clone();
            behind.set_clip_rect(ui.ctx().viewport_rect());
            behind.rect_filled(ui.ctx().viewport_rect(), 0.0, pal.bg);
            ui.interact(screen, ui.scope_id().with("shield"), Sense::click_and_drag());
            let back = Rect::from_min_size(screen.min + vec2(16.0, 16.0), vec2(90.0, if kit::phone(ctx) { 44.0 } else { 30.0 }));
            close = ui.put(back, egui::Button::new(format!("{}  Back", icon::ARROW_LEFT))).clicked();
            let wide = (screen.width() - 32.0).min(400.0);
            let column = Rect::from_min_size(pos2(screen.center().x - wide / 2.0, screen.top() + (screen.height() * 0.08).max(48.0)), vec2(wide, screen.height()));
            let column = column.translate(vec2(0.0, 16.0 * (1.0 - t)));
            ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.sign_in_form(ui, pal));
            });
        });
        self.account_open &= !close;
    }

    fn sign_in_form(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let logo = |ui: &egui::Ui, key: &'static str, bytes: &[u8], side: usize| {
            let id = egui::Id::unique(("brand", key));
            ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
                let image = egui::ColorImage::from_rgba_unmultiplied([side, side], bytes);
                let t = ui.ctx().load_texture(key, image, egui::TextureOptions::LINEAR);
                ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
                t
            })
        };
        let app = logo(ui, "app", include_bytes!("../assets/brand/app.rgba"), 144);
        let google_mark = logo(ui, "google", include_bytes!("../assets/brand/google.rgba"), 40);
        let github_mark = logo(ui, "github", include_bytes!("../assets/brand/github.rgba"), 40);
        let Some(a) = &mut self.account else { return };
        let creating_id = egui::Id::unique("sign-up-mode");
        let mut creating: bool = ui.ctx().data(|d| d.get_temp(creating_id)).unwrap_or(false);
        if a.providers.is_none() {
            a.providers = Some((false, false, false));
            let _ = a.ask.send(Ask::Providers);
        }
        let (google, github, _) = a.providers.unwrap_or_default();
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.vertical_centered(|ui| {
            ui.add(egui::Image::new((app.id(), vec2(72.0, 72.0))));
            ui.label(RichText::new(if creating { "Create your OpenView account" } else { "Sign in to OpenView" }).font(bold(22.0)));
            ui.label(RichText::new("Optional. Keeps your layouts, drawings and settings on all your devices.").size(12.5).color(pal.mute));
        });
        ui.add_space(8.0);
        // Each company's own colours and mark, as their brand rules ask.
        for (on, id, mark, label, fill, ink) in [
            (google, "google", &google_mark, "Continue with Google", Color32::WHITE, Color32::from_rgb(31, 31, 31)),
            (github, "github", &github_mark, "Continue with GitHub", Color32::from_rgb(36, 41, 47), Color32::WHITE),
        ] {
            let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), if on { Sense::click() } else { Sense::hover() });
            let down = res.is_pointer_button_down_on() && on;
            let body = rect;
            let shade = if down { 0.14 } else if res.hovered() && on { 0.06 } else { 0.0 };
            let mut p = ui.painter().clone();
            if !on {
                p.multiply_opacity(0.45);
            }
            p.rect(body, 8.0, fill.lerp_to_gamma(Color32::GRAY, shade), Stroke::NONE, egui::StrokeKind::Inside);
            let text = p.layout_no_wrap(label.to_string(), bold(14.0), ink);
            let left = body.center().x - (text.size().x + 30.0) / 2.0;
            p.image(mark.id(), Rect::from_min_size(pos2(left, body.center().y - 10.0), vec2(20.0, 20.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            p.galley(pos2(left + 30.0, body.center().y - text.size().y / 2.0), text, ink);
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, label));
            if res.on_disabled_hover_text("Not switched on for this app yet").clicked() && on {
                let _ = a.ask.send(Ask::Browser(id));
            }
        }
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("By continuing you accept the terms and privacy policy, in Settings, Legal.").size(12.0).color(pal.mute));
            ui.label(RichText::new("or with email").size(12.0).color(pal.mute));
        });
        let field = |ui: &mut egui::Ui, text: &mut String, hint: &str, hide: bool| {
            ui.add(egui::TextEdit::singleline(text).hint_text(hint).password(hide).margin(egui::Margin { left: 12, right: 40, top: 10, bottom: 10 }).background_color(pal.panel2).desired_width(f32::INFINITY))
        };
        field(ui, &mut self.login[0], &format!("{}  Email", icon::ENVELOPE), false);
        let eye_id = egui::Id::unique("show-password");
        let mut shown: bool = ui.ctx().data(|d| d.get_temp(eye_id)).unwrap_or(false);
        let typed = field(ui, &mut self.login[1], &format!("{}  Password (8 or more)", icon::LOCK_SIMPLE), !shown);
        let eye = Rect::from_center_size(pos2(typed.rect.right() - 20.0, typed.rect.center().y), vec2(34.0, typed.rect.height()));
        let glyph = if shown { icon::EYE_SLASH } else { icon::EYE };
        let tip = if shown { "Hide the password" } else { "Show the password" };
        if kit::name(ui.put(eye, egui::Button::new(RichText::new(glyph).size(17.0).color(pal.mute)).frame(false)), tip).on_hover_text(tip).clicked() {
            shown = !shown;
            ui.ctx().data_mut(|d| d.insert_temp(eye_id, shown));
        }
        motion::reveal(ui, "sign-in-code", a.need_code, |ui| field(ui, &mut a.code, &format!("{}  6-digit code", icon::SHIELD_CHECK), false));
        let mail = self.login[0].contains('@');
        let ready = mail && self.login[1].len() >= 8;
        let (email, password) = (self.login[0].trim().to_string(), self.login[1].clone());
        let label = if creating { "Create account" } else { "Sign in" };
        let go = egui::Button::new(RichText::new(label).font(bold(14.0)).color(pal.on)).fill(pal.accent).min_size(vec2(ui.available_width(), 42.0));
        let go = ui.vertical_centered_justified(|ui| ui.add_enabled(ready, go)).inner;
        if go.clicked() {
            if creating {
                a.message = "Creating your account".into();
                let _ = a.ask.send(Ask::SignUp(email.clone(), password));
            } else {
                a.message = "Signing in".into();
                let _ = a.ask.send(Ask::SignIn(email.clone(), password, std::mem::take(&mut a.code)));
            }
        }
        ui.horizontal(|ui| {
            if ui.link(if creating { format!("{}  I already have an account", icon::SIGN_IN) } else { format!("{}  Create an account", icon::USER_PLUS) }).clicked() {
                creating = !creating;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(mail, egui::Link::new("Forgot password")).on_hover_text("Sends a reset link to the email above").clicked() {
                    a.message = "Sending a reset link".into();
                    let _ = a.ask.send(Ask::Recover(email));
                }
            });
        });
        ui.ctx().data_mut(|d| d.insert_temp(creating_id, creating));
        if !a.message.is_empty() {
            ui.label(RichText::new(&a.message).size(12.5));
        }
    }
}
