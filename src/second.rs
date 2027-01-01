//! The rate behind the second currency: asked once in a while off the drawing thread, and the
//! last one kept on disk, so that it shows without a connection too.

use super::*;
use std::sync::mpsc::{channel, Receiver};

/// How long a rate is used before the next one is asked for.
const FRESH: Duration = Duration::from_secs(6 * 3600);
const AGAIN: Duration = Duration::from_secs(5 * 60);

#[derive(Default, serde::Serialize, serde::Deserialize, Clone)]
pub(super) struct Rate {
    from: String,
    to: String,
    pub rate: f64,
    pub day: String,
}

#[derive(Default)]
pub(super) struct Second {
    pub known: Option<Rate>,
    asked: Option<(String, String, Instant)>,
    coming: Option<Receiver<Option<Rate>>>,
    read: bool,
    pub failed: bool,
}

fn file() -> PathBuf {
    std::env::var_os("OPENVIEW_STATE").map(PathBuf::from).unwrap_or_else(State::path).with_file_name("rate.json")
}

impl App {
    /// Hand the conversion for this frame to whatever writes money.
    pub(super) fn second_currency(&mut self, ctx: &egui::Context) {
        let from = self.trade.account.as_ref().map(|a| a.currency.clone()).unwrap_or_default();
        let to = self.state.second_currency.clone();
        if from.is_empty() || to.is_empty() {
            openview::convert::set(None);
            return;
        }
        if self.state.second_rate > 0.0 {
            openview::convert::set(Some((&from, &to, self.state.second_rate)));
            return;
        }
        let s = &mut self.second;
        if !std::mem::replace(&mut s.read, true) {
            s.known = std::fs::read(file()).ok().and_then(|t| serde_json::from_slice(&t).ok());
        }
        if let Some(answer) = s.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            s.coming = None;
            s.failed = answer.is_none();
            if let Some(r) = answer {
                let _ = std::fs::write(file(), serde_json::to_vec(&r).unwrap_or_default());
                s.known = Some(r);
            }
        }
        let have = s.known.as_ref().filter(|r| r.from == from && r.to == to);
        openview::convert::set(have.map(|r| (from.as_str(), to.as_str(), r.rate)));
        let wait = if have.is_some() && !s.failed { FRESH } else { AGAIN };
        let due = s.asked.as_ref().is_none_or(|(f, t, at)| (f, t) != (&from, &to) || at.elapsed() >= wait);
        if due && s.coming.is_none() && self.account.is_some() {
            s.asked = Some((from.clone(), to.clone(), Instant::now()));
            let (tx, rx) = channel();
            s.coming = Some(rx);
            let again = ctx.clone();
            std::thread::spawn(move || {
                let got = openview::convert::fetch(&from, &to).ok().map(|(rate, day)| Rate { from, to, rate, day });
                let _ = tx.send(got);
                again.request_repaint();
            });
        }
    }
}
