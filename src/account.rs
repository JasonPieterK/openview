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

/// The fewest characters in a new password. An older, shorter one still signs in.
const NEW_PASSWORD: usize = 10;
/// The terms of use, given at build time. Until then the words in Settings, Legal open.
const TERMS_URL: &str = match option_env!("OPENVIEW_TERMS_URL") {
    Some(v) => v,
    None => "REPLACE_ME_TERMS_URL",
};

pub(super) enum Ask {
    /// Email, password, and the two-step code or nothing.
    SignIn(String, String, String),
    /// Email, password and birth date; the terms box is ticked.
    SignUp(String, String, String),
    /// A sign-in code by mail, then the ticket and the code typed.
    MailCode(String),
    SignInByMail(String, String),
    SignOut,
    SignOutEverywhere,
    /// What the Security page shows.
    Look,
    /// Mail a code that proves this is the owner, before a change.
    Proof,
    /// The change, the mailed code, and the authenticator's.
    Change(Change, String, String),
    /// Which browser sign-ins are on.
    Providers,
    /// Sign in with Google or GitHub.
    Browser(&'static str),
    /// Send a password reset mail and wait for its link.
    Recover(String),
    /// The new one, and the one now unless a reset link was followed.
    NewPassword(String, String),
    /// The first code from the authenticator app.
    Confirm(String),
    /// Switch off two-step sign-in with the authenticator's code.
    Off(String),
    /// The browser came back: its code, our secret, and whether to ask for a new password.
    Code(String, String, bool),
    /// The browser did not come back.
    NoCode(String),
    /// Replace the settings kept in the account with these.
    Wipe(Value),
    /// The settings as they are now, and what the PC can offer a phone.
    Tick(Value, Option<Offer>),
}

/// A change to the account that needs a code from the mail first.
#[derive(Clone, PartialEq)]
pub(super) enum Change {
    Email(String),
    Delete,
    /// Two-step sign-in: with an authenticator app, with codes by mail, and no longer by mail.
    App,
    Mail,
    MailOff,
}

/// Switching two-step sign-in on, for the Security page.
#[derive(Default)]
pub(super) struct TwoStep {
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
    /// A second code is wanted; true when it comes by mail.
    NeedCode(bool),
    Two(TwoStep),
    /// A sign-in code was mailed.
    Ticket(String),
    Overview(cloud::Overview),
    /// The change went through.
    Changed,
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
    /// The server asked for a two-step code; true when it comes by mail.
    need_code: Option<bool>,
    code: String,
    two: TwoStep,
    choose: bool,
    /// The address a sign-in code went to, and its ticket.
    ticket: Option<(String, String)>,
    birth: String,
    terms: bool,
    /// The birth date typed was of somebody under 18: no second guess until the next start.
    young: bool,
    /// None until asked for; empty until the server has said.
    overview: Option<cloud::Overview>,
    /// The change under way, and the codes typed for it.
    change: Option<Change>,
    proof: String,
    current: String,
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
        Account { ask, told, email: None, message: String::new(), wanted: Want::default(), ticked: Instant::now(), providers: None, need_code: None, code: String::new(), two: TwoStep::default(), choose: false, ticket: None, birth: String::new(), terms: false, young: false, overview: None, change: None, proof: String::new(), current: String::new() }
    }
}

impl Account {
    /// What the server says of the account, asked for once.
    fn look(&mut self) -> cloud::Overview {
        if self.overview.is_none() {
            self.overview = Some(cloud::Overview::default());
            let _ = self.ask.send(Ask::Look);
        }
        self.overview.clone().unwrap_or_default()
    }

    /// Start a change: a code goes to the mail of the account.
    fn begin(&mut self, change: Change) {
        self.change = Some(change);
        self.proof.clear();
        self.code.clear();
        self.message = "Sending a code to your mail".into();
        let _ = self.ask.send(Ask::Proof);
    }

    /// What a change asks for, with its button.
    fn change_form(&mut self, ui: &mut egui::Ui) {
        let app = self.look().step == "app";
        let Some(change) = &mut self.change else { return };
        let (what, button) = match change {
            Change::Email(_) => ("Change the address of your account. This signs out every device.", "Change address"),
            Change::Delete => ("Delete your account with its synced settings and drawings. It goes after 30 days; signing in before then keeps it. Files on this device stay.", "Delete account"),
            Change::App => ("Switch on two-step sign-in with an authenticator app.", "Continue"),
            Change::Mail => ("Switch on two-step sign-in with codes by mail.", "Switch on"),
            Change::MailOff => ("Switch off two-step sign-in.", "Switch off"),
        };
        ui.label(what);
        let mut ready = !self.proof.trim().is_empty();
        if let Change::Email(to) = change {
            ui.add(egui::TextEdit::singleline(to).hint_text("New address").desired_width(240.0));
            ready &= to.contains('@');
        }
        ui.add(egui::TextEdit::singleline(&mut self.proof).hint_text("8-digit code from the mail").desired_width(240.0));
        if app {
            ui.add(egui::TextEdit::singleline(&mut self.code).hint_text("Code from your authenticator app").desired_width(240.0));
            ready &= !self.code.trim().is_empty();
        }
        if !self.message.is_empty() {
            ui.label(RichText::new(&self.message).size(12.0));
        }
        let mut stop = false;
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(ready, egui::Button::new(button)).clicked() {
                let change = match change {
                    Change::Email(to) => Change::Email(to.trim().to_string()),
                    other => other.clone(),
                };
                let _ = self.ask.send(Ask::Change(change, self.proof.clone(), self.code.clone()));
            }
            if ui.button("Send another code").clicked() {
                let _ = self.ask.send(Ask::Proof);
            }
            stop = ui.button("Cancel").clicked();
        });
        if stop {
            self.change = None;
            self.proof.clear();
            self.code.clear();
            self.message.clear();
        }
    }
}

/// Open the listener and send the person to the browser or their mail. The wait is apart, so
/// that signing in another way still works meanwhile; the answer comes back as a job.
fn through_browser(again: &Sender<Ask>, minutes: u64, choose: bool, start: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    let (verifier, challenge) = oauth::pkce().ok_or_else(|| openview::errors::SIGN_IN.report("no random numbers"))?;
    let waiting = oauth::listen(oauth::PORT).map_err(|e| openview::errors::SIGN_IN.report(&e))?;
    start(&challenge)?;
    let again = again.clone();
    std::thread::spawn(move || {
        let _ = again.send(match waiting.code_unless(Duration::from_secs(minutes * 60), &STOP_WAITING) {
            Ok(code) => Ask::Code(code, verifier, choose),
            // Another sign-in took its place, so there is nothing to say.
            Err(_) if STOP_WAITING.load(Ordering::Relaxed) => return,
            Err(why) => Ask::NoCode(openview::errors::SIGN_IN.report(&why)),
        });
    });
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
        if matches!(job, Ask::SignIn(..) | Ask::SignInByMail(..) | Ask::SignUp(..) | Ask::Browser(_) | Ask::Recover(_) | Ask::SignOut) {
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
                if why == cloud::NEEDS_CODE || why == cloud::NEEDS_MAIL_CODE {
                    tell(Told::NeedCode(why == cloud::NEEDS_MAIL_CODE));
                }
            }).map(|m| {
                agreed = None;
                stamp.clear();
                tell(Told::Message(m));
            }),
            Ask::SignUp(e, p, birth) => {
                let mut made = false;
                through_browser(&again, 30, false, |challenge| {
                    made = c.sign_up(&e, &p, &birth, challenge)?;
                    Ok(())
                })
                .map(|()| {
                    tell(Told::Message(if made { "Account made" } else { "Check your email and press the link on this device. OpenView signs you in by itself. Opened it elsewhere? Come back and press Sign in." }.into()));
                })
            }
            Ask::MailCode(email) => c.mail_code(&email).map(|ticket| {
                tell(Told::Ticket(ticket));
                tell(Told::Message("If this address has an account, a code is on its way.".into()));
            }),
            Ask::SignInByMail(ticket, code) => c.sign_in_by_mail(&ticket, &code).map(|m| {
                agreed = None;
                stamp.clear();
                tell(Told::Message(m));
            }),
            Ask::Code(code, verifier, choose) => c.exchange(&code, &verifier).map(|m| {
                agreed = None;
                stamp.clear();
                tell(Told::Message(m));
                if choose {
                    tell(Told::Choose);
                }
            }),
            Ask::NoCode(why) => Err(why),
            Ask::SignOutEverywhere => c.sign_out_everywhere().map(|()| {
                agreed = None;
                tell(Told::Message("Signed out on every device".into()));
            }),
            Ask::Look => c.overview().map(|o| {
                tell(Told::Overview(o));
            }),
            Ask::Proof => c.ask_proof().map(|()| {
                tell(Told::Message("We mailed you a code.".into()));
            }),
            Ask::Change(change, proof, code) => (|| {
                let done = match change {
                    Change::Email(to) => match c.change_email(&to, &proof, &code)? {
                        Some(number) => format!("Press the link in the mail to {to} and type this number there: {number}"),
                        None => format!("Press the link in the mail to {to}. Then sign in again with that address."),
                    },
                    Change::Delete => {
                        c.delete_account(&proof, &code)?;
                        agreed = None;
                        "Your account will be deleted in 30 days. Sign in before then to keep it.".to_string()
                    }
                    Change::App => {
                        tell(Told::Two(TwoStep { secret: c.two_step_start(&proof)?, ..TwoStep::default() }));
                        String::new()
                    }
                    Change::Mail => {
                        tell(Told::Two(TwoStep { backup: c.two_step_by_mail(&proof)?, ..TwoStep::default() }));
                        "Two-step sign-in is on".to_string()
                    }
                    Change::MailOff => {
                        c.two_step_off("", &proof)?;
                        "Two-step sign-in is off".to_string()
                    }
                };
                tell(Told::Changed);
                tell(Told::Message(done));
                if c.session.is_some() {
                    tell(Told::Overview(c.overview()?));
                }
                Ok(())
            })(),
            Ask::SignOut => {
                c.sign_out();
                agreed = None;
                tell(Told::Message("Signed out".into()));
                Ok(())
            }
            Ask::Providers => c.providers().map(|(g, h, two)| {
                tell(Told::Providers(g, h, two));
            }),
            Ask::Confirm(code) => (|| {
                let backup = c.two_step_confirm(&code)?;
                tell(Told::Two(TwoStep { backup, ..TwoStep::default() }));
                tell(Told::Message("Two-step sign-in is on".into()));
                tell(Told::Overview(c.overview()?));
                Ok(())
            })(),
            Ask::Off(code) => (|| {
                c.two_step_off(&code, "")?;
                tell(Told::Two(TwoStep::default()));
                tell(Told::Message("Two-step sign-in is off".into()));
                tell(Told::Overview(c.overview()?));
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
                let done = match c.google(oauth::GOOGLE_TOKEN_URL, (oauth::GOOGLE_CLIENT_ID, oauth::GOOGLE_CLIENT_SECRET), &code, &verifier, &nonce) {
                    // No account yet, or a second code is wanted: the server's own pages ask.
                    Err(why) if why == cloud::NEEDS_BROWSER => {
                        return through_browser(&again, 15, false, |challenge| {
                            browse(&c.authorize_url("google", challenge));
                            Ok(())
                        });
                    }
                    done => done?,
                };
                agreed = None;
                stamp.clear();
                tell(Told::Message(done));
                Ok(())
            })(),
            Ask::Browser(provider) => through_browser(&again, 15, false, |challenge| {
                browse(&c.authorize_url(provider, challenge));
                tell(Told::Message("Finish in your browser".into()));
                Ok(())
            }),
            Ask::Recover(email) => through_browser(&again, 30, true, |challenge| {
                c.recover(&email, challenge)?;
                tell(Told::Message("If this address has an account, a link is on its way. Press it on this computer within 30 minutes. OpenView waits.".into()));
                Ok(())
            }),
            Ask::NewPassword(p, current) => c.set_password(&p, &current).map(|m| {
                tell(Told::Changed);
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
                    self.login[1].clear();
                    a.code.clear();
                    a.birth.clear();
                    (a.need_code, a.ticket, a.overview, a.terms) = (None, None, None, false);
                    if w.is_none() {
                        a.two = TwoStep::default();
                        (a.choose, a.change) = (false, None);
                    }
                    a.email = w;
                }
                Told::Message(m) => a.message = m,
                Told::Settings(v) => settings = Some(v),
                Told::Wanted(w) => a.wanted = w,
                Told::Providers(g, h, two) => a.providers = Some((g, h, two)),
                Told::NeedCode(mail) => a.need_code = Some(mail),
                Told::Two(two) => a.two = two,
                Told::Ticket(t) => a.ticket = Some((self.login[0].trim().to_string(), t)),
                Told::Overview(o) => a.overview = Some(o),
                Told::Changed => {
                    (a.change, a.choose) = (None, false);
                    a.proof.clear();
                    a.code.clear();
                    a.current.clear();
                    self.login[1].clear();
                }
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

    /// A password link opens the page where the new one is typed. Signing in itself is done in
    /// Settings, on the Account page.
    pub(super) fn account_window(&mut self, _ctx: &egui::Context) {
        if self.account_open {
            self.account_open = false;
            let choose = self.account.as_ref().is_some_and(|a| a.choose || a.change.is_some());
            self.settings = Some(if choose { crate::app::settings::SECURITY } else { crate::app::settings::ACCOUNT });
        }
    }

    /// Who is signed in, and what the account does.
    pub(super) fn account_body(&mut self, ui: &mut egui::Ui) {
        let email = self.account.as_ref().and_then(|a| a.email.clone());
        // Signing in or out swaps the whole page.
        let turn = motion::Page::start(ui, "account-who", usize::from(email.is_some()));
        let Some(email) = email else {
            // A column of its own width, not fields across the whole box.
            ui.set_max_width(ui.available_width().min(400.0));
            if self.account.is_none() {
                kit::group(ui, "Your account", |ui| ui.label("The demo has no account."));
                turn.end(ui);
                return;
            }
            let pal = theme::blend(if self.state.dark { 0.0 } else { 1.0 }).with(&self.state.look);
            self.sign_in_form(ui, pal);
            turn.end(ui);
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
        turn.end(ui);
    }

    fn account_actions(&mut self, ui: &mut egui::Ui) {
        let Some(a) = &mut self.account else { return };
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("{}  Delete account", icon::TRASH)).on_hover_text("Deletes the account and its data after 30 days").clicked() {
                a.begin(Change::Delete);
                self.account_open = true;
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
        motion::reveal(ui, "account-message", !a.message.is_empty(), |ui| {
            ui.label(RichText::new(&a.message).size(12.0));
        });
    }

    /// Two-step sign-in with an authenticator app or codes by mail.
    pub(super) fn two_step_body(&mut self, ui: &mut egui::Ui) {
        let Some(a) = self.account.as_mut().filter(|a| a.email.is_some()) else {
            ui.label("Sign in first, on the Account page.");
            return;
        };
        let step = a.look().step;
        // Each stage of switching it on or off comes in as the next.
        let changing = matches!(a.change, Some(Change::App | Change::Mail | Change::MailOff));
        let stage = match () {
            () if changing => 4,
            () if !a.two.secret.is_empty() => 1,
            () if !a.two.backup.is_empty() => 2,
            () if !step.is_empty() => 3,
            () => 0,
        };
        let turn = motion::Page::start(ui, "two-step", stage);
        if !a.two.backup.is_empty() {
            ui.label("Keep these backup codes somewhere safe. Each works once in place of a code, and they are not shown again.");
            let mut all = a.two.backup.join("\n");
            ui.add(egui::TextEdit::multiline(&mut all).font(mono(13.0)).desired_rows(10));
            ui.horizontal(|ui| {
                if ui.button(format!("{}  Copy codes", icon::COPY)).clicked() {
                    ui.ctx().copy_text(all);
                }
                if ui.button("I kept them").clicked() {
                    a.two.backup.clear();
                }
            });
        }
        let code_box = |ui: &mut egui::Ui, code: &mut String| ui.add(egui::TextEdit::singleline(code).hint_text("6-digit code").desired_width(120.0));
        if changing {
            a.change_form(ui);
        } else if !a.two.secret.is_empty() {
            ui.label("In your authenticator app, add an account by key and type this one:");
            ui.add(egui::Label::new(RichText::new(&a.two.secret).font(mono(15.0))).selectable(true));
            if ui.button(format!("{}  Copy key", icon::COPY)).clicked() {
                ui.ctx().copy_text(a.two.secret.clone());
            }
            ui.horizontal(|ui| {
                code_box(ui, &mut a.code);
                if ui.add_enabled(a.code.trim().len() >= 6, egui::Button::new("Confirm")).clicked() {
                    let _ = a.ask.send(Ask::Confirm(std::mem::take(&mut a.code)));
                }
            });
        } else if step == "app" {
            ui.label(format!("{}  On. Signing in asks for a code from your authenticator app.", icon::SHIELD_CHECK));
            ui.horizontal(|ui| {
                code_box(ui, &mut a.code);
                if ui.add_enabled(!a.code.is_empty(), egui::Button::new("Switch off")).clicked() {
                    let _ = a.ask.send(Ask::Off(std::mem::take(&mut a.code)));
                }
            });
        } else {
            ui.label(if step == "mail" { "On. Signing in with your password asks for a code from your mail. An authenticator app is safer." } else { "Off. A second code keeps others out, even with your password." });
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("{}  Use an authenticator app", icon::SHIELD_CHECK)).clicked() {
                    a.begin(Change::App);
                }
                let (label, change) = if step == "mail" { ("Switch off", Change::MailOff) } else { ("Use codes by mail", Change::Mail) };
                if ui.button(label).clicked() {
                    a.begin(change);
                }
            });
        }
        turn.end(ui);
    }

    /// The address, every device, and the end of the account.
    pub(super) fn owner_body(&mut self, ui: &mut egui::Ui) {
        let Some(a) = self.account.as_mut().filter(|a| a.email.is_some()) else {
            ui.label("Sign in first, on the Account page.");
            return;
        };
        if matches!(a.change, Some(Change::Email(_) | Change::Delete)) {
            a.change_form(ui);
            return;
        }
        ui.label(a.email.as_deref().unwrap_or_default());
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("{}  Change address", icon::ENVELOPE)).clicked() {
                a.begin(Change::Email(String::new()));
            }
            if ui.button(format!("{}  Sign out everywhere", icon::SIGN_OUT)).on_hover_text("Also on this device. Your settings stay on each").clicked() {
                let _ = a.ask.send(Ask::SignOutEverywhere);
            }
            if ui.button(format!("{}  Delete account", icon::TRASH)).clicked() {
                a.begin(Change::Delete);
            }
        });
    }

    /// The last ten sign-ins.
    pub(super) fn recent_body(&mut self, ui: &mut egui::Ui) {
        let Some(a) = self.account.as_mut().filter(|a| a.email.is_some()) else {
            ui.label("Sign in first, on the Account page.");
            return;
        };
        let recent = a.look().recent;
        if recent.is_empty() {
            ui.label("None yet.");
        }
        for r in &recent {
            let at = chrono::DateTime::from_timestamp(r.at, 0).map(|t| t.with_timezone(&chrono::Local).format("%-d %b %Y, %H:%M").to_string()).unwrap_or_default();
            ui.label(format!("{at}  {}", r.device));
            ui.label(RichText::new(format!("With {} from network {}", r.how, r.place)).size(12.0).color(ui.visuals().weak_text_color()));
        }
        ui.label(RichText::new("Not you? Change the password: that signs out every other device.").size(12.0));
    }

    /// Change the password, or choose one after following a reset link.
    pub(super) fn password_body(&mut self, ui: &mut egui::Ui) {
        let Some(a) = self.account.as_mut().filter(|a| a.email.is_some()) else {
            ui.label("Sign in first, on the Account page.");
            return;
        };
        ui.label(if a.choose { "Type your new password" } else { "Change password" });
        let eye_id = egui::Id::unique("show-password");
        let shown: bool = ui.ctx().data(|d| d.get_temp(eye_id)).unwrap_or(false);
        let ask_current = !a.choose && a.look().password;
        if ask_current {
            ui.add(egui::TextEdit::singleline(&mut a.current).hint_text("Password now").password(!shown).desired_width(200.0));
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.login[1]).hint_text("New password (10 or more)").password(!shown).desired_width(200.0));
            if kit::name(ui.button(if shown { icon::EYE_SLASH } else { icon::EYE }), "Show or hide the password").on_hover_text("Show or hide the password").clicked() {
                ui.ctx().data_mut(|d| d.insert_temp(eye_id, !shown));
            }
            let ready = self.login[1].chars().count() >= NEW_PASSWORD && !(ask_current && a.current.is_empty());
            if ui.add_enabled(ready, egui::Button::new(format!("{}  Save", icon::KEY))).clicked() {
                // Kept in the box until the server takes it, so a refused one can be mended.
                let _ = a.ask.send(Ask::NewPassword(self.login[1].clone(), a.current.clone()));
            }
        });
        motion::reveal(ui, "account-message", !a.message.is_empty() && a.change.is_none(), |ui| {
            ui.label(RichText::new(&a.message).size(12.0));
        });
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
            // Not switched on for this server.
            if !on {
                continue;
            }
            let (body, res) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
            let shade = if res.is_pointer_button_down_on() { 0.14 } else if res.hovered() { 0.06 } else { 0.0 };
            let p = ui.painter().clone();
            p.rect(body, 8.0, fill.lerp_to_gamma(Color32::GRAY, shade), Stroke::NONE, egui::StrokeKind::Inside);
            let text = p.layout_no_wrap(label.to_string(), bold(14.0), ink);
            let left = body.center().x - (text.size().x + 30.0) / 2.0;
            p.image(mark.id(), Rect::from_min_size(pos2(left, body.center().y - 10.0), vec2(20.0, 20.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            p.galley(pos2(left + 30.0, body.center().y - text.size().y / 2.0), text, ink);
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            if res.clicked() {
                let _ = a.ask.send(Ask::Browser(id));
            }
        }
        if google || github {
            ui.vertical_centered(|ui| ui.label(RichText::new("or with email").size(12.0).color(pal.mute)));
        }
        let field = |ui: &mut egui::Ui, text: &mut String, hint: &str, hide: bool| {
            ui.add(egui::TextEdit::singleline(text).hint_text(hint).password(hide).margin(egui::Margin { left: 12, right: 40, top: 10, bottom: 10 }).background_color(pal.panel2).desired_width(f32::INFINITY))
        };
        // A code was mailed: only that is asked for.
        if let Some((email, ticket)) = a.ticket.clone() {
            ui.label(format!("Type the code we mailed to {email}."));
            field(ui, &mut a.code, &format!("{}  Code from the mail", icon::SHIELD_CHECK), false);
            let go = egui::Button::new(RichText::new("Sign in").font(bold(14.0)).color(pal.on)).fill(pal.accent).min_size(vec2(ui.available_width(), 42.0));
            if ui.vertical_centered_justified(|ui| ui.add_enabled(a.code.trim().len() >= 6, go)).inner.clicked() {
                a.message = "Signing in".into();
                let _ = a.ask.send(Ask::SignInByMail(ticket, std::mem::take(&mut a.code)));
            }
            ui.horizontal(|ui| {
                if ui.link("Use my password").clicked() {
                    a.ticket = None;
                    a.code.clear();
                    a.message.clear();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.link("Send another code").clicked() {
                        let _ = a.ask.send(Ask::MailCode(email));
                    }
                });
            });
            motion::reveal(ui, "sign-in-message", !a.message.is_empty(), |ui| {
                ui.label(RichText::new(&a.message).size(12.5));
            });
            return;
        }
        field(ui, &mut self.login[0], &format!("{}  Email", icon::ENVELOPE), false);
        let eye_id = egui::Id::unique("show-password");
        let mut shown: bool = ui.ctx().data(|d| d.get_temp(eye_id)).unwrap_or(false);
        let typed = field(ui, &mut self.login[1], &format!("{}  Password{}", icon::LOCK_SIMPLE, if creating { " (10 or more)" } else { "" }), !shown);
        let eye = Rect::from_center_size(pos2(typed.rect.right() - 20.0, typed.rect.center().y), vec2(34.0, typed.rect.height()));
        let glyph = if shown { icon::EYE_SLASH } else { icon::EYE };
        let tip = if shown { "Hide the password" } else { "Show the password" };
        if kit::name(ui.put(eye, egui::Button::new(RichText::new(glyph).size(17.0).color(pal.mute)).frame(false)), tip).on_hover_text(tip).clicked() {
            shown = !shown;
            ui.ctx().data_mut(|d| d.insert_temp(eye_id, shown));
        }
        let hint = if a.need_code == Some(true) { "8-digit code from your mail" } else { "6-digit code" };
        motion::reveal(ui, "sign-in-code", a.need_code.is_some() && !creating, |ui| field(ui, &mut a.code, &format!("{}  {hint}", icon::SHIELD_CHECK), false));
        if creating {
            field(ui, &mut a.birth, &format!("{}  Birth date: year-month-day", icon::CALENDAR_BLANK), false);
            ui.label(RichText::new("We check that you are 18 or older. The date is not stored.").size(12.0).color(pal.mute));
            ui.horizontal_wrapped(|ui| {
                motion::check(ui, &mut a.terms, "I accept the terms of use");
                if ui.link("Read them").clicked() {
                    if TERMS_URL.starts_with("https://") {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(TERMS_URL));
                    } else {
                        a.message = "They are in Settings, Legal.".into();
                    }
                }
            });
        }
        let mail = self.login[0].contains('@');
        let adult = cloud::adult(&a.birth, chrono::Utc::now().date_naive());
        let ready = mail
            && if creating {
                self.login[1].chars().count() >= NEW_PASSWORD && adult.is_some() && a.terms && !a.young
            } else {
                !self.login[1].is_empty()
            };
        let (email, password) = (self.login[0].trim().to_string(), self.login[1].clone());
        let label = if creating { "Create account" } else { "Sign in" };
        let go = egui::Button::new(RichText::new(label).font(bold(14.0)).color(pal.on)).fill(pal.accent).min_size(vec2(ui.available_width(), 42.0));
        let go = ui.vertical_centered_justified(|ui| ui.add_enabled(ready, go)).inner;
        if go.clicked() {
            if creating && adult == Some(false) {
                a.young = true;
                a.birth.clear();
                a.message = "You must be 18 or older to have an account. OpenView works without one.".into();
            } else if creating {
                a.message = "Creating your account".into();
                let _ = a.ask.send(Ask::SignUp(email.clone(), password, a.birth.clone()));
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
                if !creating && ui.add_enabled(mail, egui::Link::new("Mail me a code")).on_hover_text("Signs you in without the password").clicked() {
                    a.message = "Sending a code".into();
                    a.code.clear();
                    let _ = a.ask.send(Ask::MailCode(email.clone()));
                }
                if ui.add_enabled(mail, egui::Link::new("Forgot password")).on_hover_text("Sends a reset link to the email above").clicked() {
                    a.message = "Sending a reset link".into();
                    let _ = a.ask.send(Ask::Recover(email));
                }
            });
        });
        ui.ctx().data_mut(|d| d.insert_temp(creating_id, creating));
        motion::reveal(ui, "sign-in-message", !a.message.is_empty(), |ui| {
            ui.label(RichText::new(&a.message).size(12.5));
        });
    }
}
