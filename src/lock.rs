//! The child lock: a PIN kept as a salted hash in `lock.json`, next to the settings and never
//! synced. It keeps a child or a passer-by out of the app; it does not encrypt anything.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Hashes for one try: nothing to a person, much to someone trying every PIN against the file.
const ROUNDS: u32 = 100_000;
pub const SHORTEST: usize = 4;
pub const LONGEST: usize = 8;
/// Wrong tries before each further one has to wait.
const FREE: u32 = 3;
const LONGEST_WAIT: i64 = 15 * 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    salt: String,
    hash: String,
    rounds: u32,
    locked: bool,
    /// Wrong tries in a row, and the time before which no other counts. Kept in the file, so
    /// that a restart does not start them afresh.
    wrong: u32,
    wait_until: i64,
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Right,
    Wrong,
    /// Too many wrong tries: seconds left.
    Wait(i64),
}

#[derive(Default)]
pub struct Lock {
    path: PathBuf,
    saved: Saved,
}

fn hash(salt: &str, pin: &str, rounds: u32) -> String {
    let mut h = Sha256::digest(format!("{salt}:{pin}").as_bytes());
    for _ in 1..rounds {
        h = Sha256::new().chain_update(h).chain_update(salt).chain_update(pin).finalize();
    }
    h.iter().map(|b| format!("{b:02x}")).collect()
}

/// Four to eight digits.
pub fn valid(pin: &str) -> bool {
    (SHORTEST..=LONGEST).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Seconds to wait after this many wrong tries in a row.
fn wait(wrong: u32) -> i64 {
    if wrong < FREE { 0 } else { (30 << (wrong - FREE).min(10)).min(LONGEST_WAIT) }
}

impl Lock {
    /// The lock beside `state`. No file, or one with no PIN in it: no lock.
    pub fn load(state: &Path) -> Lock {
        let path = state.with_file_name("lock.json");
        let mut saved: Saved = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if saved.hash.is_empty() || saved.salt.is_empty() || saved.rounds == 0 {
            saved = Saved::default();
        }
        // A file edited by hand must not hold up the window for minutes.
        saved.rounds = saved.rounds.min(10 * ROUNDS);
        Lock { path, saved }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn has_pin(&self) -> bool {
        !self.saved.hash.is_empty()
    }

    pub fn on(&self) -> bool {
        self.saved.locked
    }

    fn save(&self) -> Result<(), String> {
        let write = || {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = self.path.with_extension("tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&self.saved)?)?;
            std::fs::rename(tmp, &self.path)
        };
        write().map_err(|e: std::io::Error| e.to_string())
    }

    /// Only the hash is kept. A PIN that cannot be saved is not set.
    pub fn set_pin(&mut self, pin: &str) -> Result<(), String> {
        if !valid(pin) {
            return Err(format!("A PIN has {SHORTEST} to {LONGEST} digits."));
        }
        let mut salt = [0u8; 16];
        getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
        let salt: String = salt.iter().map(|b| format!("{b:02x}")).collect();
        let hash = hash(&salt, pin, ROUNDS);
        let before = std::mem::replace(&mut self.saved, Saved { salt, hash, rounds: ROUNDS, ..Saved::default() });
        self.save().inspect_err(|_| self.saved = before)
    }

    /// Needs a PIN. An error says it is locked now, but would not be after a restart.
    pub fn lock(&mut self) -> Result<(), String> {
        if !self.has_pin() {
            return Err("Set a PIN first.".into());
        }
        self.saved.locked = true;
        self.save()
    }

    /// Seconds before another try counts.
    pub fn waits(&self, now: i64) -> i64 {
        // A clock that was set back does not make it longer than it ever is.
        (self.saved.wait_until - now).clamp(0, wait(self.saved.wrong))
    }

    /// Check a PIN at `now` (unix seconds); wrong ones are counted.
    pub fn check(&mut self, pin: &str, now: i64) -> Answer {
        let left = self.waits(now);
        if left > 0 {
            return Answer::Wait(left);
        }
        let right = self.has_pin() && hash(&self.saved.salt, pin, self.saved.rounds) == self.saved.hash;
        self.saved.wrong = if right { 0 } else { self.saved.wrong.saturating_add(1) };
        let hold = wait(self.saved.wrong);
        self.saved.wait_until = if hold > 0 { now + hold } else { 0 };
        let _ = self.save();
        match (right, hold) {
            (true, _) => Answer::Right,
            (_, 0) => Answer::Wrong,
            _ => Answer::Wait(hold),
        }
    }

    /// The PIN opens it.
    pub fn unlock(&mut self, pin: &str, now: i64) -> Answer {
        let answer = self.check(pin, now);
        if answer == Answer::Right {
            self.saved.locked = false;
            let _ = self.save();
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openview-lock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("state.json")
    }

    #[test]
    fn only_the_salted_hash_is_kept_and_the_pin_opens_it_after_a_restart() {
        let state = place("pin");
        let mut l = Lock::load(&state);
        assert!(!l.has_pin() && !l.on() && l.lock().is_err());
        assert!(["123", "123456789", "12a4", ""].iter().all(|p| l.set_pin(p).is_err()));
        l.set_pin("4821").unwrap();
        let first = l.saved.hash.clone();
        l.set_pin("4821").unwrap();
        assert_ne!(first, l.saved.hash, "another salt each time");
        l.lock().unwrap();
        let text = std::fs::read_to_string(l.path()).unwrap();
        assert!(!text.contains("4821") && text.contains(&l.saved.hash));
        let mut again = Lock::load(&state);
        assert!(again.on());
        assert_eq!(again.unlock("4822", 100), Answer::Wrong);
        assert!(again.on());
        assert_eq!(again.unlock("4821", 100), Answer::Right);
        assert!(!again.on() && !Lock::load(&state).on() && Lock::load(&state).has_pin());
        // Forgotten: without the file there is no lock.
        std::fs::remove_file(again.path()).unwrap();
        assert!(!Lock::load(&state).has_pin());
        std::fs::write(again.path(), "{nonsense").unwrap();
        assert!(!Lock::load(&state).on());
        let _ = std::fs::remove_dir_all(state.parent().unwrap());
    }

    #[test]
    fn wrong_tries_wait_longer_and_longer_also_after_a_restart() {
        let state = place("wait");
        let mut l = Lock::load(&state);
        l.set_pin("1234").unwrap();
        l.saved.rounds = 1;
        l.saved.hash = hash(&l.saved.salt, "1234", 1);
        l.lock().unwrap();
        assert_eq!([l.unlock("0000", 0), l.unlock("0001", 0), l.unlock("0002", 0)], [Answer::Wrong, Answer::Wrong, Answer::Wait(30)]);
        let mut l = Lock::load(&state);
        assert_eq!(l.unlock("1234", 29), Answer::Wait(1), "not even the right one");
        assert_eq!(l.unlock("0003", 30), Answer::Wait(60));
        assert_eq!(l.waits(-1_000_000), 60, "a clock set back does not lock for ever");
        assert_eq!(l.unlock("1234", 90), Answer::Right);
        assert_eq!((wait(2), wait(5), wait(40)), (0, 120, LONGEST_WAIT));
        let _ = std::fs::remove_dir_all(state.parent().unwrap());
    }
}
