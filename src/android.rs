//! Android start-up: where to keep files.

use eframe::egui;
use winit::platform::android::activity::AndroidApp;

#[no_mangle]
fn android_main(app: AndroidApp) {
    if let Some(dir) = app.internal_data_path() {
        std::env::set_var("OPENVIEW_STATE", dir.join("state.json"));
        std::env::set_var("HOME", &dir);
    }
    let options = eframe::NativeOptions { android_app: Some(app), renderer: eframe::Renderer::Glow, ..Default::default() };
    let _ = eframe::run_native(
        "OpenView",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_zoom_factor(1.0);
            cc.egui_ctx.all_styles_mut(|s: &mut egui::Style| s.spacing.interact_size.y = 40.0);
            Ok(Box::new(crate::app::App::new(cc)))
        }),
    );
}
