//! Android start-up: where to keep files, and where the screen is covered.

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

/// Pixels covered on each side (left, top, right, bottom) by the status bar, the camera
/// cutout, the navigation buttons or gesture bar, and the keyboard. Asked from this
/// device, so it follows its shape, rotation and navigation mode.
pub fn insets() -> [i32; 4] {
    use jni::objects::{JObject, JValue};
    let ctx = ndk_context::android_context();
    // SAFETY: both pointers come from the running activity and live as long as it does.
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }) else { return [0; 4] };
    let Ok(mut env) = vm.attach_current_thread() else { return [0; 4] };
    let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
    let got = env.with_local_frame(16, |env| -> jni::errors::Result<[i32; 4]> {
        let window = env.call_method(&activity, "getWindow", "()Landroid/view/Window;", &[])?.l()?;
        let view = env.call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?.l()?;
        let all = env.call_method(&view, "getRootWindowInsets", "()Landroid/view/WindowInsets;", &[])?.l()?;
        if all.is_null() {
            return Ok([0; 4]);
        }
        let sdk = env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
        if sdk >= 30 {
            // System bars, keyboard and display cutout.
            let kinds = 7 | 8 | 128;
            let sides = env.call_method(&all, "getInsets", "(I)Landroid/graphics/Insets;", &[JValue::Int(kinds)])?.l()?;
            let mut out = [0; 4];
            for (slot, name) in out.iter_mut().zip(["left", "top", "right", "bottom"]) {
                *slot = env.get_field(&sides, name, "I")?.i()?;
            }
            Ok(out)
        } else {
            let mut out = [0; 4];
            for (slot, name) in out.iter_mut().zip(["getSystemWindowInsetLeft", "getSystemWindowInsetTop", "getSystemWindowInsetRight", "getSystemWindowInsetBottom"]) {
                *slot = env.call_method(&all, name, "()I", &[])?.i()?;
            }
            Ok(out)
        }
    });
    got.unwrap_or_else(|_| {
        let _ = env.exception_clear();
        [0; 4]
    })
}
