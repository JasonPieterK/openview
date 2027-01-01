//! The installer's window: one card over the NSIS setup, which it carries and runs silently.
//! NSIS still does the installing, so updates, the uninstaller and force close stay as they
//! were. Built by `scripts/build-installer.sh`.
#![cfg_attr(windows, windows_subsystem = "windows")]

use eframe::egui::{self, vec2, Color32, RichText};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant, SystemTime};

const PAYLOAD: &[u8] = include_bytes!(env!("SETUP_PAYLOAD"));
const INK: Color32 = Color32::from_rgb(0xec, 0xec, 0xec);
const MUTE: Color32 = Color32::from_rgb(0x8b, 0x8b, 0x8b);
const BACK: Color32 = Color32::from_rgb(0x18, 0x18, 0x18);

/// Write the NSIS setup to a folder of its own, run it, and take it away again.
fn run(args: &[String]) -> std::io::Result<i32> {
    let dir: PathBuf = std::env::temp_dir().join(format!("openview-setup-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("OpenView-Setup-core.exe");
    let written = std::fs::write(&file, PAYLOAD);
    // Elsewhere than Windows a stand-in script tries the window out.
    #[cfg(unix)]
    let written = written.and_then(|_| std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o700)));
    let done = written.and_then(|_| Command::new(&file).args(args).status());
    let _ = std::fs::remove_dir_all(&dir);
    done.map(|s| s.code().unwrap_or(1))
}

enum Step {
    Ask,
    Working(Receiver<std::io::Result<i32>>, Bar),
    Stopped(Stop),
    /// The files are in: a tick, then the window goes.
    Done(f64),
}

/// What went wrong, in plain words, and what the button under it does.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Stop {
    why: &'static str,
    button: &'static str,
    /// End a running OpenView first.
    force: bool,
}

const AGAIN: &str = "Try again";
const CLOSE_AND_INSTALL: &str = "Close OpenView and install";

/// NSIS ended with an error: silently, that is nearly always OpenView still holding its files.
fn stopped(code: i32) -> Stop {
    let why = if code == 2 {
        "OpenView is still open, so its files could not be replaced. Close it, or use the button below."
    } else {
        "Setup did not finish. Close OpenView, then use the button below."
    };
    Stop { why, button: CLOSE_AND_INSTALL, force: true }
}

/// The setup could not be started at all. The numbers are Windows' own.
fn blocked(e: &std::io::Error) -> Stop {
    let why = match e.raw_os_error() {
        // Access denied, virus found, blocked by policy or by Smart App Control.
        Some(5 | 225 | 1260 | 4551) => "Windows blocked the setup. Allow OpenView-Setup in your antivirus or Windows Security, then try again.",
        Some(39 | 112) => "The disk is full. Free some space, then try again.",
        Some(32) => "Another program is using the setup files. Wait a minute, then try again.",
        _ => "Setup could not start. Restart Windows, then try again.",
    };
    Stop { why, button: AGAIN, force: false }
}

/// What the middle of the card shows.
#[derive(Clone, Copy, PartialEq)]
enum View {
    Ask,
    Working,
    Stopped(Stop),
    Done,
}

/// Seconds for a view to go, to come, and for Options to unfold.
const OUT: f64 = 0.12;
const IN: f64 = 0.2;
const UNFOLD: f32 = 0.2;
/// Seconds the tick stays before the window closes.
const TICK: f64 = 0.9;

fn eased(age: f64, seconds: f64) -> f32 {
    egui::emath::easing::cubic_out((age / seconds).clamp(0.0, 1.0) as f32)
}

/// One view fades out, then the next fades in.
struct Fade {
    view: View,
    since: f64,
    leaving: bool,
}

impl Fade {
    fn new() -> Fade {
        Fade { view: View::Ask, since: f64::MIN, leaving: false }
    }

    /// The view to draw now and how solid it is.
    fn step(&mut self, want: View, now: f64) -> (View, f32) {
        let same = std::mem::discriminant(&self.view) == std::mem::discriminant(&want);
        if !same && !self.leaving {
            (self.leaving, self.since) = (true, now);
        }
        if self.leaving && (same || now - self.since >= OUT) {
            (self.leaving, self.since) = (false, if same { f64::MIN } else { now });
            self.view = want;
        }
        if self.leaving {
            (self.view, 1.0 - eased(now - self.since, OUT))
        } else {
            self.view = want;
            (want, eased(now - self.since, IN))
        }
    }

    fn moving(&self, now: f64) -> bool {
        self.leaving || now - self.since < IN
    }
}

/// Windows' "show animations" switch, turned off: then nothing moves, it only fades.
fn calm() -> bool {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, value: *mut std::ffi::c_void, change: u32) -> i32;
        }
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        let mut on: i32 = 1;
        // SAFETY: this action writes one BOOL to the pointer it is given.
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, std::ptr::addr_of_mut!(on).cast(), 0) };
        ok != 0 && on == 0
    }
    #[cfg(not(windows))]
    false
}

/// How far the files are: the bytes NSIS has written since it began, of all it will write.
struct Bar {
    folder: PathBuf,
    since: SystemTime,
    total: u64,
    done: f32,
    looked: Option<Instant>,
}

impl Bar {
    fn new(metatrader: bool) -> Bar {
        let size = |v: Option<&str>| v.and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let mt5 = if metatrader { size(option_env!("SETUP_SIZE_MT5")) } else { 0 };
        // A second's slack: some disks keep times coarsely.
        let since = SystemTime::now() - Duration::from_secs(1);
        Bar { folder: folder(), since, total: size(option_env!("SETUP_SIZE_APP")) + mt5, done: 0.0, looked: None }
    }

    /// Never goes back, and is only full when the setup has ended.
    fn look(&mut self) -> f32 {
        // The bar is drawn every frame; the folder is read ten times a second.
        if self.total > 0 && self.looked.is_none_or(|t| t.elapsed() >= Duration::from_millis(100)) {
            self.looked = Some(Instant::now());
            let done = written(&self.folder, self.since) as f64 / self.total as f64;
            self.done = self.done.max(done.min(0.99) as f32);
        }
        self.done
    }
}

/// Where NSIS will put OpenView: where it already is, or its usual place.
fn folder() -> PathBuf {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenView";
        if let Ok(out) = Command::new("reg").args(["query", key, "/v", "InstallLocation"]).creation_flags(0x0800_0000).output() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(at) = text.lines().find_map(|l| l.split_once("REG_SZ").map(|v| v.1.trim())) {
                return PathBuf::from(at);
            }
        }
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs").join("OpenView")
}

fn written(folder: &std::path::Path, since: SystemTime) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => written(&e.path(), since),
            Ok(m) if m.modified().is_ok_and(|t| t >= since) => m.len(),
            _ => 0,
        })
        .sum()
}

struct Setup {
    step: Step,
    options: bool,
    metatrader: bool,
    desktop: bool,
    logo: Option<egui::TextureHandle>,
    fade: Fade,
    /// The bar as drawn: it eases after the real figure.
    shown: f32,
    /// How high the opened Options are.
    options_high: f32,
    calm: bool,
}

impl Setup {
    /// `force`: end a running OpenView first.
    fn install(&mut self, ctx: &egui::Context, force: bool) {
        let flag = |name: &str, on: bool| format!("/{name}={}", u8::from(on));
        // /R starts OpenView when the files are in.
        let mut args = vec!["/S".to_string(), "/R".to_string(), flag("MT5", self.metatrader), flag("DESK", self.desktop)];
        if force {
            args.push("/FORCE".into());
        }
        let (tx, rx) = channel();
        let again = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run(&args));
            again.request_repaint();
        });
        self.step = Step::Working(rx, Bar::new(self.metatrader));
        self.shown = 0.0;
    }
}

/// The bar eases after `to`: quickly at first, then gently, and ends exactly on it.
fn follow(from: f32, to: f32, dt: f32) -> f32 {
    let next = from + (to - from) * (1.0 - (-14.0 * dt).exp());
    if (to - next).abs() < 0.004 { to } else { next }
}

fn bar(ui: &mut egui::Ui, done: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(280.0, 8.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(0x2a, 0x2a, 0x2a));
    ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, vec2(rect.width() * done, rect.height())), 4.0, INK);
}

/// A tick in a ring, drawn as far as `t`.
fn tick(ui: &mut egui::Ui, t: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(44.0, 44.0), egui::Sense::hover());
    let c = rect.center();
    let stroke = egui::Stroke::new(3.0, INK);
    ui.painter().circle_stroke(c, 20.0, egui::Stroke::new(1.5, MUTE));
    let (a, b, d) = (c + vec2(-9.0, 0.0), c + vec2(-3.0, 6.0), c + vec2(9.0, -7.0));
    let (first, second) = (a.distance(b), b.distance(d));
    let far = t.clamp(0.0, 1.0) * (first + second);
    if far > 0.0 {
        let line = if far <= first { vec![a, a.lerp(b, far / first)] } else { vec![a, b, b.lerp(d, (far - first) / second)] };
        ui.painter().add(egui::Shape::line(line, stroke));
    }
}

fn wide_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(text).size(15.0).strong().color(BACK)).fill(INK).corner_radius(8).min_size(vec2(280.0, 40.0))).clicked()
}

impl Setup {
    /// The two options open downwards and close again.
    fn unfold(&mut self, ui: &mut egui::Ui) {
        let t = ui.ctx().animate_bool_with_time_and_easing(egui::Id::unique("options"), self.options, UNFOLD, egui::emath::easing::cubic_out);
        if t <= 0.0 {
            return;
        }
        // Unfolding moves what is under it; with animations off it only fades.
        let part = if self.calm { 1.0 } else { t };
        let at = ui.cursor().min;
        let full = egui::Rect::from_min_size(at, vec2(ui.available_width(), ui.available_height()));
        let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("options-body").max_rect(full).layout(egui::Layout::top_down(egui::Align::Center)));
        inner.set_clip_rect(ui.clip_rect().intersect(egui::Rect::from_min_size(at, vec2(full.width(), self.options_high * part))));
        inner.multiply_opacity(t);
        inner.checkbox(&mut self.metatrader, "MetaTrader 5 link");
        inner.checkbox(&mut self.desktop, "Desktop shortcut");
        let high = inner.min_rect().height();
        if self.options_high != high {
            self.options_high = high;
            ui.ctx().request_repaint();
        }
        ui.add_space(high * part);
    }
}

impl eframe::App for Setup {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ui.input(|i| i.time);
        if let Step::Working(rx, _) = &self.step {
            match rx.try_recv() {
                Ok(Ok(0)) => self.step = Step::Done(now),
                Ok(Ok(code)) => self.step = Step::Stopped(stopped(code)),
                Ok(Err(e)) => self.step = Step::Stopped(blocked(&e)),
                Err(_) => (),
            }
        }
        let want = match &self.step {
            Step::Ask => View::Ask,
            Step::Working(..) => View::Working,
            Step::Stopped(stop) => View::Stopped(*stop),
            Step::Done(since) => {
                if now - since >= TICK {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                ctx.request_repaint();
                View::Done
            }
        };
        let (view, solid) = self.fade.step(want, now);
        if self.fade.moving(now) {
            ctx.request_repaint();
        }
        // A view on its way out no longer takes a press.
        let live = !self.fade.leaving;
        let working = matches!(self.step, Step::Working(..));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BACK).inner_margin(20)).show(ui, |ui| {
            // No title bar: the card itself drags the window.
            if ui.interact(ui.max_rect(), egui::Id::new("drag"), egui::Sense::drag()).drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if ui.add_enabled(!working, egui::Button::new(RichText::new(egui_phosphor::regular::X).size(16.0)).frame(false)).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.vertical_centered(|ui| {
                ui.add_space(20.0);
                let logo = self.logo.get_or_insert_with(|| {
                    let art = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
                    let image = egui::ColorImage::from_rgba_unmultiplied([art.width as usize, art.height as usize], &art.rgba);
                    ctx.load_texture("logo", image, egui::TextureOptions::LINEAR)
                });
                ui.add(egui::Image::new((logo.id(), vec2(72.0, 72.0))));
                ui.add_space(16.0);
                ui.label(RichText::new("OpenView").size(22.0).strong());
                ui.label(RichText::new("Chart and trade through MetaTrader 5").size(12.0).color(MUTE));
                ui.add_space(36.0);
                ui.multiply_opacity(solid);
                match view {
                    View::Ask => {
                        if wide_button(ui, &format!("{}  Install", egui_phosphor::regular::DOWNLOAD_SIMPLE)) && live {
                            self.install(&ctx, false);
                        }
                        ui.add_space(10.0);
                        if ui.add(egui::Button::new(RichText::new("Options").color(MUTE)).frame(false)).clicked() {
                            self.options = !self.options;
                        }
                        self.unfold(ui);
                    }
                    View::Working => {
                        let done = match &mut self.step {
                            Step::Working(_, bar) => bar.look(),
                            // Fading out: the bar stays where it was.
                            _ => self.shown,
                        };
                        let dt = ui.input(|i| i.stable_dt).min(0.05);
                        self.shown = follow(self.shown, done, dt);
                        let word = if done == 0.0 { "Starting".to_string() } else { format!("Installing {:.0}%", self.shown * 100.0) };
                        ui.label(RichText::new(word).size(16.0).strong());
                        ui.add_space(12.0);
                        bar(ui, self.shown);
                        if self.shown != done {
                            ctx.request_repaint();
                        }
                        ctx.request_repaint_after(Duration::from_millis(100));
                        ui.add_space(8.0);
                        ui.label(RichText::new("OpenView opens by itself when done.").size(12.0).color(MUTE));
                    }
                    View::Done => {
                        // The bar runs to the end, and the tick is drawn after it.
                        let since = match self.step {
                            Step::Done(since) => since,
                            _ => now,
                        };
                        self.shown = follow(self.shown, 1.0, ui.input(|i| i.stable_dt).min(0.05));
                        tick(ui, if self.calm { 1.0 } else { eased(now - since - 0.25, 0.3) });
                        ui.add_space(10.0);
                        ui.label(RichText::new("Installed").size(16.0).strong());
                        ui.add_space(12.0);
                        bar(ui, self.shown);
                    }
                    View::Stopped(stop) => {
                        ui.label(RichText::new(stop.why).size(13.0));
                        ui.add_space(12.0);
                        if wide_button(ui, stop.button) && live {
                            self.install(&ctx, stop.force);
                        }
                        if stop.force {
                            ui.add_space(6.0);
                            ui.label(RichText::new("Open trades stay with your broker.").size(11.0).color(MUTE));
                        }
                    }
                }
            });
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                ui.label(RichText::new("For you only, no admin rights. MIT licence.\nTrading is risky: you can lose money.").size(11.0).color(MUTE));
            });
        });
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The app's own updater runs this silently: hand it all to NSIS.
    if args.iter().any(|a| a == "/S") {
        std::process::exit(run(&args).unwrap_or(1));
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let viewport = egui::ViewportBuilder::default().with_title("OpenView Setup").with_inner_size([360.0, 480.0]).with_resizable(false).with_decorations(false).with_icon(icon);
    // DirectX or Vulkan first, then OpenGL; a PC where neither draws gets the plain setup.
    let shown = [eframe::Renderer::Wgpu, eframe::Renderer::Glow].into_iter().any(|renderer| {
        let options = eframe::NativeOptions { viewport: viewport.clone(), renderer, centered: true, ..Default::default() };
        eframe::run_native("OpenView Setup", options, Box::new(|cc| Ok(Box::new(window(cc))))).is_ok()
    });
    if !shown {
        std::process::exit(run(&[]).unwrap_or(1));
    }
}

fn window(cc: &eframe::CreationContext) -> Setup {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("plex".into(), egui::FontData::from_static(include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf")).into());
    fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "plex".into());
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    cc.egui_ctx.set_fonts(fonts);
    cc.egui_ctx.set_theme(egui::Theme::Dark);
    // A drag moves the window; it must not mark the words.
    cc.egui_ctx.all_styles_mut(|s| s.interaction.selectable_labels = false);
    Setup { step: Step::Ask, options: false, metatrader: true, desktop: true, logo: None, fade: Fade::new(), shown: 0.0, options_high: 0.0, calm: calm() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_plain_words_with_a_next_step() {
        for e in [5, 112, 32, 2] {
            let stop = blocked(&std::io::Error::from_raw_os_error(e));
            assert!(stop.why.ends_with("then try again.") && !stop.why.contains("os error"), "{}", stop.why);
            assert_eq!((stop.button, stop.force), (AGAIN, false));
        }
        assert!(stopped(2).force && stopped(2).why.contains("still open"));
        assert!(!stopped(1).why.contains('1'));
    }

    #[test]
    fn a_view_fades_out_before_the_next_fades_in() {
        let mut fade = Fade::new();
        assert!(fade.step(View::Ask, 1.0) == (View::Ask, 1.0));
        let (view, solid) = fade.step(View::Working, 2.0);
        assert!(view == View::Ask && solid == 1.0);
        let (view, solid) = fade.step(View::Working, 2.0 + OUT / 2.0);
        assert!(view == View::Ask && solid < 0.5);
        let (view, solid) = fade.step(View::Working, 2.0 + OUT);
        assert!(view == View::Working && solid == 0.0);
        assert!(fade.step(View::Working, 3.0) == (View::Working, 1.0));
        assert!(!fade.moving(3.0));
    }

    #[test]
    fn the_bar_eases_and_ends_on_the_figure() {
        let mut v = 0.0;
        let first = follow(v, 1.0, 0.016);
        for _ in 0..100 {
            let next = follow(v, 1.0, 0.016);
            assert!(next >= v && next <= 1.0 && next - v <= first + 1e-6);
            v = next;
        }
        assert_eq!(v, 1.0);
    }
}
