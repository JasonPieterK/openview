//! Replay videos of closed trades: the choices, and the script that renders them
//! (`mt5/openview_replay.py`, run by the Python that comes with the MetaTrader link).

use super::*;
use openview::convert;
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::process::Child;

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
    /// A picture of the preview, and of one style: its name and the file.
    frame: Option<String>,
    thumb: Option<(String, String)>,
    /// The script is gone.
    end: bool,
}

/// The script at work. Dropping it stops the script and what it started.
struct Job {
    child: Child,
    lines: Receiver<Line>,
    /// Where it keeps its passing files.
    work: PathBuf,
}

impl Drop for Job {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            // The renderer has helpers of its own; ending only the first would leave them running.
            let id = self.child.id().to_string();
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &id]).creation_flags(0x0800_0000).status();
            }
            #[cfg(unix)]
            {
                let _ = Command::new("kill").args(["-KILL", "--", &format!("-{id}")]).status();
            }
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

#[derive(Default)]
struct Preview {
    /// The choices the pictures show, and when they last changed.
    wanted: String,
    since: Option<Instant>,
    shown: String,
    job: Option<Job>,
    frames: Vec<egui::TextureHandle>,
    /// Each style's picture, and when its first one came.
    thumbs: std::collections::HashMap<String, (egui::TextureHandle, Instant)>,
    /// When the pictures on show came.
    arrived: Option<Instant>,
    /// Pictures of the newer choices, coming in while the old ones play.
    next: Vec<egui::TextureHandle>,
    paused: bool,
    at: f64,
    error: String,
}

/// What the video maker was last told. Kept over restarts.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Choices {
    days: i64,
    combine: bool,
    #[serde(deserialize_with = "word")]
    style: Word,
    #[serde(deserialize_with = "word")]
    theme: Word,
    wide: bool,
    own_colors: bool,
    up: [u8; 3],
    down: [u8; 3],
    #[serde(deserialize_with = "word")]
    tf: Word,
    #[serde(deserialize_with = "word")]
    scale: Word,
    before: u32,
    after: u32,
    ema: [bool; 4],
    sltp: bool,
    #[serde(deserialize_with = "word")]
    unit: Word,
    second: bool,
    /// Seconds; 0 lets the script choose.
    length: u32,
    /// 60 pictures a second instead of 30.
    smooth: bool,
    title: String,
    watermark: String,
    note: String,
    music: String,
}

/// An alias, so that serde does not try to borrow the word from what it reads.
type Word = &'static str;

fn word<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Word, D::Error> {
    const WORDS: [&str; 20] = ["", "night", "terminal", "ledger", "dark", "light", "M1", "M5", "M15", "M30", "H1", "H4", "close", "normal", "wide", "fit", "money", "percent", "pips", "hide"];
    let text = <String as serde::Deserialize>::deserialize(d)?;
    WORDS.into_iter().find(|w| *w == text).ok_or_else(|| serde::de::Error::custom("unknown word"))
}

impl Default for Choices {
    fn default() -> Self {
        Choices {
            days: 30,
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
            smooth: false,
            title: String::new(),
            watermark: String::new(),
            note: String::new(),
            music: String::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct Replay {
    pub open: bool,
    c: Choices,
    /// The kept choices have been read.
    loaded: bool,
    /// 0 trades, 1 look, 2 details.
    step: u8,
    trades: Vec<Trade>,
    /// Picked positions; the Closed list ticks them too.
    pub chosen: BTreeSet<u64>,
    /// Picked before the list came.
    pub wanted: Option<u64>,
    symbol: String,
    /// 0 all, 1 won, 2 lost.
    result: u8,
    job: Option<Job>,
    preview: Preview,
    status: String,
    progress: f32,
    made: Vec<String>,
}

const EMA: [u32; 4] = [9, 21, 34, 90];

/// Run the script with one question; its answers come line by line.
fn run(ask: impl FnOnce(&std::path::Path) -> serde_json::Value, again: egui::Context) -> Result<Job, String> {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let (python, helper) = openview::mt5::helper().ok_or("Videos need the MetaTrader link. Run Setup again and keep it ticked.")?;
    let script = helper.with_file_name("openview_replay.py");
    let work = std::env::temp_dir().join(format!("openview-replay-{}-{}", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let mut c = Command::new(&python);
    if cfg!(windows) {
        c.arg("-I");
    }
    c.arg("-u").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    c.env("OPENBLAS_NUM_THREADS", "1").env("TMP", &work).env("TEMP", &work).env("TMPDIR", &work);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    let ask = ask(&work);
    writeln!(child.stdin.take().ok_or("no input")?, "{ask}").map_err(|e| e.to_string())?;
    let out = child.stdout.take().ok_or("no output")?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for text in BufReader::new(out).lines().map_while(Result::ok) {
            // The script also says things for people; only its JSON lines count.
            if let Ok(line) = serde_json::from_str::<Line>(&text) {
                let _ = tx.send(line);
                again.request_repaint();
            }
        }
        let _ = tx.send(Line { end: true, ..Line::default() });
        again.request_repaint();
    });
    Ok(Job { child, lines: rx, work })
}

fn picture(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    let size = [info.width as usize, info.height as usize];
    let pixels = &pixels[..info.buffer_size()];
    let image = match info.color_type {
        png::ColorType::Rgb => egui::ColorImage::from_rgb(size, pixels),
        png::ColorType::Rgba => egui::ColorImage::from_rgba_unmultiplied(size, pixels),
        _ => return None,
    };
    Some(ctx.load_texture(path, image, egui::TextureOptions::LINEAR))
}

/// Where the videos go.
fn folder() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    home.join("Videos").join("OpenView")
}

fn pick<T: PartialEq + Copy>(ui: &mut egui::Ui, now: &mut T, of: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        let id = ui.next_auto_id();
        let mut mark = motion::Choice::new(ui);
        for &(value, text) in of {
            mark.value(ui, now, value, text);
        }
        mark.end(ui, id);
    });
}

impl App {
    pub(super) fn open_replay(&mut self, ctx: &egui::Context, wanted: Option<u64>) {
        self.replay.open = true;
        self.replay.step = 0;
        self.replay.wanted = wanted;
        if !self.replay.loaded {
            self.replay.loaded = true;
            self.replay.c = serde_json::from_value(self.state.replay.clone()).unwrap_or_default();
        }
        // Ticks made in the Closed list reach as far back as that list does.
        if !self.replay.chosen.is_empty() || wanted.is_some() {
            self.replay.c.days = self.replay.c.days.max(i64::from(self.trade.days()));
        }
        self.list_replays(ctx);
    }

    fn list_replays(&mut self, ctx: &egui::Context) {
        let r = &mut self.replay;
        if r.job.is_some() {
            return;
        }
        r.status = "Reading your history".into();
        let days = r.c.days;
        match run(|_| serde_json::json!({ "cmd": "list", "days": days }), ctx.clone()) {
            Ok(job) => r.job = Some(job),
            Err(e) => r.status = e,
        }
    }

    fn replay_options(&self) -> serde_json::Value {
        let currency = self.trade.account.as_ref().map_or(String::new(), |a| a.currency.clone());
        let rate = if self.state.second_rate > 0.0 { self.state.second_rate } else { self.second.known.as_ref().map_or(0.0, |r| r.rate) };
        let second = self.state.second_currency.clone();
        let r = &self.replay.c;
        let (code, rate) = if r.second && !second.is_empty() && rate > 0.0 { (second, rate) } else { (currency, 1.0) };
        let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        let mut options = serde_json::json!({
            "style": r.style, "theme": r.theme, "wide": r.wide, "tf": r.tf, "scale": r.scale,
            "before": r.before, "after": r.after, "sltp": r.sltp, "unit": r.unit, "combine": r.combine,
            "ema": EMA.iter().zip(r.ema).filter(|(_, on)| *on).map(|(n, _)| *n).collect::<Vec<_>>(),
            "length": r.length, "fps": if r.smooth { 60 } else { 30 }, "title": r.title, "watermark": r.watermark, "note": r.note,
            "music": r.music.trim().trim_matches('"'),
            "rate": rate, "decimals": convert::decimals(&code),
            "sign": if code == "USD" { "$".to_string() } else { format!("{code} ") },
        });
        if r.own_colors {
            options["up"] = hex(r.up).into();
            options["down"] = hex(r.down).into();
        }
        options
    }

    fn make_replays(&mut self, ctx: &egui::Context) {
        let options = self.replay_options();
        let r = &mut self.replay;
        let out = folder();
        if let Err(e) = std::fs::create_dir_all(&out) {
            r.status = e.to_string();
            return;
        }
        // The video has the computer to itself.
        r.preview.job = None;
        r.made.clear();
        r.progress = 0.0;
        r.status = "Starting".into();
        let ask = serde_json::json!({ "cmd": "make", "days": r.c.days, "ids": r.chosen, "out": out, "options": options });
        match run(|_| ask, ctx.clone()) {
            Ok(job) => r.job = Some(job),
            Err(e) => r.status = e,
        }
    }

    /// Draws the pictures again, a moment after the choices stop changing.
    fn keep_preview(&mut self, ctx: &egui::Context) {
        let first = self.replay.trades.iter().find(|t| self.replay.chosen.contains(&t.id)).or(self.replay.trades.first()).map(|t| t.id);
        let Some(first) = first else { return };
        let options = self.replay_options();
        let r = &mut self.replay;
        let wanted = format!("{first} {options}");
        if r.preview.wanted != wanted {
            r.preview.wanted = wanted;
            r.preview.since = Some(Instant::now());
        }
        // Not while a video or the list is being made.
        if r.job.is_some() || r.preview.shown == r.preview.wanted {
            return;
        }
        let waited = r.preview.since.map_or(Duration::MAX, |t| t.elapsed());
        if waited < Duration::from_millis(400) {
            ctx.request_repaint_after(Duration::from_millis(400) - waited);
            return;
        }
        r.preview.shown = r.preview.wanted.clone();
        r.preview.next.clear();
        r.preview.error.clear();
        let days = r.c.days;
        match run(|work| serde_json::json!({ "cmd": "preview", "days": days, "ids": [first], "out": work, "options": options }), ctx.clone()) {
            Ok(job) => r.preview.job = Some(job),
            Err(e) => r.preview.error = e,
        }
    }

    fn hear_preview(&mut self, ctx: &egui::Context) {
        let p = &mut self.replay.preview;
        let Some(job) = &p.job else { return };
        let mut ended = false;
        while let Ok(line) = job.lines.try_recv() {
            if let Some(t) = line.frame.and_then(|f| picture(ctx, &f)) {
                p.next.push(t);
            }
            if let Some((style, t)) = line.thumb.and_then(|(s, f)| picture(ctx, &f).map(|t| (s, t))) {
                let came = p.thumbs.get(&style).map_or_else(Instant::now, |old| old.1);
                p.thumbs.insert(style, (t, came));
            }
            if let Some(e) = line.error {
                p.error = e;
            }
            if line.done.is_some() {
                p.frames = std::mem::take(&mut p.next);
                p.arrived = Some(Instant::now());
            }
            ended |= line.end;
        }
        // The first choice of all plays as it arrives.
        if p.frames.is_empty() && !p.next.is_empty() {
            p.arrived = Some(Instant::now());
        }
        if p.frames.is_empty() || ended && !p.next.is_empty() {
            p.frames.extend(std::mem::take(&mut p.next));
        }
        if ended {
            p.job = None;
        }
    }

    fn hear_replays(&mut self) {
        let r = &mut self.replay;
        let Some(job) = &r.job else { return };
        let (mut ended, mut answered) = (false, false);
        while let Ok(line) = job.lines.try_recv() {
            answered |= line.trades.is_some() || line.done.is_some() || line.error.is_some();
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
            if line.end {
                if !answered && !ended {
                    r.status = "The video maker stopped without saying why.".into();
                }
                ended = true;
            }
        }
        if ended {
            r.job = None;
        }
    }

    pub(super) fn replay_window(&mut self, ctx: &egui::Context, pal: Palette) {
        // A render goes on with the box closed.
        self.hear_replays();
        self.hear_preview(ctx);
        let Some(t) = dialog_open(ctx, "replay", self.replay.open) else {
            self.replay.preview.job = None;
            self.replay.preview.shown.clear();
            return;
        };
        self.keep_preview(ctx);
        let screen = ctx.content_rect().size();
        let width = (screen.x - 64.0).min(940.0);
        let wide = width >= 720.0;
        let high = (screen.y - 300.0).clamp(240.0, 560.0);
        let mut open = true;
        let (mut list, mut make, mut stop) = (false, false, false);
        dialog(ctx, "Replay video", "replay", t, &mut open, |ui| {
            kit::width(ui, if wide { width } else { width.min(460.0) });
            kit::seg(ui, &mut self.replay.step, &[(0, "1  Trades"), (1, "2  Look"), (2, "3  Details")]);
            ui.add_space(8.0);
            let step = self.replay.step;
            let mut page = |app: &mut App, ui: &mut egui::Ui, high: f32| match step {
                0 => list |= app.replay_trades(ui, pal, high),
                1 => app.replay_look(ui, pal),
                _ => app.replay_details(ui, pal),
            };
            if wide {
                let gap = ui.spacing().item_spacing.x;
                let shape = if self.replay.c.wide { 16.0 / 9.0 } else { 9.0 / 16.0 };
                let shot = (high * shape).min(width * 0.45).max(240.0);
                let rest = width - shot - gap;
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(vec2(rest, high), Layout::top_down(Align::Min), |ui| {
                        ui.set_min_size(vec2(rest, high));
                        ui.set_max_width(rest);
                        egui::ScrollArea::vertical().id_salt(("replay-step", step)).max_height(high).show(ui, |ui| page(self, ui, high));
                    });
                    self.replay_preview(ui, pal, vec2(shot, high));
                });
            } else {
                egui::ScrollArea::vertical().id_salt(("replay-step", step)).max_height(high).auto_shrink([false, true]).show(ui, |ui| {
                    let w = ui.available_width();
                    self.replay_preview(ui, pal, vec2(w, 220.0));
                    page(self, ui, 320.0);
                });
            }
            ui.add_space(8.0);
            let r = &mut self.replay;
            let making = r.job.is_some() && r.status != "Reading your history";
            motion::reveal(ui, "replay-status", !r.status.is_empty(), |ui| {
                theme::need_glyphs(ui.ctx(), &r.status);
                let status = if making && r.progress > 0.0 { format!("{} · {:.0}%", r.status, r.progress * 100.0) } else { r.status.clone() };
                ui.add(egui::Label::new(RichText::new(status).size(12.0).color(pal.mute)).wrap());
            });
            motion::reveal(ui, "replay-bar", making, |ui| {
                let at = motion::measure(ui.ctx(), egui::Id::unique("replay-progress"), r.progress, 0.0, false);
                kit::progress(ui, at);
            });
            let n = r.chosen.len();
            let style = STYLES.iter().find(|s| s.0 == r.c.style).map_or("", |s| s.1);
            let shape = if r.c.wide { "Wide 16:9" } else { "Tall 9:16" };
            let summary = format!("{n} {} · {style} · {shape}", if n == 1 { "trade" } else { "trades" });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(summary).size(12.0).color(pal.mute));
                if !r.made.is_empty() && ui.button(format!("{}  Open the folder", icon::FOLDER_OPEN)).clicked() {
                    let _ = Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(folder()).spawn();
                }
            });
            ui.horizontal(|ui| {
                let side = vec2(72.0, 36.0);
                if ui.add_enabled(r.step > 0, egui::Button::new("Back").min_size(side)).clicked() {
                    r.step -= 1;
                }
                if ui.add_enabled(r.step < 2, egui::Button::new("Next").min_size(side)).clicked() {
                    r.step += 1;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if making {
                        let button = egui::Button::new(RichText::new(format!("{}  Stop", icon::STOP)).color(pal.down)).min_size(vec2(120.0, 36.0));
                        stop = ui.add(button).clicked();
                    } else {
                        let label = if n > 1 && !r.c.combine { format!("{}  Make {n} videos", icon::FILM_STRIP) } else { format!("{}  Make video", icon::FILM_STRIP) };
                        let size = vec2(ui.available_width().min(240.0), 36.0);
                        ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| make = kit::primary_enter(ui, n > 0 && r.job.is_none(), &label));
                    }
                });
            });
        });
        if let Ok(kept) = serde_json::to_value(&self.replay.c) {
            self.state.replay = kept;
        }
        self.replay.open = open;
        if stop {
            self.replay.job = None;
            self.replay.progress = 0.0;
            self.replay.status = "Stopped. Nothing half made was kept.".into();
            self.replay.preview.shown.clear();
        }
        if list {
            self.list_replays(ctx);
        }
        if make {
            self.make_replays(ctx);
        }
    }

    fn replay_styles(&mut self, ui: &mut egui::Ui, pal: Palette, size: egui::Vec2) {
        let r = &mut self.replay;
        for (id, name) in STYLES {
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let on = r.c.style == id;
            let paint = ui.painter();
            paint.rect_filled(rect, 8.0, ui.visuals().extreme_bg_color);
            let room = rect.shrink(4.0).with_max_y(rect.bottom() - 22.0);
            let clear = r.preview.thumbs.get(id).map_or(0.0, |(_, came)| motion::entered(ui.ctx(), came.elapsed().as_secs_f32(), motion::TIME));
            if clear < 1.0 {
                placeholder(paint, room, if r.c.wide { 16.0 / 9.0 } else { 9.0 / 16.0 }, pal.line.gamma_multiply(1.0 - clear));
            }
            if let Some((t, _)) = r.preview.thumbs.get(id) {
                paint.image(t.id(), fit(t, room), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(clear));
            }
            paint.rect_stroke(rect, 8.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { pal.accent } else { pal.line }), egui::StrokeKind::Inside);
            paint.text(pos2(rect.center().x, rect.bottom() - 12.0), egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(12.0), ui.visuals().text_color());
            if named(response.on_hover_cursor(egui::CursorIcon::PointingHand), name).clicked() {
                r.c.style = id;
            }
        }
    }

    fn replay_preview(&mut self, ui: &mut egui::Ui, pal: Palette, size: egui::Vec2) {
        let working = self.replay.preview.job.is_some() || self.replay.preview.shown != self.replay.preview.wanted;
        let empty = self.replay.trades.is_empty();
        let shape = if self.replay.c.wide { 16.0 / 9.0 } else { 9.0 / 16.0 };
        let p = &mut self.replay.preview;
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        ui.painter().rect_filled(rect, 8.0, ui.visuals().extreme_bg_color);
        let say = |ui: &egui::Ui, at: egui::Pos2, text: &str| {
            let galley = ui.painter().layout(text.to_string(), egui::FontId::proportional(12.0), pal.mute, rect.width() - 24.0);
            ui.painter().galley(at - galley.size() / 2.0, galley, pal.mute);
        };
        if p.frames.is_empty() {
            let text = if !p.error.is_empty() {
                p.error.clone()
            } else if empty {
                "No closed trades in this period.".into()
            } else {
                "Drawing the preview".into()
            };
            // Where the video will stand, while there is one to come.
            if p.error.is_empty() && !empty {
                placeholder(ui.painter(), rect.shrink(4.0), shape, pal.line.gamma_multiply(0.5));
                ui.painter().text(rect.center() - vec2(0.0, 28.0), egui::Align2::CENTER_CENTER, icon::FILM_STRIP, egui::FontId::proportional(28.0), pal.mute);
            }
            say(ui, rect.center(), &text);
            return;
        }
        if response.clicked() {
            p.paused = !p.paused;
        }
        let rate = 8.0;
        if !p.paused {
            p.at += f64::from(ui.input(|i| i.stable_dt).min(0.2)) * rate;
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        }
        // A second's rest on the result before it starts again.
        let t = &p.frames[(p.at as usize % (p.frames.len() + 8)).min(p.frames.len() - 1)];
        let clear = p.arrived.map_or(1.0, |at| motion::entered(ui.ctx(), at.elapsed().as_secs_f32(), motion::TIME));
        if clear < 1.0 {
            placeholder(ui.painter(), rect.shrink(4.0), shape, pal.line.gamma_multiply(0.5 * (1.0 - clear)));
        }
        ui.painter().image(t.id(), fit(t, rect.shrink(4.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(clear));
        if p.paused {
            ui.painter().circle_filled(rect.center(), 24.0, Color32::from_black_alpha(160));
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon::PLAY, egui::FontId::proportional(24.0), Color32::WHITE);
        }
        if working {
            say(ui, pos2(rect.center().x, rect.bottom() - 14.0), "Updating");
        }
        named(response.on_hover_text("Play or pause the preview"), "Preview");
    }

    /// The trades to make videos of. True when they have to be read again.
    fn replay_trades(&mut self, ui: &mut egui::Ui, pal: Palette, high: f32) -> bool {
        let r = &mut self.replay;
        let mut reread = false;
        let top = ui.cursor().top();
        ui.horizontal_wrapped(|ui| {
            let mut mark = motion::Choice::new(ui);
            for (days, text) in [(7, "Week"), (30, "Month"), (90, "3 months"), (365, "Year")] {
                reread |= mark.value(ui, &mut r.c.days, days, text).changed();
            }
            mark.end(ui, "replay-days");
        });
        let symbols: BTreeSet<&str> = r.trades.iter().map(|t| t.symbol.as_str()).collect();
        ui.horizontal_wrapped(|ui| {
            pick(ui, &mut r.result, &[(0, "All"), (1, "Won"), (2, "Lost")]);
            // A symbol that left with its period still shows, so that it can be cleared.
            if symbols.len() > 1 || !r.symbol.is_empty() {
                let shown = if r.symbol.is_empty() { "Any symbol" } else { &r.symbol }.to_string();
                egui::ComboBox::from_id_salt("replay-symbol").selected_text(shown).show_ui(ui, |ui| {
                    ui.selectable_value(&mut r.symbol, String::new(), "Any symbol");
                    for s in symbols {
                        ui.selectable_value(&mut r.symbol, s.to_string(), s);
                    }
                });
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
            if ui.button("Select all").clicked() {
                r.chosen.extend(shown.iter().map(|t| t.id));
            }
            if ui.button("None").clicked() {
                r.chosen.clear();
            }
            ui.label(RichText::new(format!("{} picked", r.chosen.len())).size(12.0).color(pal.mute));
        });
        // Under the list: one video or many.
        let below = 40.0;
        let list = (high - (ui.cursor().top() - top) - below).max(90.0);
        // A new period or filter comes in from its side.
        let filter = (r.c.days as usize) * 3 + usize::from(r.result);
        egui::ScrollArea::vertical().id_salt("replay-trades").max_height(list).min_scrolled_height(list).auto_shrink([false, false]).show(ui, |ui| motion::page(ui, "replay-list", filter, |ui| {
            for t in &shown {
                let net = t.profit + t.commission + t.swap;
                let when = chrono::DateTime::from_timestamp(t.exit_time, 0).map_or(String::new(), |d| d.format("%d %b %H:%M").to_string());
                let mut on = r.chosen.contains(&t.id);
                ui.horizontal(|ui| {
                    if motion::check(ui, &mut on, format!("{when}  {}  {} {}", t.symbol, t.side, t.lots)).changed() {
                        if on {
                            r.chosen.insert(t.id);
                        } else {
                            r.chosen.remove(&t.id);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(openview::core::money(net)).color(if net < 0.0 { pal.down } else { pal.up })));
                });
            }
        }));
        ui.horizontal(|ui| {
            kit::switch(ui, &mut r.c.combine, "One video, all trades");
            ui.label("One video, all trades");
        });
        reread
    }

    /// Style, shape and colours.
    fn replay_look(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let w = ui.available_width();
        ui.horizontal(|ui| self.replay_styles(ui, pal, vec2((w - 2.0 * ui.spacing().item_spacing.x) / 3.0, 180.0)));
        let r = &mut self.replay.c;
        head(ui, pal, "Shape");
        pick(ui, &mut r.wide, &[(false, "Tall 9:16"), (true, "Wide 16:9")]);
        if r.style == "terminal" {
            head(ui, pal, "Theme");
            pick(ui, &mut r.theme, &[("dark", "Dark"), ("light", "Light")]);
        }
        head(ui, pal, "Colors");
        ui.horizontal_wrapped(|ui| {
            const SETS: [([u8; 3], [u8; 3], &str); 2] = [([55, 214, 160], [255, 107, 107], "Green / red"), ([64, 140, 255], [255, 150, 50], "Blue / orange")];
            let mut mark = motion::Choice::new(ui);
            let res = ui.selectable_label(!r.own_colors, "Style");
            if res.clicked() {
                r.own_colors = false;
            }
            mark.saw(&res, !r.own_colors);
            for (up, down, name) in SETS {
                let res = ui.selectable_label(r.own_colors && r.up == up && r.down == down, name);
                if res.clicked() {
                    (r.own_colors, r.up, r.down) = (true, up, down);
                }
                mark.saw(&res, r.own_colors && r.up == up && r.down == down);
            }
            mark.end(ui, "replay-colors");
        });
        ui.horizontal(|ui| {
            if ui.color_edit_button_srgb(&mut r.up).changed() | ui.color_edit_button_srgb(&mut r.down).changed() {
                r.own_colors = true;
            }
            head(ui, pal, "up and down, your own");
        });
    }

    /// The chart, the words and the rest.
    fn replay_details(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let second = self.state.second_currency.clone();
        let r = &mut self.replay.c;
        egui::Grid::new("replay-drops").num_columns(2).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
            drop_down(ui, "Timeframe", &mut r.tf, &[("", "Auto"), ("M1", "1m"), ("M5", "5m"), ("M15", "15m"), ("M30", "30m"), ("H1", "1H"), ("H4", "4H")]);
            drop_down(ui, "Zoom", &mut r.scale, &[("", "Auto"), ("close", "Close"), ("normal", "Normal"), ("wide", "Wide"), ("fit", "All")]);
            drop_down(ui, "Profit as", &mut r.unit, &[("money", "Money"), ("percent", "%"), ("pips", "Pips"), ("hide", "Hidden")]);
        });
        if r.unit == "money" && !second.is_empty() {
            motion::check(ui, &mut r.second, format!("In {second}"));
        }
        head(ui, pal, "Averages");
        ui.horizontal_wrapped(|ui| {
            for (n, on) in EMA.iter().zip(&mut r.ema) {
                if ui.selectable_label(*on, n.to_string()).clicked() {
                    *on = !*on;
                }
            }
        });
        ui.horizontal(|ui| {
            kit::switch(ui, &mut r.sltp, "Show stop loss and take profit");
            ui.label("Show stop loss and take profit");
        });
        let ledger = r.style == "ledger";
        for (text, hint, on) in [(&mut r.title, "Title", true), (&mut r.watermark, "Watermark, like your @name", true), (&mut r.note, "Your note", ledger)] {
            if on {
                ui.add(egui::TextEdit::singleline(text).hint_text(hint).margin(8).desired_width(f32::INFINITY));
            }
        }
        head(ui, pal, "Motion");
        pick(ui, &mut r.smooth, &[(false, "Fast (30 fps)"), (true, "Smooth (60 fps)")]);
        egui::CollapsingHeader::new("Advanced").id_salt("replay-more").show(ui, |ui| {
            ui.add(egui::Slider::new(&mut r.before, 5..=150).text("candles before"));
            ui.add(egui::Slider::new(&mut r.after, 0..=100).text("candles after"));
            ui.add(egui::Slider::new(&mut r.length, 0..=60).text("seconds (0 = auto)"));
            ui.add(egui::TextEdit::singleline(&mut r.music).hint_text("Music file: paste its path").margin(8).desired_width(f32::INFINITY));
        });
        ui.add_space(4.0);
        if ui.button("Reset").on_hover_text("Put the look and the details back as they were at first").clicked() {
            // The period belongs to the list of trades, not to the look.
            *r = Choices { days: r.days, ..Choices::default() };
        }
    }
}

const STYLES: [(&str, &str); 3] = [("night", "Night Desk"), ("terminal", "Terminal"), ("ledger", "Ledger")];

fn head(ui: &mut egui::Ui, pal: Palette, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(pal.mute));
}

/// A named dropdown, as one row of a grid.
fn drop_down(ui: &mut egui::Ui, name: &str, now: &mut Word, of: &[(Word, &str)]) {
    ui.label(name);
    let text = of.iter().find(|o| o.0 == *now).map_or("", |o| o.1);
    named(
        egui::ComboBox::from_id_salt(("replay", name)).width(140.0).selected_text(text).show_ui(ui, |ui| {
            for &(value, text) in of {
                ui.selectable_value(now, value, text);
            }
        })
        .response,
        name,
    );
    ui.end_row();
}

/// A blank of the video's shape, where its picture will be.
fn placeholder(paint: &egui::Painter, room: Rect, shape: f32, color: Color32) {
    let wide = room.width().min(room.height() * shape);
    paint.rect_filled(Rect::from_center_size(room.center(), vec2(wide, wide / shape)), 6.0, color);
}

/// The largest box of the picture's shape inside `room`.
fn fit(t: &egui::TextureHandle, room: Rect) -> Rect {
    let size = t.resolution_vec2();
    Rect::from_center_size(room.center(), size * (room.width() / size.x).min(room.height() / size.y))
}

#[cfg(test)]
mod tests {
    use super::Choices;

    #[test]
    fn choices_come_back_and_bad_ones_are_dropped() {
        let c = Choices { style: "ledger", tf: "M5", smooth: true, title: "Mine".into(), ..Choices::default() };
        let kept = serde_json::to_value(&c).unwrap();
        assert_eq!(serde_json::from_value::<Choices>(kept).unwrap(), c);
        assert!(serde_json::from_value::<Choices>(serde_json::json!({ "style": "other" })).is_err());
    }
}
