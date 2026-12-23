//! Android start-up: where to keep files, and the pairing link from the camera.

use eframe::egui;
use jni::objects::{JObject, JString};
use openview::relay::{self, Link};
use winit::platform::android::activity::AndroidApp;

/// The `openview://` address the app was opened with, if any.
fn opened_with(app: &AndroidApp) -> Option<String> {
    // SAFETY: both pointers come from the running activity and outlive this call.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let intent = env.call_method(&activity, "getIntent", "()Landroid/content/Intent;", &[]).ok()?.l().ok()?;
    if intent.is_null() {
        return None;
    }
    let data = env.call_method(&intent, "getDataString", "()Ljava/lang/String;", &[]).ok()?.l().ok()?;
    if data.is_null() {
        return None;
    }
    let text: String = env.get_string(&JString::from(data)).ok()?.into();
    Some(text)
}

#[no_mangle]
fn android_main(app: AndroidApp) {
    if let Some(dir) = app.internal_data_path() {
        std::env::set_var("OPENVIEW_STATE", dir.join("state.json"));
        std::env::set_var("HOME", &dir);
    }
    if let Some(link) = opened_with(&app).as_deref().and_then(Link::parse) {
        relay::save_link(&relay::link_path(), Some(&link));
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
