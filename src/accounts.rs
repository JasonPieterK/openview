//! Changing the MetaTrader account from inside the app, on this PC or from the phone.
//! The list is what the terminal's own journal and OpenView have seen logged in: numbers,
//! servers and names. MetaTrader keeps the passwords.

use super::*;

/// Accounts remembered, the newest first.
const KEPT: usize = 50;

#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq)]
pub(crate) struct Known {
    pub login: u64,
    pub server: String,
    #[serde(default)]
    pub name: String,
    /// Taken off the list by the person; it stays off until the terminal is on it again.
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Default)]
pub(crate) struct Switching {
    pub open: bool,
    /// Why the last change was not made.
    error: String,
    /// The terminal has been asked and has not answered.
    pub waiting: bool,
    /// PC: the phone's request being done, the last one seen, and the answer for it.
    pub phone: Option<u64>,
    pub asked: u64,
    pub answer: Option<(u64, bool, String)>,
    /// Phone: what the PC last told, and the change still waited for.
    pub pc: Option<openview::cloud::PcAccount>,
    pub pending: Option<(u64, u64, Instant)>,
}

/// Remember an account the terminal is, or has been, on.
pub(crate) fn remember(all: &mut Vec<Known>, login: u64, server: &str, name: &str) {
    if login == 0 {
        return;
    }
    if let Some(known) = all.iter_mut().find(|k| k.login == login && k.server == server) {
        if !name.is_empty() {
            known.name = name.to_string();
        }
    } else if all.len() < KEPT {
        all.push(Known { login, server: server.to_string(), name: name.to_string(), hidden: false });
    }
}

/// Drop the accounts deleted from the terminal.
pub(crate) fn forget(all: &mut Vec<Known>, gone: &[(u64, String)]) {
    all.retain(|k| !gone.iter().any(|g| g.0 == k.login && g.1 == k.server));
}

/// Those on the list: all but the ones taken off, though never without the one in use.
pub(crate) fn shown(all: &[Known], now: u64) -> impl Iterator<Item = &Known> {
    all.iter().filter(move |k| !k.hidden || k.login == now)
}

/// The accounts under their servers, both in order: (server, [(number, name)]).
pub(crate) fn tree(all: &[(u64, String, String)]) -> Vec<(&str, Vec<(u64, &str)>)> {
    let mut out: std::collections::BTreeMap<&str, Vec<(u64, &str)>> = Default::default();
    for (login, server, name) in all {
        out.entry(server).or_default().push((*login, name));
    }
    out.values_mut().for_each(|v| v.sort_unstable());
    out.into_iter().collect()
}

impl App {
    /// Ask the terminal for another account it has saved.
    pub(crate) fn switch_account(&mut self, login: u64, server: &str) -> Result<(), &'static str> {
        if self.trade.busy() {
            return Err("Wait until the orders on their way are answered.");
        }
        self.ask_unlock();
        // The switches and the lock as they are now.
        self.feeds.guard(self.trade.gate());
        // No password goes with it: the terminal uses the one it has saved.
        self.feeds.login(login, server, "")?;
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

    /// The account in use, and all that can be switched to: (number, server, name).
    pub(super) fn listed_accounts(&self) -> (u64, Vec<(u64, String, String)>) {
        if cfg!(target_os = "android") {
            self.switching.pc.as_ref().map_or((0, Vec::new()), |p| {
                let name = |k: usize| p.names.get(k).cloned().unwrap_or_default();
                (p.login, p.accounts.iter().enumerate().map(|(k, a)| (a.0, a.1.clone(), name(k))).collect())
            })
        } else {
            let now = self.trade.account.as_ref().map_or(0, |a| a.login);
            (now, shown(&self.trade.prefs.accounts, now).map(|k| (k.login, k.server.clone(), k.name.clone())).collect())
        }
    }

    /// Somebody pressed another account.
    pub(super) fn pick_account(&mut self, login: u64, server: &str) {
        if self.guard.on() {
            self.ask_unlock();
        } else if cfg!(target_os = "android") {
            let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
            self.switching.pending = Some((id, login, Instant::now()));
        } else if let Err(why) = self.switch_account(login, server) {
            self.switching.error = why.into();
            self.toast = Some((why.into(), Instant::now()));
        }
    }

    pub(super) fn accounts_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(t) = dialog_open(ctx, "accounts", self.switching.open) else { return };
        let phone = cfg!(target_os = "android");
        let (now, accounts) = self.listed_accounts();
        let waiting = self.switching.waiting || self.switching.pending.is_some();
        let (mut open, mut go, mut off, mut clear) = (true, None, None, false);
        dialog(ctx, "MetaTrader account", "accounts", t, &mut open, |ui| {
            let columns = if ui.ctx().content_rect().width() >= 900.0 && tree(&accounts).len() > 1 { 2 } else { 1 };
            kit::width(ui, if columns == 2 { 720.0 } else { 420.0 });
            if !phone && accounts.len() > 1 && ui.button(format!("{}  Remove all but the one in use", icon::BROOM)).clicked() {
                clear = true;
            }
            if accounts.is_empty() {
                let why = if phone { "On the PC: sign in to OpenView, then switch on Send prices to my phone and Phone can switch account." } else { "Accounts show here once MetaTrader 5 has logged in to them." };
                ui.label(RichText::new(why).color(pal.mute));
            }
            egui::ScrollArea::vertical().max_height(kit::rest(ui) - 40.0).show(ui, |ui| {
                let servers = tree(&accounts);
                ui.columns(columns, |cols| {
                for (k, (server, logins)) in servers.into_iter().enumerate() {
                    let ui = &mut cols[k % columns];
                    let here = logins.iter().any(|a| a.0 == now);
                    let head = RichText::new(format!("{}  {server}", icon::HARD_DRIVES));
                    let head = if here { head.font(bold(13.0)) } else { head.color(pal.mute) };
                    egui::CollapsingHeader::new(head).id_salt(server).default_open(true).show(ui, |ui| {
                        for (login, name) in logins {
                            let text = if name.is_empty() { format!("{}  {login}", icon::USER) } else { format!("{}  {login}: {name}", icon::USER) };
                            let mine = login == now;
                            let text = if mine { RichText::new(text).font(bold(13.0)) } else { RichText::new(text) };
                            let high = if kit::finger() { 44.0 } else { 28.0 };
                            ui.horizontal(|ui| {
                                // The list is the PC's, so only the PC can take from it.
                                let cross = if mine || phone { 0.0 } else { high + ui.spacing().item_spacing.x };
                                let row = egui::Button::new(text).selected(mine).frame_when_inactive(mine).min_size(vec2(ui.available_width() - cross, high)).right_text("");
                                if ui.add_enabled(!waiting, row).clicked() && !mine {
                                    go = Some((login, server.to_string()));
                                }
                                if cross > 0.0 {
                                    let x = egui::Button::new(RichText::new(icon::X).size(12.0).color(pal.mute)).frame_when_inactive(false).min_size(vec2(high, high));
                                    let what = format!("Remove {login} from this list");
                                    if named(ui.add(x).on_hover_text(&what), &what).clicked() {
                                        off = Some((login, server.to_string()));
                                    }
                                }
                            });
                        }
                    });
                }
                });
            });
            crate::motion::reveal(ui, "account-waiting", waiting, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Switching…");
                });
            });
            crate::motion::reveal(ui, "account-error", !self.switching.error.is_empty(), |ui| {
                ui.label(RichText::new(&self.switching.error).color(pal.down).size(12.0));
            });
        });
        if clear {
            for k in &mut self.trade.prefs.accounts {
                k.hidden = k.login != now;
            }
        }
        if let Some((login, server)) = off {
            if let Some(k) = self.trade.prefs.accounts.iter_mut().find(|k| k.login == login && k.server == server) {
                k.hidden = true;
            }
        }
        if let Some((login, server)) = go {
            self.pick_account(login, &server);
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
        for (login, name) in [(2, ""), (1, ""), (2, "Demo Account"), (0, "")] {
            remember(&mut all, login, "B", name);
        }
        assert_eq!(all.iter().map(|k| (k.login, k.name.as_str())).collect::<Vec<_>>(), [(2, "Demo Account"), (1, "")]);
        for login in 3..90 {
            remember(&mut all, login, "A", "");
        }
        assert_eq!(all.len(), KEPT);
    }

    #[test]
    fn a_removed_account_stays_off_unless_it_is_in_use() {
        let mut all = Vec::new();
        remember(&mut all, 1, "A", "");
        remember(&mut all, 2, "A", "");
        all[0].hidden = true;
        remember(&mut all, 1, "A", "");
        assert_eq!(shown(&all, 2).map(|k| k.login).collect::<Vec<_>>(), [2]);
        assert_eq!(shown(&all, 1).count(), 2);
    }

    #[test]
    fn a_deleted_account_leaves_and_can_come_back() {
        let mut all = Vec::new();
        remember(&mut all, 1, "A", "");
        remember(&mut all, 1, "B", "");
        forget(&mut all, &[(1, "A".to_string())]);
        assert_eq!(all.iter().map(|k| k.server.as_str()).collect::<Vec<_>>(), ["B"]);
        remember(&mut all, 1, "A", "");
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn the_tree_groups_by_server() {
        let all = [(9, "B".to_string(), String::new()), (3, "A".to_string(), "x".to_string()), (1, "B".to_string(), String::new())];
        assert_eq!(tree(&all), [("A", vec![(3, "x")]), ("B", vec![(1, ""), (9, "")])]);
    }
}
