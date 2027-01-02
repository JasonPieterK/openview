//! The app's own account client against the PHP server in `server/`, on SQLite.
//! Skipped where PHP is not installed.

use openview::cloud::{Client, NEEDS_CODE, NEEDS_MAIL_CODE};
use openview::oauth;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const GOOD: &str = "tidal-copper-94-lamp";
const OTHER: &str = "quiet-marble-17-fern";
const EMAIL: &str = "a@example.com";

/// The tables of the first release, as they stand on a server in use.
const FIRST_SCHEMA: &str = "
CREATE TABLE users (id VARCHAR(32) PRIMARY KEY, email VARCHAR(190) NOT NULL UNIQUE, password_hash VARCHAR(255), confirmed INT NOT NULL DEFAULT 0, totp_secret VARCHAR(64), totp_on INT NOT NULL DEFAULT 0, totp_used BIGINT NOT NULL DEFAULT 0, backup_codes TEXT);
CREATE TABLE tokens (hash VARCHAR(64) PRIMARY KEY, user_id VARCHAR(32), kind VARCHAR(10) NOT NULL, family VARCHAR(32), data TEXT, expires BIGINT NOT NULL);
CREATE TABLE attempts (who VARCHAR(64) NOT NULL, at BIGINT NOT NULL);
CREATE TABLE settings (user_id VARCHAR(32) PRIMARY KEY, data MEDIUMTEXT, updated_at VARCHAR(40));
CREATE TABLE relay (user_id VARCHAR(32) PRIMARY KEY, want TEXT, want_at VARCHAR(40), live MEDIUMTEXT, live_at VARCHAR(40), hist MEDIUMTEXT, hist_at VARCHAR(40));";

fn php(script: &str, args: &[&str]) -> String {
    let out = Command::new("php").args(["-r", script, "--"]).args(args).output().unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// The six digits an authenticator app would show, worked out by the server's own functions.
fn code(secret: &str, step_shift: i64) -> String {
    php("require 'server/api/lib.php'; echo totp(unb32($argv[1]), intdiv(time(), 30) + (int) $argv[2]);", &[secret, &step_shift.to_string()])
}

struct Server {
    child: std::process::Child,
    dir: PathBuf,
    port: u16,
    base: String,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let log = std::fs::read_to_string(self.dir.join("php.log")).unwrap_or_default();
        let fault = log.lines().find(|l| ["PHP Fatal", "PHP Warning", "PHP Notice", "PHP Deprecated", "PHP Parse", "OpenView:"].iter().any(|f| l.contains(f)));
        if !std::thread::panicking() {
            assert!(fault.is_none(), "{fault:?}");
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Server {
    /// None where there is no PHP.
    fn start(name: &str, schema: &str) -> Option<Server> {
        Command::new("php").arg("-v").stdout(Stdio::null()).status().ok()?;
        let dir = std::env::temp_dir().join(format!("openview-server-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (db, mail, config, router) = (dir.join("db.sqlite"), dir.join("mail.log"), dir.join("config.php"), dir.join("router.php"));
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        // The settings file of the first release: no 'secret' and no 'terms_url'.
        std::fs::write(&config, format!("<?php return ['dsn'=>'sqlite:{}','url'=>'{base}','mail_from'=>'a@b.c','mail_log'=>'{}','google_id'=>'web-id','google_secret'=>'x','google_also'=>[],'github_id'=>'','github_secret'=>''];", db.display(), mail.display())).unwrap();
        // Lets a test ask from another address.
        std::fs::write(&router, format!("<?php $_SERVER['REMOTE_ADDR'] = $_SERVER['HTTP_X_TEST_ADDRESS'] ?? '127.0.0.1'; require '{}/server/api/index.php';", env!("CARGO_MANIFEST_DIR"))).unwrap();
        std::fs::write(&mail, "").unwrap();
        let log = std::fs::File::create(dir.join("php.log")).unwrap();
        let child = Command::new("php").args(["-S", &format!("127.0.0.1:{port}")]).arg(&router).env("OPENVIEW_CONFIG", &config).stdout(Stdio::null()).stderr(log).spawn().unwrap();
        let server = Server { child, dir, port, base };
        server.sql(schema);
        for _ in 0..50 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Some(server)
    }

    /// A device of its own: a folder each.
    fn device(&self, name: &str) -> Client {
        let dir = self.dir.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        Client::new(&self.base, dir.join("account.json"))
    }

    fn sql(&self, sql: &str) {
        php("$d=new PDO('sqlite:'.$argv[1]); $d->setAttribute(PDO::ATTR_ERRMODE, PDO::ERRMODE_EXCEPTION); $d->exec($argv[2]);", &[self.dir.join("db.sqlite").to_str().unwrap(), sql]);
    }

    /// The first column of the first row.
    fn value(&self, sql: &str) -> String {
        php("$d=new PDO('sqlite:'.$argv[1]); echo $d->query($argv[2])->fetchColumn();", &[self.dir.join("db.sqlite").to_str().unwrap(), sql])
    }

    fn mails(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("mail.log")).unwrap().split("To: ").skip(1).map(String::from).collect()
    }

    /// The newest mail to an address whose subject holds these words.
    fn mail(&self, to: &str, subject: &str) -> String {
        self.mails().into_iter().rev().find(|m| m.starts_with(to) && m.lines().nth(1).unwrap().contains(subject)).unwrap_or_else(|| panic!("no mail to {to} about {subject}: {:?}", self.mails()))
    }

    fn link(&self, to: &str, subject: &str) -> String {
        self.mail(to, subject).lines().find(|l| l.starts_with(&self.base)).unwrap().trim_start_matches(&self.base).to_string()
    }

    fn mailed_code(&self, to: &str, subject: &str) -> String {
        self.mail(to, subject).lines().find(|l| l.len() >= 6 && l.bytes().all(|b| b.is_ascii_digit())).unwrap().to_string()
    }

    /// A request as it is, without following redirects; headers and body.
    fn send(&self, method: &str, path: &str, kind: &str, body: &str, from: &str) -> String {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        // In one piece: PHP answers as soon as it has read enough.
        let all = format!("{method} {path} HTTP/1.1\r\nHost: x\r\nX-Test-Address: {from}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        s.write_all(all.as_bytes()).unwrap();
        let mut all = String::new();
        s.read_to_string(&mut all).unwrap();
        all
    }

    fn get(&self, path: &str) -> String {
        self.send("GET", path, "text/plain", "", "127.0.0.1")
    }

    /// Press a page's button.
    fn press(&self, page: &str, fields: &str) -> String {
        let token = page.split("name=\"token\" value=\"").nth(1).expect(page).split('"').next().unwrap();
        let action = page.split(&format!("action=\"{}", self.base)).nth(1).unwrap().split('"').next().unwrap();
        self.send("POST", action, "application/x-www-form-urlencoded", &format!("token={token}&{fields}"), "127.0.0.1")
    }

    fn post(&self, path: &str, body: Value, from: &str) -> (u16, Value) {
        let all = self.send("POST", path, "application/json", &body.to_string(), from);
        let (head, body) = all.split_once("\r\n\r\n").unwrap();
        (head.split(' ').nth(1).unwrap().parse().unwrap(), serde_json::from_str(body).unwrap_or(Value::Null))
    }

    /// Sign up and follow the mail's link.
    fn join(&self, c: &mut Client, email: &str) {
        let (verifier, challenge) = oauth::pkce().unwrap();
        assert!(!c.sign_up(email, GOOD, "1990-12-31", &challenge).unwrap(), "no session before the mail is confirmed");
        c.exchange(&code_in(&self.get(&self.link(&email.to_lowercase(), "Confirm your OpenView account"))), &verifier).unwrap();
    }

    fn proof(&self, c: &mut Client, email: &str) -> String {
        c.ask_proof().unwrap();
        self.mailed_code(email, "Your OpenView code")
    }
}

/// The one-time code in the redirect back to the app.
fn code_in(answer: &str) -> String {
    answer.split("?code=").nth(1).unwrap_or_else(|| panic!("{answer}")).split_whitespace().next().unwrap().to_string()
}

fn schema() -> String {
    std::fs::read_to_string("server/schema.sql").unwrap()
}

#[test]
fn accounts_sync_and_two_step() {
    let Some(s) = Server::start("main", &schema()) else { return };
    let mut c = s.device("pc");
    assert_eq!(c.providers().unwrap(), (true, false, true));
    assert_eq!(c.google_client_id().as_deref(), Some("web-id"));
    s.join(&mut c, "A@Example.com");
    assert!(s.get(&s.link(EMAIL, "Confirm your OpenView account")).contains("has been used"));
    assert!(s.value("SELECT adult_at > 0 AND terms_at > 0 FROM security") == "1");

    // Settings travel, and only with the account that owns them.
    assert!(c.pull().unwrap().is_none());
    c.push(&json!({"dark": false, "empty": {}})).unwrap();
    assert_eq!(c.pull().unwrap().unwrap().0["dark"], false);

    // Two-step: a code from the mail first, then asked for at sign-in, and each code once.
    assert_eq!(c.overview().unwrap().step, "");
    assert!(c.two_step_start("").unwrap_err().contains("we mail you"));
    assert!(c.two_step_start("00000000").is_err());
    let proof = s.proof(&mut c, EMAIL);
    let secret = c.two_step_start(&proof).unwrap();
    assert!(c.two_step_start(&proof).is_err(), "a used proof");
    let backup = c.two_step_confirm(&code(&secret, -1)).unwrap();
    assert_eq!(backup.len(), 10);
    assert_eq!(c.overview().unwrap().step, "app");
    assert!(s.value("SELECT totp_secret FROM users").len() == 64 && !s.value("SELECT totp_secret FROM users").contains(&secret), "encrypted");
    assert!(!s.value("SELECT backup_codes FROM users").contains(&backup[0]));
    c.sign_out();
    assert_eq!(c.sign_in(EMAIL, GOOD, "").unwrap_err(), NEEDS_CODE);
    assert_eq!(c.sign_in(EMAIL, GOOD, &code(&secret, -1)).unwrap_err(), NEEDS_CODE, "a used code");
    c.sign_in(EMAIL, GOOD, &code(&secret, 0)).unwrap();
    c.sign_out();
    c.sign_in(EMAIL, GOOD, &backup[0]).unwrap();
    c.sign_out();
    assert_eq!(c.sign_in(EMAIL, GOOD, &backup[0]).unwrap_err(), NEEDS_CODE, "a used backup code");

    // With an authenticator on, codes by mail sign nobody in.
    let before = s.mails().len();
    let ticket = c.mail_code(EMAIL).unwrap();
    assert!(s.mails().len() == before + 1 && s.mail(EMAIL, "Signing in").contains("codes by mail are off"));
    assert!(c.sign_in_by_mail(&ticket, "123456").is_err());

    // A reset keeps the second step: the browser asks for it before the app gets its code.
    let (verifier, challenge) = oauth::pkce().unwrap();
    c.recover(EMAIL, &challenge).unwrap();
    let page = s.get(&s.link(EMAIL, "Reset"));
    assert!(page.contains("authenticator app") && !page.contains("?code="));
    let page = s.press(&page, "totp=000000");
    assert!(page.contains("That code is wrong"));
    c.exchange(&code_in(&s.press(&page, &format!("totp={}", backup[1]))), &verifier).unwrap();
    let mut other = s.device("other");
    other.sign_in(EMAIL, GOOD, &backup[2]).unwrap();
    assert!(c.set_password("password-2", "").unwrap_err().contains("10 characters") || c.set_password("password-2", "").unwrap_err().contains("easy to guess"));
    c.set_password(OTHER, "").unwrap();
    assert!(other.overview().is_err(), "the other device is signed out");
    c.two_step_off(&backup[3], "").unwrap();
    c.sign_out();
    assert!(c.sign_in(EMAIL, GOOD, "").is_err());
    c.sign_in(EMAIL, OTHER, "").unwrap();
}

#[test]
fn sign_up_rules() {
    let Some(s) = Server::start("rules", &schema()) else { return };
    let up = |email: &str, more: Value| {
        let mut body = json!({"email": email, "password": GOOD, "birth": "1990-12-31", "terms": true, "code_challenge": "x"});
        for (k, v) in more.as_object().unwrap() {
            body[k] = v.clone();
        }
        s.post("/auth/v1/signup?redirect_to=http://127.0.0.1:53682/callback", body, "127.0.0.1")
    };
    for weak in ["short-9ch", "password-1", "P@ssw0rd123!", "1234567890", "aaaaaaaaaaaa", "qwertyuiop", "abcabcabcabc", "someone12345"] {
        assert_eq!(up("someone@example.com", json!({"password": weak})).1["error_code"], "weak_password", "{weak}");
    }
    assert_eq!(up("t@example.com", json!({"terms": false})).1["error_code"], "terms_required");
    // What an app of the first release sends.
    assert!(up("t@example.com", json!({"birth": null})).1["msg"].as_str().unwrap().contains("Update OpenView"));
    assert_eq!(up("young@example.com", json!({"birth": "2015-01-01"})).1["error_code"], "age");
    assert_eq!(up("young@example.com", json!({})).1["error_code"], "age", "no second guess");
    assert_eq!(up("t@example.com", json!({"birth": "1990-02-31"})).1["error_code"], "age");
    assert!(s.mails().is_empty());

    // The same answer for an address that has an account.
    let mut c = s.device("pc");
    s.join(&mut c, EMAIL);
    assert_eq!(up(EMAIL, json!({"password": OTHER})), up("new@example.com", json!({})));
    s.mail(EMAIL, "already have");
    c.sign_out();
    assert!(c.sign_in(EMAIL, OTHER, "").is_err(), "the password did not change");
    c.sign_in(EMAIL, GOOD, "").unwrap();
    assert_eq!(s.value("SELECT COUNT(*) FROM users"), "1", "nothing is stored before the link");
    // No birth date in any table.
    let all = std::fs::read(s.dir.join("db.sqlite")).unwrap();
    assert!(!all.windows(10).any(|w| w == b"1990-12-31"));
}

#[test]
fn codes_by_mail() {
    let Some(s) = Server::start("codes", &schema()) else { return };
    let mut c = s.device("pc");
    s.join(&mut c, EMAIL);
    c.sign_out();
    let ticket = c.mail_code(EMAIL).unwrap();
    assert!(!c.mail_code("nobody@example.com").unwrap().is_empty(), "the same answer");
    assert!(!s.mails().iter().any(|m| m.starts_with("nobody")));
    let code = s.mailed_code(EMAIL, "sign-in code");
    assert_eq!(code.len(), 6);
    assert!(!s.value("SELECT group_concat(data) FROM tokens").contains(&code), "stored hashed");

    // A stranger guesses, from many networks, until nothing more is let through.
    let (mut wrong, mut locked) = (0, 0);
    for n in 0..8 {
        let from = format!("10.0.{n}.1");
        let (status, v) = s.post("/auth/v1/otp", json!({"email": EMAIL}), &from);
        for _ in 0..7 {
            let (got, _) = s.post("/auth/v1/token?grant_type=otp", json!({"ticket": v["ticket"], "code": "0"}), &from);
            if got == 429 { locked += 1 } else { wrong += 1 }
        }
        assert_eq!(status, 200);
        for _ in 0..12 {
            s.post("/auth/v1/token?grant_type=password", json!({"email": EMAIL, "password": "x"}), &from);
        }
    }
    assert_eq!((wrong, locked), (40, 16), "five tries a code");
    // The owner's own code still works, and so does the password.
    c.sign_in_by_mail(&ticket, &code).unwrap();
    assert!(c.sign_in_by_mail(&ticket, &code).is_err(), "once");
    c.sign_out();
    c.sign_in(EMAIL, GOOD, "").unwrap();
    // Under attack the next code is longer.
    c.sign_out();
    let ticket = c.mail_code(EMAIL).unwrap();
    let code = s.mailed_code(EMAIL, "sign-in code");
    assert_eq!(code.len(), 10);
    c.sign_in_by_mail(&ticket, &code).unwrap();
    // 15 minutes.
    let ticket = c.mail_code(EMAIL).unwrap();
    s.sql("UPDATE tokens SET expires = expires - 900 WHERE kind = 'otp'");
    assert!(c.sign_in_by_mail(&ticket, &s.mailed_code(EMAIL, "sign-in code")).is_err());
    // Five mails an hour from one network.
    let sent: Vec<_> = (0..6).map(|_| s.post("/auth/v1/otp", json!({"email": "b@example.com"}), "10.9.9.9").0).collect();
    assert_eq!(sent, [200, 200, 200, 200, 200, 429]);
}

#[test]
fn two_step_by_mail_and_limits() {
    let Some(s) = Server::start("step", &schema()) else { return };
    let mut c = s.device("pc");
    s.join(&mut c, EMAIL);
    let proof = s.proof(&mut c, EMAIL);
    let backup = c.two_step_by_mail(&proof).unwrap();
    assert_eq!((backup.len(), c.overview().unwrap().step.as_str()), (10, "mail"));
    c.sign_out();
    assert_eq!(c.sign_in(EMAIL, GOOD, "").unwrap_err(), NEEDS_MAIL_CODE);
    let code = s.mailed_code(EMAIL, "Your OpenView code");
    assert_eq!(code.len(), 8);
    c.sign_in(EMAIL, GOOD, &code).unwrap();
    c.sign_out();
    assert!(c.sign_in(EMAIL, GOOD, &code).is_err(), "once");
    c.sign_in(EMAIL, GOOD, &backup[0]).unwrap();
    // A code to the mail is proof of the mail already.
    let ticket = c.mail_code(EMAIL).unwrap();
    c.sign_in_by_mail(&ticket, &s.mailed_code(EMAIL, "sign-in code")).unwrap();
    c.sign_out();

    // Eight wrong codes a minute, 20 a day, 60 a week, one of them spent above.
    let tries = |n: usize| (0..n).filter(|_| s.post("/auth/v1/token?grant_type=password", json!({"email": EMAIL, "password": GOOD, "totp": "1"}), "127.0.0.1").0 == 401).count();
    assert_eq!(tries(10), 7);
    s.sql("UPDATE tries SET at = at - 61");
    assert_eq!(tries(10), 8);
    s.sql("UPDATE tries SET at = at - 61");
    assert_eq!(tries(10), 4);
    for _ in 0..2 {
        s.sql("UPDATE tries SET at = at - 86401");
        for _ in 0..3 {
            tries(8);
            s.sql("UPDATE tries SET at = at - 61");
        }
    }
    s.sql("UPDATE tries SET at = at - 86401");
    assert_eq!(tries(3), 0, "60 in the week");
    s.sql("UPDATE tries SET at = at - 604801");
    c.sign_in(EMAIL, GOOD, &backup[1]).unwrap();
    let proof = s.proof(&mut c, EMAIL);
    c.two_step_off("", &proof).unwrap();
    assert_eq!(c.overview().unwrap().step, "");
}

#[test]
fn history_sessions_and_alerts() {
    let Some(s) = Server::start("sessions", &schema()) else { return };
    let mut c = s.device("pc");
    s.join(&mut c, EMAIL);
    let alerts = || s.mails().iter().filter(|m| m.contains("New sign-in")).count();
    let mut phone = s.device("phone");
    phone.sign_in(EMAIL, GOOD, "").unwrap();
    assert_eq!(alerts(), 0, "a new device on a known network");
    let (status, v) = s.post("/auth/v1/token?grant_type=password", json!({"email": EMAIL, "password": GOOD}), "203.0.113.7");
    assert_eq!((status, alerts()), (200, 1));
    let seen = c.overview().unwrap();
    assert!(seen.password && seen.recent.len() == 3);
    assert!(seen.recent.iter().any(|r| r.place == "203.0.113.0/24" && r.how == "password"), "{seen:?}");
    for _ in 0..12 {
        phone.sign_in(EMAIL, GOOD, "").unwrap();
    }
    assert_eq!(c.overview().unwrap().recent.len(), 10);

    // 30 days unused; 180 days however often it is used.
    let ttl = |kind: &str| s.value(&format!("SELECT MAX(expires) - strftime('%s','now') FROM tokens WHERE kind = '{kind}'")).parse::<i64>().unwrap();
    assert!((30 * 86400 - 60..=30 * 86400).contains(&ttl("refresh")));
    let renew = |token: &Value| s.post("/auth/v1/token?grant_type=refresh_token", json!({"refresh_token": token}), "203.0.113.7");
    s.sql("UPDATE sessions SET created = created - 179 * 86400");
    let (status, next) = renew(&v["refresh_token"]);
    assert_eq!(status, 200);
    assert_eq!(renew(&v["refresh_token"]).0, 401, "a used one");
    let left: i64 = s.value("SELECT MIN(expires) - strftime('%s','now') FROM tokens WHERE kind = 'refresh' AND family = (SELECT family FROM sessions ORDER BY seen DESC, created LIMIT 1)").parse().unwrap();
    assert!(left <= 30 * 86400);
    s.sql("UPDATE sessions SET created = created - 2 * 86400");
    assert_eq!(renew(&next["refresh_token"]).0, 401, "181 days");

    // Everywhere means everywhere.
    c.sign_in(EMAIL, GOOD, "").unwrap();
    c.sign_out_everywhere().unwrap();
    assert!(phone.overview().is_err() && c.session.is_none());
    assert_eq!(s.value("SELECT COUNT(*) FROM sessions"), "0");
}

#[test]
fn address_change_and_undo() {
    let Some(s) = Server::start("address", &schema()) else { return };
    let (new, mut c) = ("b@example.com", s.device("pc"));
    s.join(&mut c, EMAIL);
    c.push(&json!({"dark": true})).unwrap();
    assert!(c.change_email(new, "12345678", "").is_err());
    let proof = s.proof(&mut c, EMAIL);
    assert_eq!(c.change_email(new, &proof, "").unwrap(), None);
    let page = s.get(&s.link(new, "Confirm your new"));
    assert!(s.press(&page, "answer=wrong").contains("That is wrong"));
    c.overview().unwrap();
    assert!(s.press(&page, &format!("answer={GOOD}")).contains("Address changed"));
    assert!(c.overview().is_err(), "signed out");
    assert!(c.sign_in(EMAIL, GOOD, "").is_err());
    c.sign_in(new, GOOD, "").unwrap();

    // Whoever holds the new address guards it; the old one still gets the account back.
    let proof = s.proof(&mut c, new);
    c.two_step_by_mail(&proof).unwrap();
    c.sign_out_everywhere().unwrap();
    let undo = s.link(EMAIL, "address was changed");
    let page = s.get(&undo);
    assert!(s.value("SELECT email FROM users") == new, "looking changes nothing");
    assert!(s.press(&page, "").contains("old address is back"));
    assert!(s.get(&undo).contains("has been used"));
    assert_eq!(s.value("SELECT email || mail_step FROM users JOIN security ON user_id = id"), format!("{EMAIL}0"));
    assert!(c.sign_in(EMAIL, GOOD, "").is_err(), "the password is gone");
    let (verifier, challenge) = oauth::pkce().unwrap();
    c.recover(EMAIL, &challenge).unwrap();
    c.exchange(&code_in(&s.get(&s.link(EMAIL, "Reset"))), &verifier).unwrap();

    // Without a password the page asks for the number the app shows.
    let proof = s.proof(&mut c, EMAIL);
    let number = c.change_email(new, &proof, "").unwrap().unwrap();
    let page = s.get(&s.link(new, "Confirm your new"));
    assert!(s.press(&page, "answer=00000000").contains("That is wrong"));
    assert!(s.press(&page, &format!("answer={number}")).contains("Address changed"));
    let ticket = c.mail_code(new).unwrap();
    c.sign_in_by_mail(&ticket, &s.mailed_code(new, "sign-in code")).unwrap();
    c.set_password(OTHER, "").unwrap();
    assert_eq!(c.pull().unwrap().unwrap().0["dark"], true, "the data stayed");
    // An older session has to type the password now.
    s.sql("UPDATE sessions SET created = created - 901");
    assert!(c.set_password(GOOD, "").is_err() && c.set_password(GOOD, "wrong").is_err());
    c.set_password(GOOD, OTHER).unwrap();
    // The undo link ends after 7 days.
    s.sql("UPDATE tokens SET expires = expires - 7 * 86400 WHERE kind = 'undo'");
    assert!(s.get(&s.link(EMAIL, "address was changed")).contains("too old"));
}

#[test]
fn delete_waits_thirty_days() {
    let Some(s) = Server::start("delete", &schema()) else { return };
    let mut c = s.device("pc");
    s.join(&mut c, EMAIL);
    c.push(&json!({"dark": true})).unwrap();
    assert!(c.delete_account("", "").is_err() && c.session.is_some());
    let proof = s.proof(&mut c, EMAIL);
    c.delete_account(&proof, "").unwrap();
    assert!(c.session.is_none());
    assert!(c.sign_in(EMAIL, GOOD, "").unwrap().contains("will not be deleted"));
    assert_eq!(c.pull().unwrap().unwrap().0["dark"], true);
    let proof = s.proof(&mut c, EMAIL);
    c.delete_account(&proof, "").unwrap();
    s.sql("UPDATE security SET delete_at = delete_at - 29 * 86400");
    c.providers().unwrap();
    assert_eq!(s.value("SELECT COUNT(*) FROM users"), "1");
    s.sql("UPDATE security SET delete_at = delete_at - 86401");
    assert!(c.sign_in(EMAIL, GOOD, "").is_err());
    for table in ["users", "tokens", "settings", "relay", "sessions", "signins", "security"] {
        assert_eq!(s.value(&format!("SELECT COUNT(*) FROM {table}")), "0", "{table}");
    }
}

/// A Google or GitHub account without one here: the page asks for age and terms.
#[test]
fn provider_sign_up_asks_age() {
    let Some(s) = Server::start("provider", &schema()) else { return };
    let (verifier, challenge) = oauth::pkce().unwrap();
    s.get("/auth/v1/settings");
    let page = |email: &str| {
        let data = json!({"email": email, "how": "github", "redirect": "http://127.0.0.1:53682/callback", "challenge": challenge}).to_string();
        s.sql(&format!("INSERT OR REPLACE INTO tokens (hash, user_id, kind, family, data, expires) VALUES ('{}', NULL, 'adult', '', '{data}', 9999999999)", oauth::fingerprint("t")));
        format!("action=\"{}/auth/v1/adult\" name=\"token\" value=\"t\"", s.base)
    };
    assert!(s.press(&page("kid@example.com"), "birth=2015-01-01&terms=1").contains("18 or older"));
    assert!(s.press(&page(EMAIL), "birth=1990-01-01").contains("Accept the terms"));
    assert_eq!(s.value("SELECT COUNT(*) FROM users"), "0");
    let mut c = s.device("pc");
    c.exchange(&code_in(&s.press(&page(EMAIL), "birth=1990-01-01&terms=1")), &verifier).unwrap();
    assert!(!c.overview().unwrap().password);
}

/// The live database as it is now, with the new server put over it, and the app people have.
#[test]
fn upgrades_a_server_in_use() {
    let Some(s) = Server::start("upgrade", FIRST_SCHEMA) else { return };
    let secret = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let hash = |t: &str| php("echo hash('sha256', $argv[1]);", &[t]);
    let pw = php("echo password_hash('short-pw', PASSWORD_DEFAULT);", &[]);
    s.sql(&format!(
        "INSERT INTO users (id, email, password_hash, confirmed) VALUES ('u1', 'old@example.com', '{pw}', 1);
         INSERT INTO users (id, email, password_hash, confirmed, totp_secret, totp_on, backup_codes) VALUES ('u2', 'two@example.com', '{pw}', 1, '{secret}', 1, '[\"{}\"]');
         INSERT INTO settings VALUES ('u1', '{{\"dark\":true}}', 'x');
         INSERT INTO tokens VALUES ('{}', 'u1', 'refresh', 'f1', '[]', strftime('%s','now') + 50 * 86400);
         INSERT INTO tokens VALUES ('{}', 'u1', 'access', 'f1', '[]', strftime('%s','now') + 3000);",
        hash("backupcode"), hash("r"), hash("a")
    ));
    // The app people have: an 8-letter password and no device header.
    let sign = |email: &str, totp: &str| s.post("/auth/v1/token?grant_type=password", json!({"email": email, "password": "short-pw", "totp": totp}), "198.51.100.1");
    assert_eq!(sign("old@example.com", "").0, 200);
    let (status, v) = sign("two@example.com", "");
    assert_eq!((status, v["error_code"].as_str()), (401, Some("mfa_required")));
    assert_eq!(s.value("SELECT LENGTH(totp_secret) FROM users WHERE id = 'u2'"), "64", "encrypted on the way");
    assert_eq!(sign("two@example.com", &code(secret, 0)).0, 200);
    assert_eq!(sign("two@example.com", "backupcode").0, 200);
    // It stays signed in, and its session goes on.
    let (status, v) = s.post("/auth/v1/token?grant_type=refresh_token", json!({"refresh_token": "r"}), "198.51.100.1");
    assert_eq!(status, 200, "{v}");
    let all = s.send("GET", "/rest/v1/settings?select=data", &format!("text/plain\r\nAuthorization: Bearer {}", v["access_token"].as_str().unwrap()), "", "198.51.100.1");
    assert!(all.contains("\"dark\":true"), "{all}");
    assert_eq!(s.value("SELECT COUNT(*) FROM users"), "2");
    // By hand, over a database in use, schema.sql does no harm either.
    s.sql(&schema());
    assert_eq!(s.value("SELECT COUNT(*) FROM users"), "2");
}

/// The tables the server adds by itself are those of schema.sql.
#[test]
fn both_schemas_agree() {
    let flat = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").replace("( ", "(").replace(" )", ")");
    let (file, lib) = (flat(&schema()), std::fs::read_to_string(Path::new("server/api/lib.php")).unwrap());
    let tables: Vec<_> = lib.lines().filter_map(|l| l.trim().strip_prefix('\'')?.strip_suffix("',")).filter(|l| l.starts_with("CREATE TABLE")).collect();
    assert_eq!(tables.len(), 5);
    for t in tables {
        assert!(file.contains(t), "{t}");
    }
}
