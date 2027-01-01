//! Sign-in through the browser (Google, GitHub, password reset) with PKCE: the server
//! sends a one-time code back to this computer, useless without the secret kept here.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Fixed so that it can be on the server's allowed list.
pub const PORT: u16 = 53682;

pub fn redirect() -> String {
    format!("http://127.0.0.1:{PORT}/callback")
}

/// OpenView's own Google "Desktop app" client, given at build time. Google's screen then
/// names OpenView instead of the account server. Until both are set, Google sign-in goes
/// through the account server as before.
pub const GOOGLE_CLIENT_ID: &str = match option_env!("OPENVIEW_GOOGLE_CLIENT_ID") {
    Some(v) => v,
    None => "REPLACE_ME_GOOGLE_CLIENT_ID",
};
/// Google does not treat a desktop client's secret as confidential, but it stays out of the code.
pub const GOOGLE_CLIENT_SECRET: &str = match option_env!("OPENVIEW_GOOGLE_CLIENT_SECRET") {
    Some(v) => v,
    None => "REPLACE_ME_GOOGLE_CLIENT_SECRET",
};
pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// Google allows this flow for computers, not for phone apps.
pub fn google_direct() -> bool {
    let set = |v: &str| !v.is_empty() && !v.starts_with("REPLACE_ME");
    !cfg!(target_os = "android") && set(GOOGLE_CLIENT_ID) && set(GOOGLE_CLIENT_SECRET)
}

/// What Google is told of a nonce; the account server gets the nonce itself and compares.
pub fn fingerprint(nonce: &str) -> String {
    Sha256::digest(nonce.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The page to open. `nonce` is the secret whose fingerprint Google puts in its answer,
/// so that answer is good for this sign-in only.
pub fn google_url(client_id: &str, challenge: &str, nonce: &str) -> String {
    let fingerprint = fingerprint(nonce);
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={client_id}&redirect_uri={}&response_type=code&scope=openid%20email%20profile&prompt=select_account&code_challenge={challenge}&code_challenge_method=S256&nonce={fingerprint}",
        redirect()
    )
}

/// (verifier, challenge).
pub fn pkce() -> Option<(String, String)> {
    let mut raw = [0u8; 48];
    getrandom::fill(&mut raw).ok()?;
    let verifier = URL_SAFE_NO_PAD.encode(raw);
    let challenge = challenge(&verifier);
    Some((verifier, challenge))
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok())).flatten();
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(if b[i] == b'+' { b' ' } else { b[i] });
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The code, or the server's reason, from the first line of the browser's request.
fn answer(line: &str) -> Option<Result<String, String>> {
    let target = line.split_whitespace().nth(1)?;
    let query = target.strip_prefix("/callback?")?;
    let get = |name: &str| query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('=')).map(unescape);
    match get("code") {
        Some(code) => Some(Ok(code)),
        None => get("error_description").or_else(|| get("error")).map(Err),
    }
}

pub struct Waiting(TcpListener);

/// Listen before the browser opens, so that a fast answer is not lost.
pub fn listen(port: u16) -> Result<Waiting, String> {
    let l = TcpListener::bind(("127.0.0.1", port)).map_err(|_| "another sign-in is still open; finish it or restart OpenView".to_string())?;
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    Ok(Waiting(l))
}

impl Waiting {
    pub fn port(&self) -> u16 {
        self.0.local_addr().map_or(0, |a| a.port())
    }

    pub fn code(self, patience: Duration) -> Result<String, String> {
        self.code_unless(patience, &AtomicBool::new(false))
    }

    /// As `code`, but gives up (and frees the port) when `stop` is set.
    pub fn code_unless(self, patience: Duration, stop: &AtomicBool) -> Result<String, String> {
        let until = Instant::now() + patience;
        while Instant::now() < until && !stop.load(Ordering::Relaxed) {
            let Ok((stream, _)) = self.0.accept() else {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut line = String::new();
            if BufReader::new((&stream).take(8192)).read_line(&mut line).is_err() {
                continue;
            }
            let got = answer(&line);
            let text = match &got {
                Some(Ok(_)) => "Signed in. You can close this tab and go back to OpenView.",
                Some(Err(_)) => "That did not work. Go back to OpenView to see why.",
                None => "",
            };
            let page = format!("<!doctype html><meta charset=utf-8><title>OpenView</title><body style=\"font:18px system-ui;margin:15vh auto;max-width:30em;text-align:center\">{text}");
            let _ = write!(&stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
            // Anything else, such as the browser asking for an icon, is not the answer.
            if let Some(got) = got {
                return got;
            }
        }
        Err("no answer from the browser in time".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_matches_the_standard_example() {
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn takes_only_the_callback() {
        let w = listen(0).unwrap();
        let port = w.port();
        let browser = std::thread::spawn(move || {
            for target in ["/favicon.ico", "/callback?code=abc%2D1"] {
                let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                write!(s, "GET {target} HTTP/1.1\r\n\r\n").unwrap();
                let _ = s.read_to_end(&mut Vec::new());
            }
        });
        assert_eq!(w.code(Duration::from_secs(10)).unwrap(), "abc-1");
        browser.join().unwrap();
        assert_eq!(answer("GET /callback?error=x&error_description=not+enabled HTTP/1.1"), Some(Err("not enabled".into())));
    }
}
