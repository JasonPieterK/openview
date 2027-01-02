//! Optional account: settings follow you between devices, and the PC can pass gold and
//! forex to your phone from anywhere. Only the public key is here; row level security
//! on the server limits every account to its own rows.

use crate::core::{Bar, Source, Symbol};
use crate::errors;
use crate::feed::{Event, Key, Want};
use crate::mt5::{Account, Position};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// The account server: the PHP one in `server/`. Build with OPENVIEW_SERVER set to use
/// another that answers the same requests.
pub const URL: &str = match option_env!("OPENVIEW_SERVER") {
    Some(v) => v,
    None => "https://openview.360framed.com/openview-api",
};
/// What `sign_in` answers when the account wants its two-step code as well.
pub const NEEDS_CODE: &str = "Type the 6-digit code from your authenticator app.";
/// The same where the account gets its two-step codes by mail; one is on its way.
pub const NEEDS_MAIL_CODE: &str = "Type the 8-digit code we mailed you.";
/// A Google sign-in without an account yet: age and terms are asked in the browser.
pub const NEEDS_BROWSER: &str = "Finish in your browser";
pub const KEY: &str = "sb_publishable_43fyx3NwQY2x6k-JiQIfqg_N7nd6ee4";

/// Settings that belong to one device and never travel.
const LOCAL: [&str; 7] = ["replay", "agent_control", "phone_relay", "phone_account", "phone_switch", "tiles", "saved_tiles"];

#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    pub email: String,
    pub access: String,
    pub refresh: String,
}

/// One line of the sign-in history.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SignIn {
    /// Seconds since 1970.
    pub at: i64,
    pub how: String,
    pub device: String,
    pub place: String,
}

/// What the Security page shows of the account.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Overview {
    pub email: String,
    /// Whether it has a password, or only Google or GitHub.
    pub password: bool,
    /// Two-step sign-in: "app", "mail" or nothing.
    pub step: String,
    pub recent: Vec<SignIn>,
}

/// The person is 18 or older on this day. The server judges again; the date is not kept.
pub fn adult(birth: &str, today: chrono::NaiveDate) -> Option<bool> {
    let born = chrono::NaiveDate::parse_from_str(birth.trim(), "%Y-%m-%d").ok()?;
    today.years_since(born).filter(|y| *y <= 120).map(|y| y >= 18)
}

pub struct Client {
    base: String,
    /// A random number that tells this device from a new one; no name, no serial number.
    device: String,
    http: ureq::Agent,
    path: PathBuf,
    pub session: Option<Session>,
}

pub fn session_path() -> PathBuf {
    std::env::var_os("OPENVIEW_STATE").map(PathBuf::from).unwrap_or_else(crate::state::State::path).with_file_name("account.json")
}

/// Made once and kept beside the settings; removed with them.
fn device_id(path: &Path) -> String {
    let good = |t: &String| t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit());
    if let Some(id) = std::fs::read_to_string(path).ok().filter(good) {
        return id;
    }
    let mut raw = [0u8; 16];
    if getrandom::fill(&mut raw).is_err() {
        return String::new();
    }
    let id: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let _ = std::fs::write(path, &id);
    id
}

impl Client {
    pub fn new(base: &str, path: PathBuf) -> Client {
        let session = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok());
        let mut config = ureq::Agent::config_builder();
        // A server on this computer (the tests) is never reached through a proxy.
        if base.starts_with("http://127.0.0.1") {
            config = config.proxy(None);
        }
        let http = config
            .timeout_global(Some(Duration::from_secs(15)))
            .http_status_as_error(false)
            .tls_config(crate::feed::tls())
            .build()
            .into();
        let device = device_id(&path.with_file_name("device-id"));
        Client { base: base.to_string(), device, http, path, session }
    }

    fn system() -> &'static str {
        match std::env::consts::OS {
            "windows" => "Windows",
            "android" => "Android",
            "macos" => "macOS",
            _ => "Linux",
        }
    }

    fn keep(&mut self, session: Option<Session>) {
        match &session {
            Some(s) => {
                let _ = std::fs::remove_file(&self.path);
                let mut o = std::fs::OpenOptions::new();
                o.write(true).create_new(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
                if let Ok(mut f) = o.open(&self.path) {
                    let _ = std::io::Write::write_all(&mut f, serde_json::to_string(s).unwrap_or_default().as_bytes());
                }
            }
            None => {
                let _ = std::fs::remove_file(&self.path);
            }
        }
        self.session = session;
    }

    /// One request; the answer is the status and the JSON body.
    fn raw(&self, method: &str, path: &str, body: Option<&Value>, prefer: &str) -> Result<(u16, Value), String> {
        let url = format!("{}{path}", self.base);
        let bearer = format!("Bearer {}", self.session.as_ref().map_or(KEY, |s| &s.access));
        let offline = |_| errors::ACCOUNT_DOWN.report("");
        let mut response = match (method, body) {
            ("GET", _) => self.http.get(&url).header("apikey", KEY).header("X-OpenView-Device", &self.device).header("X-OpenView-System", Self::system()).header("Authorization", &bearer).call().map_err(offline)?,
            ("PUT", b) => self
                .http
                .put(&url)
                .header("apikey", KEY)
                .header("X-OpenView-Device", &self.device)
                .header("X-OpenView-System", Self::system())
                .header("Authorization", &bearer)
                .header("Content-Type", "application/json")
                .send(b.map(Value::to_string).unwrap_or_default())
                .map_err(offline)?,
            (_, b) => self
                .http
                .post(&url)
                .header("apikey", KEY)
                .header("X-OpenView-Device", &self.device)
                .header("X-OpenView-System", Self::system())
                .header("Authorization", &bearer)
                .header("Content-Type", "application/json")
                .header("Prefer", prefer)
                .send(b.map(Value::to_string).unwrap_or_default())
                .map_err(offline)?,
        };
        let status = response.status().as_u16();
        let text = response.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| e.to_string())?;
        Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
    }

    fn message(status: u16, v: &Value) -> String {
        ["msg", "message", "error_description"].iter().find_map(|k| v[*k].as_str()).map(String::from).unwrap_or_else(|| format!("Server said {status}"))
    }

    fn take_session(&mut self, email: &str, v: &Value) -> bool {
        let (Some(access), Some(refresh)) = (v["access_token"].as_str(), v["refresh_token"].as_str()) else { return false };
        let s = Session { email: email.to_string(), access: access.to_string(), refresh: refresh.to_string() };
        self.keep(Some(s));
        true
    }

    /// True when signed in at once; false when a confirmation mail was sent, whose
    /// link comes back to this computer with a one-time code (never to a web page).
    /// `birth` is year-month-day; the person ticked the terms box.
    pub fn sign_up(&mut self, email: &str, password: &str, birth: &str, challenge: &str) -> Result<bool, String> {
        let path = format!("/auth/v1/signup?redirect_to={}", crate::oauth::redirect());
        let body = json!({"email": email, "password": password, "birth": birth.trim(), "terms": true, "code_challenge": challenge, "code_challenge_method": "s256"});
        let (status, v) = self.raw("POST", &path, Some(&body), "")?;
        if status >= 300 {
            return Err(errors::SIGN_IN.report(&Self::message(status, &v)));
        }
        Ok(self.take_session(email, &v))
    }

    /// `code` is the two-step code, or empty.
    pub fn sign_in(&mut self, email: &str, password: &str, code: &str) -> Result<String, String> {
        let (status, v) = self.raw("POST", "/auth/v1/token?grant_type=password", Some(&json!({"email": email, "password": password, "totp": code})), "")?;
        if v["error_code"] == "mfa_required" {
            return Err(Self::wants(&v).to_string());
        }
        if status < 300 && self.take_session(email, &v) {
            Ok(Self::welcome(&v))
        } else {
            Err(errors::SIGN_IN.report(&Self::message(status, &v)))
        }
    }

    fn wants(v: &Value) -> &'static str {
        if v["way"] == "mail" {
            NEEDS_MAIL_CODE
        } else {
            NEEDS_CODE
        }
    }

    /// Ask for a sign-in code by mail. The answer is the ticket it belongs to, whether or
    /// not the address has an account.
    pub fn mail_code(&self, email: &str) -> Result<String, String> {
        let (status, v) = self.raw("POST", "/auth/v1/otp", Some(&json!({"email": email})), "")?;
        v["ticket"].as_str().filter(|_| status < 300).map(String::from).ok_or_else(|| errors::SIGN_IN.report(&Self::message(status, &v)))
    }

    pub fn sign_in_by_mail(&mut self, ticket: &str, code: &str) -> Result<String, String> {
        let (status, v) = self.raw("POST", "/auth/v1/token?grant_type=otp", Some(&json!({"ticket": ticket, "code": code})), "")?;
        self.signed_in(status, &v)
    }

    /// The end of a sign-in whose answer names the account.
    fn signed_in(&mut self, status: u16, v: &Value) -> Result<String, String> {
        let email = v["user"]["email"].as_str().unwrap_or("your account").to_string();
        if status < 300 && self.take_session(&email, v) {
            Ok(Self::welcome(v))
        } else {
            Err(errors::SIGN_IN.report(&Self::message(status, v)))
        }
    }

    fn welcome(v: &Value) -> String {
        if v["kept"] == true { "Signed in. Your account will not be deleted." } else { "Signed in" }.into()
    }

    /// What the server has switched on: (Google, GitHub, two-step sign-in).
    pub fn providers(&self) -> Result<(bool, bool, bool), String> {
        let (status, v) = self.raw("GET", "/auth/v1/settings", None, "")?;
        if status >= 300 {
            return Err(errors::ACCOUNT_DOWN.report(&Self::message(status, &v)));
        }
        Ok((v["external"]["google"] == true, v["external"]["github"] == true, v["mfa"] == true))
    }

    /// The page to open for a Google or GitHub sign-in.
    pub fn authorize_url(&self, provider: &str, challenge: &str) -> String {
        format!("{}/auth/v1/authorize?provider={provider}&redirect_to={}&code_challenge={challenge}&code_challenge_method=s256", self.base, crate::oauth::redirect())
    }

    /// Ask for a password reset mail whose link comes back to this computer.
    pub fn recover(&self, email: &str, challenge: &str) -> Result<(), String> {
        let path = format!("/auth/v1/recover?redirect_to={}", crate::oauth::redirect());
        let (status, v) = self.raw("POST", &path, Some(&json!({"email": email, "code_challenge": challenge, "code_challenge_method": "s256"})), "")?;
        if status < 300 {
            Ok(())
        } else {
            Err(errors::SIGN_IN.report(&Self::message(status, &v)))
        }
    }

    /// Trade the browser's one-time code for a session.
    pub fn exchange(&mut self, code: &str, verifier: &str) -> Result<String, String> {
        let (status, v) = self.raw("POST", "/auth/v1/token?grant_type=pkce", Some(&json!({"auth_code": code, "code_verifier": verifier})), "")?;
        self.signed_in(status, &v)
    }

    /// Finish a sign-in made with Google itself: trade its code for Google's proof of
    /// who this is, and hand that proof to the account server.
    pub fn google(&mut self, token_url: &str, client: (&str, &str), code: &str, verifier: &str, nonce: &str) -> Result<String, String> {
        let form = [("client_id", client.0), ("client_secret", client.1), ("code", code), ("code_verifier", verifier), ("grant_type", "authorization_code"), ("redirect_uri", &crate::oauth::redirect())];
        let offline = |_| errors::SIGN_IN.report("Google cannot be reached");
        let mut response = self.http.post(token_url).send_form(form).map_err(offline)?;
        let status = response.status().as_u16();
        let text = response.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let Some(id_token) = v["id_token"].as_str().filter(|_| status < 300) else {
            return Err(errors::SIGN_IN.report(&Self::message(status, &v)));
        };
        self.id_token(id_token, nonce)
    }

    /// Google's proof of who this is becomes a session.
    pub fn id_token(&mut self, id_token: &str, nonce: &str) -> Result<String, String> {
        let body = json!({"provider": "google", "id_token": id_token, "nonce": nonce});
        let (status, v) = self.raw("POST", "/auth/v1/token?grant_type=id_token", Some(&body), "")?;
        // Either is finished on the server's own page.
        if v["error_code"] == "mfa_required" || v["error_code"] == "signup_required" {
            return Err(NEEDS_BROWSER.to_string());
        }
        self.signed_in(status, &v)
    }

    /// The Google web client the account server signs in with, read from where it sends
    /// a browser. Phones ask Android for a token made out to it.
    pub fn google_client_id(&self) -> Option<String> {
        let url = format!("{}/auth/v1/authorize?provider=google", self.base);
        let response = self.http.get(&url).config().max_redirects(0).max_redirects_will_error(false).build().call().ok()?;
        let to = response.headers().get("location")?.to_str().ok()?;
        let id = to.split(['?', '&']).find_map(|p| p.strip_prefix("client_id="))?;
        Some(id.to_string()).filter(|i| !i.is_empty())
    }

    /// `current` is not needed just after signing in, as after a reset link.
    pub fn set_password(&mut self, password: &str, current: &str) -> Result<String, String> {
        let mut body = json!({"password": password});
        if !current.is_empty() {
            body["current"] = json!(current);
        }
        self.call("PUT", "/auth/v1/user", Some(&body), "")?;
        Ok("Password changed. Other devices are signed out.".into())
    }

    pub fn overview(&mut self) -> Result<Overview, String> {
        let v = self.call("GET", "/auth/v1/user", None, "")?;
        serde_json::from_value(v).map_err(|e| errors::ACCOUNT_DOWN.report(&e.to_string()))
    }

    /// Mail a code to the address of the account. The changes below ask for it as `proof`.
    pub fn ask_proof(&mut self) -> Result<(), String> {
        self.call("POST", "/auth/v1/proof", Some(&json!({})), "").map(|_| ())
    }

    /// Start a change of address; the link in the mail to the new one ends it. An account
    /// without a password gets a number to type on that page. `code` is the authenticator's.
    pub fn change_email(&mut self, email: &str, proof: &str, code: &str) -> Result<Option<String>, String> {
        let v = self.call("POST", "/auth/v1/email", Some(&json!({"email": email, "proof": proof, "code": code})), "")?;
        Ok(v["number"].as_str().map(String::from))
    }

    /// The account goes in 30 days, unless the person signs in before.
    pub fn delete_account(&mut self, proof: &str, code: &str) -> Result<(), String> {
        self.call("POST", "/auth/v1/delete", Some(&json!({"proof": proof, "code": code})), "")?;
        self.keep(None);
        Ok(())
    }

    pub fn sign_out_everywhere(&mut self) -> Result<(), String> {
        self.call("POST", "/auth/v1/logout?scope=global", None, "")?;
        self.keep(None);
        Ok(())
    }

    /// The secret to add to an authenticator app.
    pub fn two_step_start(&mut self, proof: &str) -> Result<String, String> {
        let v = self.call("POST", "/auth/v1/factors", Some(&json!({"proof": proof})), "")?;
        v["secret"].as_str().map(String::from).ok_or_else(|| errors::ACCOUNT_DOWN.report("no secret"))
    }

    fn backup(v: &Value) -> Vec<String> {
        v["backup_codes"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect()).unwrap_or_default()
    }

    /// A first code from the app switches it on; the answer is the backup codes.
    pub fn two_step_confirm(&mut self, code: &str) -> Result<Vec<String>, String> {
        Ok(Self::backup(&self.call("POST", "/auth/v1/factors/verify", Some(&json!({"code": code})), "")?))
    }

    /// Two-step sign-in with codes by mail; the answer is the backup codes.
    pub fn two_step_by_mail(&mut self, proof: &str) -> Result<Vec<String>, String> {
        Ok(Self::backup(&self.call("POST", "/auth/v1/factors/mail", Some(&json!({"proof": proof})), "")?))
    }

    /// With an authenticator its code (or a backup code); with codes by mail the `proof`.
    pub fn two_step_off(&mut self, code: &str, proof: &str) -> Result<(), String> {
        self.call("POST", "/auth/v1/factors/remove", Some(&json!({"code": code, "proof": proof})), "").map(|_| ())
    }

    pub fn sign_out(&mut self) {
        if self.session.is_some() {
            let _ = self.raw("POST", "/auth/v1/logout?scope=local", None, "");
        }
        self.keep(None);
    }

    fn renew(&mut self) -> Result<(), String> {
        let s = self.session.clone().ok_or_else(|| errors::SIGNED_OUT.text(""))?;
        self.session = None;
        let answer = self.raw("POST", "/auth/v1/token?grant_type=refresh_token", Some(&json!({"refresh_token": s.refresh})), "");
        self.session = Some(s.clone());
        let (status, v) = answer?;
        if status < 300 && self.take_session(&s.email, &v) {
            return Ok(());
        }
        if status == 400 || status == 401 {
            self.keep(None);
            return Err(errors::SIGNED_OUT.report("the sign-in expired"));
        }
        Err(errors::ACCOUNT_DOWN.report(&Self::message(status, &v)))
    }

    /// A signed-in request, renewing the session once when it has run out.
    fn call(&mut self, method: &str, path: &str, body: Option<&Value>, prefer: &str) -> Result<Value, String> {
        if self.session.is_none() {
            return Err(errors::SIGNED_OUT.text(""));
        }
        let (mut status, mut v) = self.raw(method, path, body, prefer)?;
        if status == 401 {
            self.renew()?;
            (status, v) = self.raw(method, path, body, prefer)?;
        }
        match status {
            0..=299 => Ok(v),
            // The server answered: its own words say what is wrong and what to do.
            400..=499 if v["msg"].is_string() => Err(Self::message(status, &v)),
            _ => Err(errors::ACCOUNT_DOWN.report(&Self::message(status, &v))),
        }
    }

    /// The first of our rows, if any.
    fn row(&mut self, table: &str, columns: &str) -> Result<Option<Value>, String> {
        let v = self.call("GET", &format!("/rest/v1/{table}?select={columns}&limit=1"), None, "")?;
        Ok(v.as_array().and_then(|a| a.first()).cloned())
    }

    fn upsert(&mut self, table: &str, row: &Value) -> Result<Value, String> {
        self.call("POST", &format!("/rest/v1/{table}?on_conflict=user_id"), Some(row), "resolution=merge-duplicates,return=representation")
    }

    /// Stored settings and when the server last saw them change.
    pub fn pull(&mut self) -> Result<Option<(Value, String)>, String> {
        Ok(self.row("settings", "data,updated_at")?.map(|r| (r["data"].clone(), r["updated_at"].as_str().unwrap_or("").to_string())))
    }

    pub fn changed_at(&mut self) -> Result<Option<String>, String> {
        Ok(self.row("settings", "updated_at")?.and_then(|r| r["updated_at"].as_str().map(String::from)))
    }

    /// Returns the server's new change time.
    pub fn push(&mut self, data: &Value) -> Result<String, String> {
        let v = self.upsert("settings", &json!({"data": data}))?;
        Ok(v[0]["updated_at"].as_str().unwrap_or("").to_string())
    }
}

/// The state as it travels: without what belongs to this device.
pub fn shareable(state: &crate::state::State) -> Value {
    let mut v = serde_json::to_value(state).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        LOCAL.iter().for_each(|k| {
            o.remove(*k);
        });
    }
    v
}

/// Settings from the account applied over this device's.
pub fn merged(local: &crate::state::State, remote: &Value) -> Option<crate::state::State> {
    let mut all = serde_json::to_value(local).ok()?;
    let (all_map, remote) = (all.as_object_mut()?, remote.as_object()?);
    for (k, v) in remote {
        if !LOCAL.contains(&k.as_str()) {
            all_map.insert(k.clone(), v.clone());
        }
    }
    let mut next: crate::state::State = serde_json::from_value(all).ok()?;
    next.sanitize();
    Some(next)
}

/// The PC's MetaTrader account as a phone is shown it. Never a password.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PcAccount {
    /// Balance and the rest; only while the person sends their money to the phone.
    pub account: Option<Account>,
    pub positions: Vec<Position>,
    /// The login the PC is on, and those it has been on; only while the phone may switch.
    pub login: u64,
    pub accounts: Vec<(u64, String)>,
    /// The holder's name of each, in the same order; empty where it is not known.
    #[serde(default)]
    pub names: Vec<String>,
    /// The last change the phone asked for: its number, whether it was done, and why not.
    pub switched: Option<(u64, bool, String)>,
}

/// What a phone asks the PC for through the account.
#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Live {
    /// Gold, bitcoin and oil as the PC's broker names them.
    #[serde(default)]
    names: Vec<String>,
    bars: Vec<(Key, Vec<Bar>)>,
    quotes: Vec<(Symbol, f64, f64)>,
    #[serde(default)]
    pc: Option<PcAccount>,
}

/// Seconds between two server times such as `2026-01-02T03:04:05.6+00:00`.
fn age(now: &str, then: &str) -> Option<i64> {
    let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp());
    Some(at(now)? - at(then)?)
}

/// PC side, called about every 3 seconds. Uploads only while a phone asked lately.
/// Returns what the phone wants so the app can subscribe to it.
pub fn serve_phone(c: &mut Client, bars: &std::collections::HashMap<Key, Vec<Bar>>, quotes: &std::collections::HashMap<Symbol, (f64, f64)>, sent: &mut Vec<Key>, pc: Option<&PcAccount>) -> Result<Want, String> {
    let now = c.call("POST", "/rest/v1/rpc/server_now", Some(&json!({})), "")?;
    let Some(row) = c.row("relay", "want,want_at")? else { return Ok(Want::default()) };
    let fresh = age(now.as_str().unwrap_or(""), row["want_at"].as_str().unwrap_or("")).is_some_and(|a| a < 30);
    let mut want: Want = serde_json::from_value(row["want"].clone()).unwrap_or_default();
    if !fresh {
        sent.clear();
        return Ok(Want::default());
    }
    want.charts.retain(|k| k.0.src == Source::Mt5);
    want.watch.retain(|s| s.src == Source::Mt5);
    // Up to four charts, and the hourly candles their pivots come from.
    want.charts.truncate(8);
    want.watch.truncate(30);
    // Tick candles share seconds and come too fast for this road.
    want.charts.retain(|k| crate::core::known(k.1) && !crate::core::is_ticks(k.1));
    want.depth.clear();
    let mine: Vec<_> = quotes.keys().filter(|s| s.src == Source::Mt5).map(|s| crate::core::Offer { name: &s.name, ..Default::default() }).collect();
    let locked: Vec<String> = crate::core::locked(&mine, false).into_iter().map(|s| s.name).collect();
    let tail = |k: &Key, n: usize| bars.get(k).map(|b| (k.clone(), b[b.len().saturating_sub(n)..].to_vec()));
    let have: Vec<Key> = want.charts.iter().filter(|k| bars.contains_key(*k)).cloned().collect();
    let mut up = json!({
        "live": Live {
            names: locked.clone(),
            // The phone asks every three seconds.
            bars: have.iter().filter_map(|k| tail(k, if crate::core::secs(k.1) < 60 { 12 } else { 3 })).collect(),
            quotes: want.watch.iter().filter_map(|s| quotes.get(s).map(|q| (s.clone(), q.0, q.1))).collect(),
            pc: pc.cloned(),
        },
        "live_at": "now",
    });
    // History is large, so it goes up only when the set of charts changes.
    if *sent != have {
        up["hist"] = json!(have.iter().filter_map(|k| tail(k, 500)).collect::<Vec<_>>());
        up["hist_at"] = json!("now");
    }
    c.upsert("relay", &up)?;
    *sent = have;
    Ok(want)
}

/// Write over what was sent for the phone, once the person stops sending their account.
pub fn forget_phone(c: &mut Client) -> Result<(), String> {
    let empty = Live { names: Vec::new(), bars: Vec::new(), quotes: Vec::new(), pc: None };
    c.upsert("relay", &json!({"live": empty, "live_at": "now"}))?;
    Ok(())
}

/// Phone side, called about every 3 seconds when the PC is not on this Wi-Fi.
pub fn ask_pc(c: &mut Client, want: &Want, seen_hist: &mut String, emit: &impl Fn(Event) -> bool) -> Result<bool, String> {
    for k in want.charts.iter().filter(|k| k.0.src == Source::Mt5 && crate::core::is_ticks(k.1)) {
        emit(Event::NoData(k.clone(), errors::TICKS_ON_PC.into()));
    }
    let want = Want { charts: want.charts.iter().filter(|k| k.0.src == Source::Mt5).cloned().collect(), watch: want.watch.iter().filter(|s| s.src == Source::Mt5).cloned().collect(), switch: want.switch, ..Want::default() };
    c.upsert("relay", &json!({"want": want, "want_at": "now"}))?;
    let now = c.call("POST", "/rest/v1/rpc/server_now", Some(&json!({})), "")?;
    let Some(row) = c.row("relay", "live,live_at,hist_at")? else { return Ok(false) };
    if !age(now.as_str().unwrap_or(""), row["live_at"].as_str().unwrap_or("")).is_some_and(|a| a < 20) {
        emit(Event::Pc(None));
        return Ok(false);
    }
    let hist_at = row["hist_at"].as_str().unwrap_or("").to_string();
    if hist_at != *seen_hist {
        if let Some(h) = c.row("relay", "hist")? {
            for (k, b) in serde_json::from_value::<Vec<(Key, Vec<Bar>)>>(h["hist"].clone()).unwrap_or_default() {
                emit(Event::History(k, b));
            }
            *seen_hist = hist_at;
        }
    }
    let live: Live = serde_json::from_value(row["live"].clone()).unwrap_or_default();
    for (k, bars) in live.bars {
        for b in bars {
            emit(Event::Bar(k.clone(), b));
        }
    }
    if !live.names.is_empty() {
        emit(Event::Symbols(Source::Mt5, live.names));
    }
    for (s, last, change) in live.quotes {
        emit(Event::Quote(s, last, change));
    }
    emit(Event::Pc(live.pc.map(Box::new)));
    Ok(true)
}

pub fn load(path: &Path) -> Client {
    Client::new(URL, path.to_path_buf())
}

/// When the window was last drawn, so a phone in a pocket stops using data.
static SEEN: AtomicU64 = AtomicU64::new(0);

fn seconds() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn drawn() {
    SEEN.store(seconds(), Ordering::Relaxed);
}

/// The phone's MetaTrader feed. Runs until the app drops its sender, and reconnects by itself.
pub fn phone(rx: Receiver<Want>, emit: impl Fn(Event) -> bool) {
    let mut want = Want::default();
    let mut seen_hist = String::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(w) => want = w,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if seconds().saturating_sub(SEEN.load(Ordering::Relaxed)) > 10 {
            continue;
        }
        // Read afresh: the app may have signed in or out since the last round.
        let mut account = load(&session_path());
        let (ok, text) = if account.session.is_none() {
            (false, errors::SIGNED_OUT.text("needed for gold and forex"))
        } else {
            match ask_pc(&mut account, &want, &mut seen_hist, &emit) {
                Ok(true) => (true, "Live from your PC".to_string()),
                Ok(false) => (false, errors::PC_QUIET.text("")),
                Err(e) => (false, e),
            }
        };
        if !emit(Event::Status(Source::Mt5, ok, text)) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    #[test]
    fn device_settings_stay_home() {
        let mine = crate::state::State { agent_control: true, ..Default::default() };
        let out = shareable(&mine);
        assert!(LOCAL.iter().all(|k| out.get(*k).is_none()));
        let hostile = json!({"agent_control": false, "phone_relay": true, "dark": false});
        let got = merged(&mine, &hostile).unwrap();
        assert!(got.agent_control && !got.phone_relay && !got.dark);
    }

    #[test]
    fn eighteen_on_the_birthday_itself() {
        let today = chrono::NaiveDate::from_ymd_opt(2027, 1, 2).unwrap();
        assert_eq!(adult("2009-01-02", today), Some(true));
        assert_eq!(adult("2009-01-03", today), Some(false));
        for bad in ["", "02-01-1990", "1990-02-30", "2030-01-01", "1850-01-01"] {
            assert_eq!(adult(bad, today), None, "{bad}");
        }
    }

    /// A stand-in for Google and the account server: the code becomes a session.
    #[test]
    fn signs_in_with_google_itself() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            let answers = [r#"{"id_token":"proof"}"#, r#"{"access_token":"a","refresh_token":"r","user":{"email":"a@example.com"}}"#];
            for (body, stream) in answers.into_iter().zip(server.incoming().flatten()) {
                let mut r = BufReader::new(stream.try_clone().unwrap());
                let (mut head, mut len) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    if line == "\r\n" {
                        break;
                    }
                    head += &line;
                }
                r.take(len).read_to_string(&mut head).unwrap();
                seen.push(head);
                write!(&stream, "HTTP/1.1 200 X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            seen
        });
        let path = std::env::temp_dir().join(format!("openview-google-{}.json", std::process::id()));
        let mut c = Client::new(&base, path.clone());
        c.google(&format!("{base}/token"), ("id", "sec"), "the-code", "ver", "raw-nonce").unwrap();
        let seen = handle.join().unwrap();
        assert!(seen[0].contains("code=the-code") && seen[0].contains("code_verifier=ver"), "{}", seen[0]);
        assert!(seen[1].contains("grant_type=id_token") && seen[1].contains(r#""id_token":"proof""#) && seen[1].contains("raw-nonce"), "{}", seen[1]);
        assert_eq!(c.session.as_ref().unwrap().email, "a@example.com");
        assert!(crate::oauth::google_url("id", "ch", "raw-nonce").contains("nonce=") && !crate::oauth::google_url("id", "ch", "raw-nonce").contains("raw-nonce"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn reads_the_google_client_from_the_redirect() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let stream = server.incoming().next().unwrap().unwrap();
            let mut r = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while r.read_line(&mut line).unwrap() > 0 && !line.ends_with("\r\n\r\n") {}
            write!(&stream, "HTTP/1.1 302 X\r\nLocation: https://accounts.google.com/o/oauth2/v2/auth?scope=a&client_id=123.apps.googleusercontent.com&x=1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let c = Client::new(&base, std::env::temp_dir().join("openview-client-id.json"));
        assert_eq!(c.google_client_id().as_deref(), Some("123.apps.googleusercontent.com"));
    }

    /// A stand-in server: an expired token is renewed once and the call repeated.
    #[test]
    fn renews_an_expired_session() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            let answers = [
                (200, r#"{"access_token":"old","refresh_token":"r1"}"#),
                (401, r#"{"message":"JWT expired"}"#),
                (200, r#"{"access_token":"new","refresh_token":"r2"}"#),
                (200, r#"[{"updated_at":"2026-01-01T00:00:00+00:00"}]"#),
            ];
            // The answers lead, so nothing waits for a fifth connection.
            for ((status, body), stream) in answers.into_iter().zip(server.incoming().flatten()) {
                let mut r = BufReader::new(stream.try_clone().unwrap());
                let (mut head, mut len) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    if line == "\r\n" {
                        break;
                    }
                    head += &line;
                }
                r.take(len).read_to_end(&mut Vec::new()).unwrap();
                seen.push(head);
                write!(&stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            seen
        });
        let path = std::env::temp_dir().join(format!("openview-account-{}.json", std::process::id()));
        let mut c = Client::new(&base, path.clone());
        c.sign_in("a@example.com", "pw", "").unwrap();
        assert_eq!(c.changed_at().unwrap().as_deref(), Some("2026-01-01T00:00:00+00:00"));
        let seen = handle.join().unwrap();
        assert!(seen[3].contains("Bearer new"), "{}", seen[3]);
        assert_eq!(Client::new(&base, path.clone()).session.unwrap().refresh, "r2");
        let _ = std::fs::remove_file(path);
    }
}
