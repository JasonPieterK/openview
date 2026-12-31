//! Changing the MetaTrader account from inside the app, on this PC or from the phone.
//! OpenView keeps only account numbers and server names; MetaTrader keeps the passwords.

use super::*;

/// Accounts remembered, the newest first.
const KEPT: usize = 12;

#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq)]
pub(crate) struct Known {
    pub login: u64,
    pub server: String,
}

#[derive(Default)]
pub(crate) struct Switching {
    pub open: bool,
    /// What is typed for another account: number, server, password.
    typed: [String; 3],
    /// Why the last change was not made.
    error: String,
    /// The terminal has been asked and has not answered.
    waiting: bool,
    /// PC: the phone's request being done, the last one seen, and the answer for it.
    pub phone: Option<u64>,
    pub asked: u64,
    pub answer: Option<(u64, bool, String)>,
    /// Phone: what the PC last told, and the change still waited for.
    pub pc: Option<openview::cloud::PcAccount>,
    pub pending: Option<(u64, u64, Instant)>,
}

/// Remember an account the terminal is on.
pub(crate) fn remember(all: &mut Vec<Known>, login: u64, server: &str) {
    if login == 0 || all.first().is_some_and(|k| k.login == login && k.server == server) {
        return;
    }
    let new = Known { login, server: server.to_string() };
    if all.contains(&new) {
        return;
    }
    all.insert(0, new);
    all.truncate(KEPT);
}

impl App {
    /// Ask the terminal for another account. An empty password uses the one it has saved.
    pub(crate) fn switch_account(&mut self, login: u64, server: &str, password: &str) -> Result<(), &'static str> {
        if self.trade.busy() {
            return Err("Wait until the orders on their way are answered.");
        }
        // The switches and the lock as they are now.
        self.feeds.guard(self.trade.gate());
        self.feeds.login(login, server, password)?;
        self.switching.waiting = true;
        self.switching.error.clear();
        Ok(())
    }

    /// The terminal's answer.
    pub(super) fn logged_in(&mut self, ok: bool, why: String) {
        self.switching.waiting = false;
        if let Some(id) = self.switching.phone.take() {
            self.switching.answer = Some((id, ok, why.clone()));
        }
        if ok {
            self.switching.typed = Default::default();
            self.switching.open = false;
        } else {
            self.switching.error = why.clone();
            self.toast = Some((why, Instant::now()));
        }
    }

    /// Phone: take what the PC told, so that the dashboard and the chart show its account.
    pub(super) fn pc_told(&mut self, pc: Option<openview::cloud::PcAccount>) {
        let account = pc.as_ref().and_then(|p| p.account.clone());
        // Read only: nothing on this device may act on it.
        self.trade.account = account.map(|a| openview::mt5::Account { trade_allowed: false, ..a });
        self.trade.positions = pc.as_ref().map_or_else(Vec::new, |p| p.positions.clone());
        if let Some((id, login, since)) = self.switching.pending {
            match pc.as_ref().and_then(|p| p.switched.clone()).filter(|s| s.0 == id) {
                Some((_, ok, why)) => {
                    self.switching.pending = None;
                    self.toast = Some((if ok { format!("Your PC is now on {login}") } else { why }, Instant::now()));
                }
                None if since.elapsed() > Duration::from_secs(45) => {
                    self.switching.pending = None;
                    self.toast = Some(("Your PC did not answer. Keep OpenView open on it.".into(), Instant::now()));
                }
                None => {}
            }
        }
        self.switching.pc = pc;
    }

    pub(super) fn accounts_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(t) = dialog_open(ctx, "accounts", self.switching.open) else { return };
        let phone = cfg!(target_os = "android");
        let (now, accounts) = if phone {
            self.switching.pc.as_ref().map_or((0, Vec::new()), |p| (p.login, p.accounts.clone()))
        } else {
            (self.trade.account.as_ref().map_or(0, |a| a.login), self.trade.prefs.accounts.iter().map(|k| (k.login, k.server.clone())).collect())
        };
        let waiting = self.switching.waiting || self.switching.pending.is_some();
        let (mut open, mut go, mut forget) = (true, None, None);
        dialog(ctx, "MetaTrader account", "accounts", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            kit::width(ui, 360.0);
            if accounts.is_empty() {
                let why = if phone { "On the PC: sign in to OpenView, then switch on Send prices to my phone and Phone can switch account." } else { "Accounts show here once MetaTrader 5 has been on them." };
                ui.label(RichText::new(why).color(pal.mute));
            }
            for (login, server) in &accounts {
                ui.horizontal(|ui| {
                    let text = format!("{login}  ·  {server}");
                    if ui.add_enabled(!waiting && *login != now, egui::Button::new(text).selected(*login == now).min_size(vec2(260.0, 44.0))).clicked() {
                        go = Some((*login, server.clone(), String::new()));
                    }
                    if !phone && *login != now && named(ui.button(icon::TRASH), &format!("Forget account {login}")).on_hover_text("Take it off this list").clicked() {
                        forget = Some(*login);
                    }
                });
            }
            if waiting {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Switching…");
                });
            }
            if !self.switching.error.is_empty() {
                ui.label(RichText::new(&self.switching.error).color(pal.down).size(12.0));
            }
            if !phone {
                ui.separator();
                ui.label(RichText::new("Another account").font(bold(13.0)));
                let [login, server, password] = &mut self.switching.typed;
                ui.add(egui::TextEdit::singleline(login).hint_text("Account number"));
                ui.add(egui::TextEdit::singleline(server).hint_text("Server, such as Broker-Demo"));
                ui.add(egui::TextEdit::singleline(password).hint_text("Password (empty: MetaTrader's saved one)").password(true));
                let number = login.trim().parse::<u64>().ok();
                if ui.add_enabled(!waiting && number.is_some() && !server.trim().is_empty(), egui::Button::new("Log in")).clicked() {
                    go = number.map(|n| (n, server.trim().to_string(), std::mem::take(password)));
                }
                ui.label(RichText::new("The password goes to MetaTrader on this PC and is not saved by OpenView. MetaTrader may turn Algo Trading off after a change.").color(pal.mute).size(12.0));
            }
        });
        if let Some(login) = forget {
            self.trade.prefs.accounts.retain(|k| k.login != login);
        }
        if let Some((login, server, password)) = go {
            if phone {
                let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
                self.switching.pending = Some((id, login, Instant::now()));
            } else if let Err(why) = self.switch_account(login, &server, &password) {
                self.switching.error = why.into();
            }
        }
        self.switching.open &= open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_accounts_once_and_only_so_many() {
        let mut all = Vec::new();
        for login in [1, 2, 1, 0] {
            remember(&mut all, login, "A");
        }
        assert_eq!(all.iter().map(|k| k.login).collect::<Vec<_>>(), [2, 1]);
        for login in 3..40 {
            remember(&mut all, login, "A");
        }
        assert_eq!(all.len(), KEPT);
    }
}
