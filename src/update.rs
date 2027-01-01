//! Newer versions: a small signed list on GitHub Releases, then the file it names.
//! Nothing runs unless the signature and the file's hash both match.

use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Written by `scripts/release.sh keys`. Until then there is nothing to trust, so no check runs.
const PUBLIC_KEY: &str = include_str!("update_key.pub");
const FROM: &str = "https://github.com/JasonPieterK/openview/releases/latest/download";

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct File {
    pub file: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Release {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    windows: Option<File>,
    android: Option<File>,
}

impl Release {
    /// The file for this kind of device.
    pub fn file(&self) -> Option<&File> {
        if cfg!(target_os = "android") { self.android.as_ref() } else { self.windows.as_ref() }
    }
}

/// The key built into this app; `None` while it is still the placeholder.
pub fn key() -> Option<VerifyingKey> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(PUBLIC_KEY.trim()).ok()?;
    VerifyingKey::from_bytes(&bytes.try_into().ok()?).ok()
}

fn base() -> String {
    std::env::var("OPENVIEW_TEST_UPDATES").unwrap_or_else(|_| FROM.into())
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_connect(Some(std::time::Duration::from_secs(8))).tls_config(crate::feed::tls()).build().into()
}

fn get(base: &str, name: &str) -> Result<Vec<u8>, String> {
    let mut r = agent().get(&format!("{base}/{name}")).call().map_err(|e| e.to_string())?;
    r.body_mut().with_config().limit(1 << 20).read_to_vec().map_err(|e| e.to_string())
}

fn numbers(v: &str) -> [u64; 3] {
    let mut n = v.trim().trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0));
    [0, 1, 2].map(|_| n.next().unwrap_or(0))
}

/// The list, if `signature` (base64) is this key's and it names a version above `have`.
pub fn read(list: &[u8], signature: &[u8], key: &VerifyingKey, have: &str) -> Result<Option<Release>, String> {
    let bad = "The update list is not signed by this app's key.";
    let sig = base64::engine::general_purpose::STANDARD.decode(String::from_utf8_lossy(signature).trim()).map_err(|_| bad)?;
    let sig = Signature::from_slice(&sig).map_err(|_| bad)?;
    key.verify(list, &sig).map_err(|_| bad)?;
    let found: Release = serde_json::from_slice(list).map_err(|e| e.to_string())?;
    // A plain name only: it becomes part of a path and an address.
    let plain = |f: &File| !f.file.is_empty() && f.file.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) && !f.file.starts_with('.');
    if found.windows.iter().chain(&found.android).any(|f| !plain(f)) {
        return Err("The update list names a strange file.".into());
    }
    Ok((numbers(&found.version) > numbers(have) && found.file().is_some()).then_some(found))
}

pub fn check() -> Result<Option<Release>, String> {
    let key = key().ok_or("Updates are not set up in this build.")?;
    look(&base(), &key, env!("CARGO_PKG_VERSION"))
}

fn look(base: &str, key: &VerifyingKey, have: &str) -> Result<Option<Release>, String> {
    read(&get(base, "update.json")?, &get(base, "update.json.sig")?, key, have)
}

/// Fetch the file into `dir`; `progress` hears 0 to 1. A wrong hash leaves nothing behind.
pub fn download(release: &Release, dir: &Path, progress: &mut dyn FnMut(f32)) -> Result<PathBuf, String> {
    fetch(&base(), release, dir, progress)
}

fn fetch(base: &str, release: &Release, dir: &Path, progress: &mut dyn FnMut(f32)) -> Result<PathBuf, String> {
    let file = release.file().ok_or("Nothing for this device.")?;
    let mut r = agent().get(&format!("{base}/{}", file.file)).call().map_err(|e| e.to_string())?;
    let total: f32 = r.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(0.0);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(&file.file);
    let mut out = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut body = r.body_mut().with_config().limit(400 << 20).reader();
    let (mut hash, mut chunk, mut got) = (Sha256::new(), vec![0u8; 65536], 0usize);
    loop {
        let n = body.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&chunk[..n]);
        out.write_all(&chunk[..n]).map_err(|e| e.to_string())?;
        got += n;
        if total > 0.0 {
            progress((got as f32 / total).min(1.0));
        }
    }
    let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !hex.eq_ignore_ascii_case(file.sha256.trim()) {
        drop(out);
        let _ = std::fs::remove_file(&path);
        return Err("The download does not match its checksum, so it was deleted.".into());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    /// The files of `dir` at a local address, as GitHub would give them out.
    #[cfg(target_os = "linux")]
    fn serve(dir: PathBuf) -> String {
        use std::io::{BufRead, BufReader};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut lines = BufReader::new(s.try_clone().unwrap()).lines().map_while(Result::ok);
                let name = lines.next().and_then(|l| l.split(' ').nth(1).map(|p| p.trim_start_matches('/').to_string())).unwrap_or_default();
                lines.take_while(|l| !l.is_empty()).for_each(drop);
                let _ = match std::fs::read(dir.join(name)) {
                    Ok(body) => write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).and_then(|_| s.write_all(&body)),
                    Err(_) => write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                };
            }
        });
        at
    }

    /// What `scripts/release.sh publish` signs, without an APK, is what the app finds, checks
    /// and downloads. The key is this test's own.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_release_made_by_the_script_reaches_the_app() {
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let dir = std::env::temp_dir().join(format!("openview-release-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let secret = SigningKey::from_bytes(&[7; 32]);
        let mut der = vec![0x30, 0x2e, 2, 1, 0, 0x30, 5, 6, 3, 0x2b, 0x65, 0x70, 4, 0x22, 4, 0x20];
        der.extend([7; 32]);
        std::fs::write(dir.join("update.pem"), format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", b64(&der))).unwrap();
        std::fs::write(dir.join("ours.pub"), b64(secret.verifying_key().as_bytes())).unwrap();
        std::fs::write(dir.join("other.pub"), b64(SigningKey::from_bytes(&[8; 32]).verifying_key().as_bytes())).unwrap();
        let setup: Vec<u8> = (0..300_000u32).map(|k| (k % 251) as u8).collect();
        std::fs::write(dir.join("New Setup.exe"), &setup).unwrap();
        let publish = |public: &str| {
            let got = std::process::Command::new("bash")
                .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/release.sh"))
                .arg("publish")
                .arg(dir.join("New Setup.exe"))
                .arg("Faster \"charts\"\nNew tags")
                .envs([("DRY_RUN", "1"), ("APKSIGNER", "/nowhere/apksigner")])
                .env("TMPDIR", &dir)
                .env("OPENVIEW_KEYS", &dir)
                .env("OPENVIEW_PUBLIC_KEY", dir.join(public))
                .output()
                .unwrap();
            (got.status.success(), String::from_utf8_lossy(&got.stdout).trim().to_string())
        };
        let (ok, said) = publish("other.pub");
        assert!(!ok && said.contains("is not the one that signed"), "{said}");
        let (ok, said) = publish("ours.pub");
        assert!(ok, "{said}");
        let out = PathBuf::from(said.strip_prefix("Signed, not published: ").unwrap());
        assert!(!out.join("OpenView.apk").exists());
        let (at, key) = (serve(out.clone()), secret.verifying_key());
        let found = look(&at, &key, "0.0.9").unwrap().expect("a newer version");
        assert_eq!((found.version.as_str(), found.notes.as_str()), (env!("CARGO_PKG_VERSION"), "Faster charts\nNew tags"));
        assert!(found.android.is_none());
        assert_eq!(look(&at, &key, env!("CARGO_PKG_VERSION")).unwrap(), None, "not offered to who has it");
        let mut last = 0.0;
        let got = fetch(&at, &found, &dir.join("got"), &mut |p| last = p).unwrap();
        assert_eq!((std::fs::read(&got).unwrap() == setup, last), (true, 1.0));
        // Changed on the way: nothing stays, nothing runs.
        std::fs::write(out.join("OpenView-Setup.exe"), b"something else").unwrap();
        assert!(fetch(&at, &found, &dir.join("got"), &mut |_| ()).unwrap_err().contains("checksum"));
        assert!(!got.exists());
        std::fs::write(out.join("update.json"), std::fs::read_to_string(out.join("update.json")).unwrap().replace("Faster", "Slower")).unwrap();
        assert!(look(&at, &key, "0.0.9").unwrap_err().contains("not signed"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_signed_newer_list_counts() {
        let secret = SigningKey::from_bytes(&[7; 32]);
        let key = secret.verifying_key();
        let sign = |list: &[u8]| base64::engine::general_purpose::STANDARD.encode(secret.sign(list).to_bytes()).into_bytes();
        let list = br#"{"version":"0.2.0","windows":{"file":"OpenView-Setup.exe","sha256":"ab"},"android":{"file":"OpenView.apk","sha256":"ab"}}"#;
        assert_eq!(read(list, &sign(list), &key, "0.1.9").unwrap().unwrap().version, "0.2.0");
        assert_eq!(read(list, &sign(list), &key, "0.2.0").unwrap(), None);
        assert!(read(list, &sign(b"other"), &key, "0.1.0").is_err());
        let sneaky = br#"{"version":"9.0.0","windows":{"file":"../x.exe","sha256":"ab"}}"#;
        assert!(read(sneaky, &sign(sneaky), &key, "0.1.0").is_err());
    }
}
