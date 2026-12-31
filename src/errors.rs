//! Every error the person or an agent can see: what happened, how to fix it, and a code.
//! `docs/errors.md` lists the same table; a test keeps them in step.

use std::sync::Mutex;

macro_rules! errors {
    ($($name:ident = $code:literal, $what:literal, $fix:literal;)*) => {
        $(pub const $name: Fault = Fault { code: $code, what: $what, fix: $fix };)*
        pub const ALL: &[Fault] = &[$($name,)*];
    };
}

#[derive(Debug, Clone, Copy)]
pub struct Fault {
    pub code: &'static str,
    pub what: &'static str,
    pub fix: &'static str,
}

errors! {
    BINANCE_DOWN = "OV-101", "Binance cannot be reached.", "Check the internet connection. OpenView retries by itself; if your network blocks Binance, use another network.";
    HISTORY = "OV-102", "Past candles could not be loaded.", "Check the symbol name. OpenView retries in 5 seconds.";
    BRIDGE_OFF = "OV-201", "MetaTrader 5 is not sending prices.", "Install MetaTrader 5, open it and log in once. OpenView connects by itself.";
    ORDER = "OV-202", "The order was not done.", "Read the reason, then check MetaTrader 5 before trying again.";
    SIGNED_OUT = "OV-301", "You are not signed in.", "Open Account and sign in.";
    SIGN_IN = "OV-302", "Sign-in did not work.", "Check the email and password. A new account must first confirm the link sent by email.";
    ACCOUNT_DOWN = "OV-303", "The account server cannot be reached.", "Check the internet connection. OpenView reconnects by itself.";
    PC_QUIET = "OV-304", "Your PC is not sending gold and forex.", "On the PC keep OpenView open, sign in to the same account, switch on Send prices to my phone, and start MetaTrader 5.";
    AGENT_OFF = "OV-401", "Agent control is off.", "In OpenView press Agent at the bottom and switch control on.";
    APP_CLOSED = "OV-402", "OpenView is not running.", "Open OpenView on this computer, then try again.";
    AGENT_REQUEST = "OV-403", "The agent asked for something OpenView cannot do.", "Read the detail, correct the tool arguments and call again.";
    SAVE = "OV-501", "Settings could not be saved.", "Free some disk space and check that the OpenView folder in AppData is writable.";
    GRAPHICS = "OV-502", "The graphics driver could not start.", "Update the graphics driver, or set OPENVIEW_RENDERER=gl and start again.";
    CRASH = "OV-503", "OpenView stopped unexpectedly.", "Start it again. If it repeats, send error.log with a short note of what you did.";
}

/// Said on an empty tick or second chart. Not a fault: it fills by itself.
pub const NO_TICKS: &str = "There is no tick history for this market. OpenView records its prices from now on, and this chart fills as they come in.";

/// Said on a phone's tick chart of a MetaTrader market.
pub const TICKS_ON_PC: &str = "Tick charts of MetaTrader markets show on your PC. Here, try a chart of 1 second or longer.";

impl Fault {
    /// The one shape every surface shows.
    pub fn text(&self, detail: &str) -> String {
        let detail = detail.trim();
        let detail = if detail.is_empty() { String::new() } else { format!(" ({detail})") };
        format!("{}{detail} Fix: {} [{}]", self.what, self.fix, self.code)
    }
    /// `text`, also written to error.log. A repeat of the last entry is not written again.
    pub fn report(&self, detail: &str) -> String {
        let text = self.text(detail);
        log(&text);
        text
    }
}

/// Problems are written next to the settings, since a windowed app has no console.
pub fn log(text: &str) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let Ok(mut last) = LAST.lock() else { return };
    if *last == text || cfg!(test) {
        return;
    }
    *last = text.to_string();
    let path = std::env::var_os("OPENVIEW_STATE").map(std::path::PathBuf::from).unwrap_or_else(crate::state::State::path).with_file_name("error.log");
    if path.metadata().is_ok_and(|m| m.len() > 1 << 20) {
        let _ = std::fs::rename(&path, path.with_extension("old"));
    }
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(f, "{} {text}", chrono::Local::now().format("%F %T"));
    }
}

/// The page shipped in `docs/errors.md`.
pub fn document() -> String {
    let mut out = String::from("# Error codes\n\nEvery message reads: what happened, `Fix:` what to do, then a code. They are also written to `error.log` next to the settings (`%APPDATA%\\OpenView` on Windows), and agents receive them in the same form.\n\n| Code | What happened | What to do |\n| --- | --- | --- |\n");
    for f in ALL {
        out += &format!("| {} | {} | {} |\n", f.code, f.what, f.fix);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_documented() {
        let mut codes: Vec<_> = ALL.iter().map(|f| f.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), ALL.len());
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/errors.md");
        if std::env::var_os("UPDATE_DOCS").is_some() {
            std::fs::write(path, document()).unwrap();
        }
        assert_eq!(std::fs::read_to_string(path).unwrap().replace("\r\n", "\n"), document(), "run with UPDATE_DOCS=1");
    }
}
