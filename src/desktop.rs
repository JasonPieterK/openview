//! Window setup on Windows and Linux.

use crate::app;
use eframe::{egui_wgpu::{SurfaceConfig, WgpuConfiguration, WgpuSetupCreateNew}, wgpu};
use openview::errors;
use std::sync::Arc;

fn run(renderer: eframe::Renderer) -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("OpenView")
        .with_app_id("openview")
        .with_inner_size(if std::env::var_os("OPENVIEW_PHONE").is_some() { [412.0, 880.0] } else { [1440.0, 880.0] })
        .with_min_inner_size(if std::env::var_os("OPENVIEW_PHONE").is_some() { [360.0, 640.0] } else { [700.0, 560.0] })
        .with_icon(icon);
    // For a script that must not disturb the person: opens outside the screen, without focus.
    if std::env::var_os("OPENVIEW_QUIET").is_some() {
        viewport = viewport.with_active(false).with_position([-20_000.0, 0.0]);
    }
    let options = eframe::NativeOptions { viewport, renderer, wgpu_options: graphics(), ..Default::default() };
    eframe::run_native("OpenView", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// wgpu set up for a window that is mostly text and lines, not for a game: small blocks of
/// memory, no picture waiting behind the one on screen, and on Windows DirectX alone, on the
/// graphics chip that drives the screen. As it comes it would load the Vulkan and OpenGL
/// drivers beside it, and wake a second, faster chip. `WGPU_BACKEND` and `WGPU_POWER_PREF`
/// still choose.
fn graphics() -> WgpuConfiguration {
    let mut create = WgpuSetupCreateNew::without_display_handle();
    if cfg!(windows) {
        create.instance_descriptor.backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12);
    }
    create.power_preference = wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::None);
    let device = create.device_descriptor.clone();
    create.device_descriptor = Arc::new(move |adapter| wgpu::DeviceDescriptor { memory_hints: wgpu::MemoryHints::MemoryUsage, ..device(adapter) });
    WgpuConfiguration { wgpu_setup: create.into(), surface: SurfaceConfig::LOW_LATENCY, ..Default::default() }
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
        errors::CRASH.report(&info.to_string());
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
        errors::GRAPHICS.report(&format!("{renderer:?}: {e}"));
        // One retry only, and not if OpenGL was already the choice.
        if wgpu && chosen.is_none() {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).env("OPENVIEW_RENDERER", "gl").spawn();
            }
        }
    }
}
