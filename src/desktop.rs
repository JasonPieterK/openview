//! Window setup on Windows and Linux.

use crate::app;

/// Problems are written next to the settings, since a windowed app has no console.
fn log(text: &str) {
    let path = openview::state::State::path().with_file_name("error.log");
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(f, "{} {text}", chrono::Local::now().format("%F %T"));
    }
}

fn run(renderer: eframe::Renderer) -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("OpenView")
            .with_app_id("openview")
            .with_inner_size(if std::env::var_os("OPENVIEW_PHONE").is_some() { [412.0, 880.0] } else { [1440.0, 880.0] })
            .with_min_inner_size(if std::env::var_os("OPENVIEW_PHONE").is_some() { [360.0, 640.0] } else { [900.0, 560.0] })
            .with_icon(icon),
        renderer,
        ..Default::default()
    };
    eframe::run_native("OpenView", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// DirectX (through wgpu) draws faster and more reliably than OpenGL on Windows. If it
/// cannot start, which would leave a blank window, the app restarts itself on OpenGL.
pub fn desktop_main() {
    if std::env::args().any(|a| a == "--mcp") {
        openview::agent::stdio();
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(&info.to_string());
        previous(info);
    }));
    let chosen = std::env::var("OPENVIEW_RENDERER").ok();
    let wgpu = match chosen.as_deref() {
        Some("gl") => false,
        Some("wgpu") => true,
        _ => cfg!(windows),
    };
    let renderer = if wgpu { eframe::Renderer::Wgpu } else { eframe::Renderer::Glow };
    let result = std::panic::catch_unwind(|| run(renderer).map_err(|e| e.to_string())).unwrap_or_else(|_| Err("crashed".into()));
    if let Err(e) = result {
        log(&format!("{renderer:?} renderer: {e}"));
        // One retry only, and not if OpenGL was already the choice.
        if wgpu && chosen.is_none() {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).env("OPENVIEW_RENDERER", "gl").spawn();
            }
        }
    }
}
