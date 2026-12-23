//! The account window, and the background thread that keeps devices in step.

use super::*;
use openview::cloud::{self, Client};
use openview::oauth;
use openview::feed::Want;
use serde_json::Value;
use std::sync::mpsc::{self, Receiver, Sender};

pub(super) enum Ask {
    SignIn(String, String),
    SignUp(String, String),
    SignOut,
    /// Which browser sign-ins are on.
    Providers,
    /// Sign in with Google or GitHub.
    Browser(&'static str),
    /// Send a password reset mail and wait for its link.
    Recover(String),
    NewPassword(String),
    /// Replace the settings kept in the account with these.
    Wipe(Value),
    /// The settings as they are now, and what the PC can offer a phone.
    Tick(Value, Option<Offer>),
}

pub(super) struct Offer {
    bars: HashMap<Key, Vec<Bar>>,
    quotes: HashMap<Symbol, (f64, f64)>,
}

pub(super) enum Told {
    Who(Option<String>),
    Message(String),
    Settings(Value),
    Wanted(Want),
    Providers(bool, bool),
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
    providers: Option<(bool, bool)>,
    choose: bool,
}

impl Account {
    pub fn start(ctx: egui::Context) -> Account {
        let (ask, jobs) = mpsc::channel();
        let (tx, told) = mpsc::channel();
        std::thread::spawn(move || {
            let web = ctx.clone();
            work(cloud::load(&cloud::session_path()), jobs, move |url| web.open_url(egui::OpenUrl::new_tab(url)), move |t| {
                let ok = tx.send(t).is_ok();
                ctx.request_repaint();
                ok
            })
        });
        Account { ask, told, email: None, message: String::new(), wanted: Want::default(), ticked: Instant::now(), providers: None, choose: false }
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

fn work(mut c: Client, jobs: Receiver<Ask>, browse: impl Fn(&str), tell: impl Fn(Told) -> bool) {
    // What the server and this device last agreed on.
    let mut agreed: Option<Value> = None;
    let mut stamp = String::new();
    let mut checked = Instant::now();
    let mut sent_charts = Vec::new();
    tell(Told::Who(c.session.as_ref().map(|s| s.email.clone())));
    for job in jobs {
        let signed_before = c.session.is_some();
        let result: Result<(), String> = match job {
            Ask::SignIn(e, p) => c.sign_in(&e, &p).map(|m| {
                agreed = None;
                stamp.clear();
                tell(Told::Message(m));
            }),
            Ask::SignUp(e, p) => c.sign_up(&e, &p).map(|m| {
                tell(Told::Message(m));
            }),
            Ask::SignOut => {
                c.sign_out();
                agreed = None;
                tell(Told::Message("Signed out".into()));
                Ok(())
            }
            Ask::Providers => c.providers().map(|(g, h)| {
                tell(Told::Providers(g, h));
            }),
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
                if let Some(o) = offer {
                    tell(Told::Wanted(cloud::serve_phone(&mut c, &o.bars, &o.quotes, &mut sent_charts)?));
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
                Told::Who(w) => a.email = w,
                Told::Message(m) => a.message = m,
                Told::Settings(v) => settings = Some(v),
                Told::Wanted(w) => a.wanted = w,
                Told::Providers(g, h) => a.providers = Some((g, h)),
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
                        quotes: self.quotes.iter().filter(|(s, _)| s.src == Source::Mt5).map(|(s, q)| (s.clone(), *q)).collect(),
                    }
                });
                let _ = a.ask.send(Ask::Tick(cloud::shareable(&self.state), offer));
            }
            ctx.request_repaint_after(Duration::from_secs(3));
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
        let mut open = true;
        dialog(ctx, "Account", "account", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 48.0).min(320.0));
            let Some(a) = &mut self.account else {
                ui.label("The demo has no account.");
                return;
            };
            let choose = a.choose;
            match a.email.clone() {
                Some(email) => {
                    ui.label(format!("{}  Signed in as {email}", icon::USER_CIRCLE));
                    ui.label(RichText::new("Layouts, drawings and settings follow you to your other devices.").size(12.0));
                    if cfg!(not(target_os = "android")) {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.state.phone_relay, "Send prices to my phone");
                            help(ui, "Sign in on the phone with this same account. While its app is open, this PC sends it your MetaTrader prices. Keep OpenView and MetaTrader open here. Crypto reaches the phone without the PC. Orders never go through the account.");
                        });
                    }
                    ui.separator();
                    ui.label(if choose { "Type your new password" } else { "Change password" });
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.login[1]).hint_text("New password (8 or more)").password(true).desired_width(180.0));
                        if ui.add_enabled(self.login[1].len() >= 8, egui::Button::new(format!("{}  Save", icon::KEY))).clicked() {
                            let _ = a.ask.send(Ask::NewPassword(std::mem::take(&mut self.login[1])));
                            a.choose = false;
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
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
                }
                None => {
                    self.wipe_armed = false;
                    ui.horizontal(|ui| {
                        ui.label("Optional. The app works without it.");
                        help(ui, "An account copies your layouts, drawings and settings between your PC and phone. With Send prices to my phone on, the PC also sends gold and forex to your phone.");
                    });
                    if a.providers.is_none() {
                        a.providers = Some((false, false));
                        let _ = a.ask.send(Ask::Providers);
                    }
                    let (google, github) = a.providers.unwrap_or_default();
                    ui.horizontal(|ui| {
                        for (on, id, glyph, name) in [(google, "google", icon::GOOGLE_LOGO, "Google"), (github, "github", icon::GITHUB_LOGO, "GitHub")] {
                            if ui.add_enabled(on, egui::Button::new(format!("{glyph}  Continue with {name}")).min_size(vec2(150.0, 32.0))).on_disabled_hover_text("Not switched on for this app yet").clicked() {
                                let _ = a.ask.send(Ask::Browser(id));
                            }
                        }
                    });
                    ui.add(egui::TextEdit::singleline(&mut self.login[0]).hint_text("Email").desired_width(f32::INFINITY));
                    ui.add(egui::TextEdit::singleline(&mut self.login[1]).hint_text("Password (8 or more)").password(true).desired_width(f32::INFINITY));
                    let mail = self.login[0].contains('@');
                    let ready = mail && self.login[1].len() >= 8;
                    ui.horizontal(|ui| {
                        let (email, password) = (self.login[0].trim().to_string(), self.login[1].clone());
                        if ui.add_enabled(ready, egui::Button::new(format!("{}  Sign in", icon::SIGN_IN))).clicked() {
                            a.message = "Signing in".into();
                            let _ = a.ask.send(Ask::SignIn(email.clone(), password.clone()));
                            self.login[1].clear();
                        }
                        if ui.add_enabled(ready, egui::Button::new(format!("{}  Create account", icon::USER_PLUS))).on_hover_text("You get an email to confirm the address").clicked() {
                            a.message = "Creating".into();
                            let _ = a.ask.send(Ask::SignUp(email.clone(), password));
                        }
                        if ui.add_enabled(mail, egui::Button::new("Forgot password")).on_hover_text("Sends a reset link to this email").clicked() {
                            a.message = "Sending".into();
                            let _ = a.ask.send(Ask::Recover(email));
                        }
                    });
                }
            }
            if !a.message.is_empty() {
                ui.label(RichText::new(&a.message).size(12.0));
            }
        });
        self.account_open &= open;
    }
}
