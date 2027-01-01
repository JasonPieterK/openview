//! The installer's window: one card over the NSIS setup, which it carries and runs silently.
//! NSIS still does the installing, so updates, the uninstaller and force close stay as they
//! were. Built by `scripts/build-installer.sh`.
#![cfg_attr(windows, windows_subsystem = "windows")]

use eframe::egui::{self, vec2, Color32, RichText};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, SystemTime};

const PAYLOAD: &[u8] = include_bytes!(env!("SETUP_PAYLOAD"));
const INK: Color32 = Color32::from_rgb(0xec, 0xec, 0xec);
const MUTE: Color32 = Color32::from_rgb(0x8b, 0x8b, 0x8b);
const BACK: Color32 = Color32::from_rgb(0x18, 0x18, 0x18);

/// Write the NSIS setup to a folder of its own, run it, and take it away again.
fn run(args: &[String]) -> Result<i32, String> {
    let dir: PathBuf = std::env::temp_dir().join(format!("openview-setup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("OpenView-Setup-core.exe");
    let written = std::fs::write(&file, PAYLOAD);
    // Elsewhere than Windows a stand-in script tries the window out.
    #[cfg(unix)]
    let written = written.and_then(|_| std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o700)));
    let done = written.and_then(|_| Command::new(&file).args(args).status());
    let _ = std::fs::remove_dir_all(&dir);
    done.map(|s| s.code().unwrap_or(1)).map_err(|e| e.to_string())
}

enum Step {
    Ask,
    Working(Receiver<Result<i32, String>>, Bar),
    /// It did not finish, most likely because OpenView is open.
    Stopped(String),
}

/// How far the files are: the bytes NSIS has written since it began, of all it will write.
struct Bar {
    folder: PathBuf,
    since: SystemTime,
    total: u64,
    done: f32,
}

impl Bar {
    fn new(metatrader: bool) -> Bar {
        let size = |v: Option<&str>| v.and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let mt5 = if metatrader { size(option_env!("SETUP_SIZE_MT5")) } else { 0 };
        // A second's slack: some disks keep times coarsely.
        let since = SystemTime::now() - Duration::from_secs(1);
        Bar { folder: folder(), since, total: size(option_env!("SETUP_SIZE_APP")) + mt5, done: 0.0 }
    }

    /// Never goes back, and is only full when the setup has ended.
    fn look(&mut self) -> f32 {
        if self.total > 0 {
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
    }
}

fn wide_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(text).size(15.0).strong().color(BACK)).fill(INK).corner_radius(8).min_size(vec2(280.0, 40.0))).clicked()
}

impl eframe::App for Setup {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Step::Working(rx, _) = &self.step {
            match rx.try_recv() {
                Ok(Ok(0)) => return ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Ok(Ok(code)) => self.step = Step::Stopped(format!("Setup stopped (code {code}). OpenView may still be open.")),
                Ok(Err(e)) => self.step = Step::Stopped(e),
                Err(_) => (),
            }
        }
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
                match &mut self.step {
                    Step::Ask => {
                        if wide_button(ui, &format!("{}  Install", egui_phosphor::regular::DOWNLOAD_SIMPLE)) {
                            self.install(&ctx, false);
                        }
                        ui.add_space(10.0);
                        if ui.add(egui::Button::new(RichText::new("Options").color(MUTE)).frame(false)).clicked() {
                            self.options = !self.options;
                        }
                        if self.options {
                            ui.checkbox(&mut self.metatrader, "MetaTrader 5 link");
                            ui.checkbox(&mut self.desktop, "Desktop shortcut");
                        }
                    }
                    Step::Working(_, bar) => {
                        let done = bar.look();
                        let word = if done == 0.0 { "Starting".to_string() } else { format!("Installing {:.0}%", done * 100.0) };
                        ui.label(RichText::new(word).size(16.0).strong());
                        ui.add_space(12.0);
                        let (rect, _) = ui.allocate_exact_size(vec2(280.0, 8.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(0x2a, 0x2a, 0x2a));
                        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, vec2(rect.width() * done, rect.height())), 4.0, INK);
                        ctx.request_repaint_after(Duration::from_millis(100));
                        ui.add_space(8.0);
                        ui.label(RichText::new("OpenView opens by itself when done.").size(12.0).color(MUTE));
                    }
                    Step::Stopped(why) => {
                        ui.label(RichText::new(why.as_str()).size(12.0));
                        ui.add_space(12.0);
                        if wide_button(ui, "Close OpenView and install") {
                            self.install(&ctx, true);
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("Open trades stay with your broker.").size(11.0).color(MUTE));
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
    Setup { step: Step::Ask, options: false, metatrader: true, desktop: true, logo: None }
}
