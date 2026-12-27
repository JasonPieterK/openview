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

fn get(name: &str) -> Result<Vec<u8>, String> {
    let mut r = agent().get(&format!("{}/{name}", base())).call().map_err(|e| e.to_string())?;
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
    read(&get("update.json")?, &get("update.json.sig")?, &key, env!("CARGO_PKG_VERSION"))
}

/// Fetch the file into `dir`; `progress` hears 0 to 1. A wrong hash leaves nothing behind.
pub fn download(release: &Release, dir: &Path, progress: &mut dyn FnMut(f32)) -> Result<PathBuf, String> {
    let file = release.file().ok_or("Nothing for this device.")?;
    let mut r = agent().get(&format!("{}/{}", base(), file.file)).call().map_err(|e| e.to_string())?;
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
