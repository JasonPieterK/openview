//! Replay videos of closed trades: the choices, and the script that renders them
//! (`mt5/openview_replay.py`, run by the Python that comes with the MetaTrader link).

use super::*;
use openview::convert;
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

#[derive(Clone, Debug, serde::Deserialize)]
pub(super) struct Trade {
    id: u64,
    symbol: String,
    side: String,
    lots: f64,
    exit_time: i64,
    profit: f64,
    commission: f64,
    swap: f64,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Line {
    trades: Option<Vec<Trade>>,
    status: Option<String>,
    progress: Option<f32>,
    done: Option<Vec<String>>,
    error: Option<String>,
}

pub(super) struct Replay {
    pub open: bool,
    days: i64,
    trades: Vec<Trade>,
    /// Picked positions; the Closed list ticks them too.
    pub chosen: BTreeSet<u64>,
    /// Picked before the list came.
    pub wanted: Option<u64>,
    symbol: String,
    /// 0 all, 1 won, 2 lost.
    result: u8,
    combine: bool,
    style: &'static str,
    theme: &'static str,
    wide: bool,
    own_colors: bool,
    up: [u8; 3],
    down: [u8; 3],
    tf: &'static str,
    scale: &'static str,
    before: u32,
    after: u32,
    ema: [bool; 4],
    sltp: bool,
    unit: &'static str,
    second: bool,
    /// Seconds; 0 lets the script choose.
    length: u32,
    title: String,
    watermark: String,
    note: String,
    music: String,
    lines: Option<Receiver<Line>>,
    status: String,
    progress: f32,
    made: Vec<String>,
}

impl Default for Replay {
    fn default() -> Self {
        Replay {
            open: false,
            days: 30,
            trades: Vec::new(),
            chosen: BTreeSet::new(),
            wanted: None,
            symbol: String::new(),
            result: 0,
            combine: false,
            style: "night",
            theme: "dark",
            wide: false,
            own_colors: false,
            up: [55, 214, 160],
            down: [255, 107, 107],
            tf: "",
            scale: "",
            before: 20,
            after: 0,
            ema: [false; 4],
            sltp: true,
            unit: "money",
            second: false,
            length: 0,
            title: String::new(),
            watermark: String::new(),
            note: String::new(),
            music: String::new(),
            lines: None,
            status: String::new(),
            progress: 0.0,
            made: Vec::new(),
        }
    }
}

const EMA: [u32; 4] = [9, 21, 34, 90];

/// Run the script with one question; its answers come line by line.
fn run(ask: serde_json::Value, again: egui::Context) -> Result<Receiver<Line>, String> {
    let (python, helper) = openview::mt5::helper().ok_or("Videos need the MetaTrader link. Run Setup again and keep it ticked.")?;
    let script = helper.with_file_name("openview_replay.py");
    let mut c = Command::new(&python);
    if cfg!(windows) {
        c.arg("-I");
    }
    c.arg("-u").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    c.env("OPENBLAS_NUM_THREADS", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    writeln!(child.stdin.take().ok_or("no input")?, "{ask}").map_err(|e| e.to_string())?;
    let out = child.stdout.take().ok_or("no output")?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut ended = false;
        for text in BufReader::new(out).lines().map_while(Result::ok) {
            // The script also says things for people; only its JSON lines count.
            if let Ok(line) = serde_json::from_str::<Line>(&text) {
                ended |= line.trades.is_some() || line.done.is_some() || line.error.is_some();
                let _ = tx.send(line);
                again.request_repaint();
            }
        }
        let _ = child.wait();
        if !ended {
            let _ = tx.send(Line { error: Some("The video maker stopped without saying why.".into()), ..Line::default() });
            again.request_repaint();
        }
    });
    Ok(rx)
}

/// Where the videos go.
fn folder() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    home.join("Videos").join("OpenView")
}

fn pick<T: PartialEq + Copy>(ui: &mut egui::Ui, now: &mut T, of: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        for &(value, text) in of {
            if ui.selectable_label(*now == value, text).clicked() {
                *now = value;
            }
        }
    });
}

impl App {
    pub(super) fn open_replay(&mut self, ctx: &egui::Context, wanted: Option<u64>) {
        self.replay.open = true;
        self.replay.wanted = wanted;
        self.list_replays(ctx);
    }

    fn list_replays(&mut self, ctx: &egui::Context) {
        let r = &mut self.replay;
        if r.lines.is_some() {
            return;
        }
        r.status = "Reading your history".into();
        match run(serde_json::json!({ "cmd": "list", "days": r.days }), ctx.clone()) {
            Ok(lines) => r.lines = Some(lines),
            Err(e) => r.status = e,
        }
    }

    fn make_replays(&mut self, ctx: &egui::Context) {
        let currency = self.trade.account.as_ref().map_or(String::new(), |a| a.currency.clone());
        let rate = if self.state.second_rate > 0.0 { self.state.second_rate } else { self.second.known.as_ref().map_or(0.0, |r| r.rate) };
        let second = self.state.second_currency.clone();
        let r = &mut self.replay;
        let (code, rate) = if r.second && !second.is_empty() && rate > 0.0 { (second, rate) } else { (currency, 1.0) };
        let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        let mut options = serde_json::json!({
            "style": r.style, "theme": r.theme, "wide": r.wide, "tf": r.tf, "scale": r.scale,
            "before": r.before, "after": r.after, "sltp": r.sltp, "unit": r.unit, "combine": r.combine,
            "ema": EMA.iter().zip(r.ema).filter(|(_, on)| *on).map(|(n, _)| *n).collect::<Vec<_>>(),
            "length": r.length, "title": r.title, "watermark": r.watermark, "note": r.note,
            "music": r.music.trim().trim_matches('"'),
            "rate": rate, "decimals": convert::decimals(&code),
            "sign": if code == "USD" { "$".to_string() } else { format!("{code} ") },
        });
        if r.own_colors {
            options["up"] = hex(r.up).into();
            options["down"] = hex(r.down).into();
        }
        let out = folder();
        if let Err(e) = std::fs::create_dir_all(&out) {
            r.status = e.to_string();
            return;
        }
        r.made.clear();
        r.progress = 0.0;
        r.status = "Starting".into();
        match run(serde_json::json!({ "cmd": "make", "days": r.days, "ids": r.chosen, "out": out, "options": options }), ctx.clone()) {
            Ok(lines) => r.lines = Some(lines),
            Err(e) => r.status = e,
        }
    }

    fn hear_replays(&mut self) {
        let r = &mut self.replay;
        let Some(rx) = &r.lines else { return };
        let mut ended = false;
        while let Ok(line) = rx.try_recv() {
            if let Some(list) = line.trades {
                r.trades = list;
                r.chosen.retain(|id| r.trades.iter().any(|t| t.id == *id));
                if let Some(id) = r.wanted.take().filter(|id| r.trades.iter().any(|t| t.id == *id)) {
                    r.chosen = [id].into();
                }
                r.status.clear();
                ended = true;
            }
            if let Some(s) = line.status {
                r.status = s;
                r.progress = 0.0;
            }
            if let Some(p) = line.progress {
                r.progress = p;
            }
            if let Some(files) = line.done {
                r.status = format!("Saved in {}", folder().display());
                r.made = files;
                ended = true;
            }
            if let Some(e) = line.error {
                r.status = e;
                ended = true;
            }
        }
        if ended {
            r.lines = None;
        }
    }

    pub(super) fn replay_window(&mut self, ctx: &egui::Context, pal: Palette) {
        // A render goes on with the box closed.
        self.hear_replays();
        let Some(t) = dialog_open(ctx, "replay", self.replay.open) else { return };
        let mut open = true;
        let (mut list, mut make) = (false, false);
        dialog(ctx, "Replay video", "replay", t, &mut open, |ui| {
            kit::width(ui, 420.0);
            let high = (ui.ctx().content_rect().height() - 260.0).clamp(200.0, 520.0);
            egui::ScrollArea::vertical().max_height(high).auto_shrink([false, true]).show(ui, |ui| list = self.replay_choices(ui, pal));
            ui.add_space(8.0);
            let r = &mut self.replay;
            if !r.status.is_empty() {
                theme::need_glyphs(ui.ctx(), &r.status);
                ui.add(egui::Label::new(RichText::new(&r.status).size(12.0).color(pal.mute)).wrap());
            }
            if r.lines.is_some() {
                if r.progress > 0.0 {
                    kit::progress(ui, r.progress);
                }
                return;
            }
            if !r.made.is_empty() && ui.button(format!("{}  Open the folder", icon::FOLDER_OPEN)).clicked() {
                let _ = Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(folder()).spawn();
            }
            let n = r.chosen.len();
            let label = if n > 1 && !r.combine { format!("{}  Make {n} videos", icon::FILM_STRIP) } else { format!("{}  Make video", icon::FILM_STRIP) };
            make = kit::primary_enter(ui, n > 0, &label);
        });
        self.replay.open = open;
        if list {
            self.list_replays(ctx);
        }
        if make {
            self.make_replays(ctx);
        }
    }

    /// Everything that can be chosen. True when the trades have to be read again.
    fn replay_choices(&mut self, ui: &mut egui::Ui, pal: Palette) -> bool {
        let second = self.state.second_currency.clone();
        let r = &mut self.replay;
        let mut reread = false;
        kit::group(ui, "Trades", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (days, text) in [(7, "Week"), (30, "Month"), (90, "3 months"), (365, "Year")] {
                    if ui.selectable_label(r.days == days, text).clicked() && r.days != days {
                        r.days = days;
                        reread = true;
                    }
                }
                ui.separator();
                pick(ui, &mut r.result, &[(0, "All"), (1, "Won"), (2, "Lost")]);
            });
            let symbols: BTreeSet<&str> = r.trades.iter().map(|t| t.symbol.as_str()).collect();
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(r.symbol.is_empty(), "Any symbol").clicked() {
                    r.symbol.clear();
                }
                for s in symbols {
                    if ui.selectable_label(r.symbol == s, s).clicked() {
                        r.symbol = s.to_string();
                    }
                }
            });
            let shown: Vec<&Trade> = r
                .trades
                .iter()
                .filter(|t| r.symbol.is_empty() || t.symbol == r.symbol)
                .filter(|t| match r.result {
                    1 => t.profit + t.commission + t.swap > 0.0,
                    2 => t.profit + t.commission + t.swap < 0.0,
                    _ => true,
                })
                .collect();
            ui.horizontal(|ui| {
                if ui.button("Pick all shown").clicked() {
                    r.chosen.extend(shown.iter().map(|t| t.id));
                }
                if ui.button("None").clicked() {
                    r.chosen.clear();
                }
                ui.label(RichText::new(format!("{} picked", r.chosen.len())).size(12.0).color(pal.mute));
            });
            egui::ScrollArea::vertical().id_salt("replay-trades").max_height(150.0).show(ui, |ui| {
                for t in &shown {
                    let net = t.profit + t.commission + t.swap;
                    let when = chrono::DateTime::from_timestamp(t.exit_time, 0).map_or(String::new(), |d| d.format("%d %b %H:%M").to_string());
                    let mut on = r.chosen.contains(&t.id);
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut on, format!("{when}  {}  {} {}", t.symbol, t.side, t.lots)).changed() {
                            if on {
                                r.chosen.insert(t.id);
                            } else {
                                r.chosen.remove(&t.id);
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(openview::core::money(net)).color(if net < 0.0 { pal.down } else { pal.up })));
                    });
                }
            });
            if r.chosen.len() > 1 {
                ui.checkbox(&mut r.combine, "One video for all of them (same symbol, not overlapping)");
            }
        });
        kit::group(ui, "Style", |ui| {
            pick(ui, &mut r.style, &[("night", "Night Desk"), ("terminal", "Terminal"), ("ledger", "Ledger")]);
            if r.style == "terminal" {
                pick(ui, &mut r.theme, &[("dark", "Dark"), ("light", "Light")]);
            }
            pick(ui, &mut r.wide, &[(false, "Tall 9:16"), (true, "Wide 16:9")]);
            ui.horizontal(|ui| {
                ui.checkbox(&mut r.own_colors, "My colors");
                if r.own_colors {
                    ui.color_edit_button_srgb(&mut r.up);
                    ui.label("up");
                    ui.color_edit_button_srgb(&mut r.down);
                    ui.label("down");
                }
            });
        });
        kit::group(ui, "Chart", |ui| {
            ui.label(RichText::new("Timeframe").size(12.0).color(pal.mute));
            pick(ui, &mut r.tf, &[("", "Auto"), ("M1", "1m"), ("M5", "5m"), ("M15", "15m"), ("M30", "30m"), ("H1", "1H"), ("H4", "4H")]);
            ui.label(RichText::new("Zoom").size(12.0).color(pal.mute));
            pick(ui, &mut r.scale, &[("", "Auto"), ("close", "Close"), ("normal", "Normal"), ("wide", "Wide"), ("fit", "All")]);
            ui.add(egui::Slider::new(&mut r.before, 5..=150).text("candles before"));
            ui.add(egui::Slider::new(&mut r.after, 0..=100).text("candles after"));
            ui.horizontal_wrapped(|ui| {
                ui.label("Averages");
                for (n, on) in EMA.iter().zip(&mut r.ema) {
                    ui.checkbox(on, n.to_string());
                }
            });
        });
        kit::group(ui, "Labels", |ui| {
            ui.checkbox(&mut r.sltp, "Stop loss and take profit");
            ui.label(RichText::new("Profit shown as").size(12.0).color(pal.mute));
            pick(ui, &mut r.unit, &[("money", "Money"), ("percent", "% of balance"), ("pips", "Pips"), ("hide", "Hidden")]);
            if r.unit == "money" && !second.is_empty() {
                ui.checkbox(&mut r.second, format!("In {second}"));
            }
        });
        kit::group(ui, "Extras", |ui| {
            ui.add(egui::Slider::new(&mut r.length, 0..=60).text("seconds (0 = auto)"));
            for (text, hint) in [(&mut r.title, "Title"), (&mut r.watermark, "Watermark, like your @name"), (&mut r.note, "Your note (Ledger)"), (&mut r.music, "Music file: paste its path")] {
                ui.add(egui::TextEdit::singleline(text).hint_text(hint).margin(8).desired_width(f32::INFINITY));
            }
        });
        reread
    }
}
