//! The app's own account client against the PHP server in `server/`, on SQLite.
//! Skipped where PHP is not installed.

use openview::cloud::{Client, NEEDS_CODE};
use openview::oauth;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

/// A bare GET that does not follow redirects; returns headers and body.
fn get(port: u16, path: &str) -> String {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
    let mut all = String::new();
    s.read_to_string(&mut all).unwrap();
    all
}

/// The six digits an authenticator app would show, worked out by PHP's own functions.
fn code(secret: &str, step_shift: i64) -> String {
    let script = format!(
        "$s=file_get_contents('server/api/index.php'); $a=strpos($s,'const B32'); $b=strpos($s,'/** A current code'); eval(substr($s,$a,$b-$a)); echo totp('{secret}', intdiv(time(),30)+({step_shift}));"
    );
    String::from_utf8(Command::new("php").args(["-r", &script]).output().unwrap().stdout).unwrap()
}

struct Server(std::process::Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn accounts_sync_and_two_step() {
    if Command::new("php").arg("-v").stdout(Stdio::null()).status().is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("openview-server-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (db, mail, config) = (dir.join("db.sqlite"), dir.join("mail.log"), dir.join("config.php"));
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}");
    std::fs::write(&config, format!("<?php return ['dsn'=>'sqlite:{}','url'=>'{base}','mail_from'=>'a@b.c','mail_log'=>'{}','google_id'=>'web-id','google_secret'=>'x','google_also'=>[],'github_id'=>'','github_secret'=>''];", db.display(), mail.display())).unwrap();
    let schema = format!("$d=new PDO('sqlite:{}'); $d->exec(file_get_contents('server/schema.sql'));", db.display());
    assert!(Command::new("php").args(["-r", &schema]).status().unwrap().success());
    let _server = Server(Command::new("php").args(["-S", &format!("127.0.0.1:{port}"), "server/api/index.php"]).env("OPENVIEW_CONFIG", &config).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    let mut c = Client::new(&base, dir.join("account.json"));
    assert_eq!(c.providers().unwrap(), (true, false, true));
    assert_eq!(c.google_client_id().as_deref(), Some("web-id"));
    let (verifier, challenge) = oauth::pkce().unwrap();
    assert!(!c.sign_up("A@Example.com", "password-1", &challenge).unwrap(), "no session before the mail is confirmed");
    assert!(c.sign_in("a@example.com", "password-1", "").is_err());
    let link = std::fs::read_to_string(&mail).unwrap();
    let link = link.lines().find(|l| l.starts_with(&base)).unwrap().trim_start_matches(&base);
    let answer = get(port, link);
    let code_back = answer.split("?code=").nth(1).unwrap().split_whitespace().next().unwrap();
    c.exchange(code_back, &verifier).unwrap();
    assert!(get(port, link).contains("has been used"));

    // Settings travel, and only with the account that owns them.
    assert!(c.pull().unwrap().is_none());
    c.push(&serde_json::json!({"dark": false, "empty": {}})).unwrap();
    assert_eq!(c.pull().unwrap().unwrap().0["dark"], false);

    // Two-step: on, then asked for at sign-in, and each code once.
    assert!(!c.two_step_on().unwrap());
    let secret = c.two_step_start().unwrap();
    let backup = c.two_step_confirm(&code(&secret, -1)).unwrap();
    assert_eq!(backup.len(), 8);
    c.sign_out();
    assert_eq!(c.sign_in("a@example.com", "password-1", "").unwrap_err(), NEEDS_CODE);
    assert_eq!(c.sign_in("a@example.com", "password-1", &code(&secret, -1)).unwrap_err(), NEEDS_CODE, "a used code");
    c.sign_in("a@example.com", "password-1", &code(&secret, 0)).unwrap();
    c.sign_out();
    c.sign_in("a@example.com", "password-1", &backup[0]).unwrap();
    c.two_step_off(&backup[1]).unwrap();
    c.set_password("password-2").unwrap();
    c.sign_out();
    assert!(c.sign_in("a@example.com", "password-1", "").is_err());
    c.sign_in("a@example.com", "password-2", "").unwrap();
    let _ = std::fs::remove_dir_all(dir);
}
