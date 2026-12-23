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
