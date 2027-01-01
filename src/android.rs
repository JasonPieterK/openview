//! Android start-up: where to keep files, and where the screen is covered.

use eframe::egui;
use winit::platform::android::activity::AndroidApp;

/// The running app, for its Activity: `ndk_context` only holds the Application, which
/// has no window to measure and cannot show a sheet.
static APP: std::sync::Mutex<Option<AndroidApp>> = std::sync::Mutex::new(None);

fn running() -> Option<AndroidApp> {
    APP.lock().ok()?.clone()
}

#[no_mangle]
fn android_main(app: AndroidApp) {
    if let Ok(mut slot) = APP.lock() {
        *slot = Some(app.clone());
    }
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
            cc.egui_ctx.all_styles_mut(|s: &mut egui::Style| {
                s.spacing.interact_size.y = 40.0;
                // Room for a finger on a window's X and on boxes to tick.
                s.spacing.icon_width = 26.0;
            });
            Ok(Box::new(crate::app::App::new(cc)))
        }),
    );
}

/// Pixels covered on each side (left, top, right, bottom) by the status bar, the camera
/// cutout, the navigation buttons or gesture bar, and the keyboard. Asked from this
/// device, so it follows its shape, rotation and navigation mode.
pub fn insets() -> [i32; 4] {
    use jni::objects::{JObject, JValue};
    let Some(app) = running() else { return [0; 4] };
    // SAFETY: both pointers belong to `app`, which is held until this returns.
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }) else { return [0; 4] };
    let Ok(mut env) = vm.attach_current_thread() else { return [0; 4] };
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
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

/// Google's own account sheet: an ID token for `client_id` (the web client), carrying
/// `nonce`. Android 14 and up. Any failure is a reason to sign in through the browser.
pub fn google_id_token(client_id: &str, nonce: &str) -> Result<String, String> {
    use jni::objects::{JObject, JString, JValue};
    let app = running().ok_or("not running")?;
    // SAFETY: both pointers belong to `app`, which is held until this returns.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let done = (|| -> jni::errors::Result<Result<String, String>> {
        let sdk = env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
        if sdk < 34 {
            return Ok(Err("needs Android 14".into()));
        }
        let class = class(&mut env, &activity, "GoogleSignIn")?;
        let (client_id, nonce) = (env.new_string(client_id)?, env.new_string(nonce)?);
        let waiting = env
            .call_static_method(&class, "start", "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;)Lcom/jasonpieterk/openview/GoogleSignIn;", &[JValue::Object(&activity), JValue::Object(&client_id), JValue::Object(&nonce)])?
            .l()?;
        for _ in 0..1200 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let answer = env.call_method(&waiting, "result", "()Ljava/lang/String;", &[])?.l()?;
            if answer.is_null() {
                continue;
            }
            let text: String = env.get_string(&JString::from(answer))?.into();
            return Ok(match text.strip_prefix('T') {
                Some(token) => Ok(token.to_string()),
                None => Err(text),
            });
        }
        Ok(Err("no answer".into()))
    })();
    done.unwrap_or_else(|e| {
        let _ = env.exception_clear();
        Err(e.to_string())
    })
}

/// One of our own Java classes, from the dex built into the app.
fn class<'a>(env: &mut jni::JNIEnv<'a>, activity: &jni::objects::JObject, name: &str) -> jni::errors::Result<jni::objects::JClass<'a>> {
    use jni::objects::{JClass, JValue};
    let dex = env.byte_array_from_slice(include_bytes!(concat!(env!("OUT_DIR"), "/classes.dex")))?;
    let buffer = env.call_static_method("java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[JValue::Object(&dex)])?.l()?;
    let parent = env.call_method(activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let loader = env.new_object("dalvik/system/InMemoryDexClassLoader", "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V", &[JValue::Object(&buffer), JValue::Object(&parent)])?;
    let name = env.new_string(format!("com.jasonpieterk.openview.{name}"))?;
    Ok(JClass::from(env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?.l()?))
}

/// Give a checked APK to Android's installer. The error says what the person has to do.
pub fn install(apk: &str) -> Result<(), String> {
    use jni::objects::{JObject, JString, JValue};
    let app = running().ok_or("not running")?;
    // SAFETY: both pointers belong to `app`, which is held until this returns.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let done = (|| -> jni::errors::Result<String> {
        let class = class(&mut env, &activity, "Updater")?;
        let path = env.new_string(apk)?;
        let said = env
            .call_static_method(&class, "install", "(Landroid/app/Activity;Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&activity), JValue::Object(&path)])?
            .l()?;
        Ok(env.get_string(&JString::from(said))?.into())
    })();
    match done {
        Ok(said) if said.is_empty() => Ok(()),
        Ok(said) => Err(said),
        Err(e) => {
            let _ = env.exception_clear();
            Err(e.to_string())
        }
    }
}

/// The system's text box; `None` when it is cancelled or cannot be shown.
pub fn prompt(current: String, password: bool) -> std::sync::mpsc::Receiver<Option<String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(ask(&current, password));
    });
    rx
}

fn ask(current: &str, password: bool) -> Option<String> {
    use jni::objects::{JObject, JString, JValue};
    let app = running()?;
    // SAFETY: both pointers belong to `app`, which is held until this returns.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let done = (|| -> jni::errors::Result<Option<String>> {
        let class = class(&mut env, &activity, "TextPrompt")?;
        let current = env.new_string(current)?;
        let box_ = env
            .call_static_method(&class, "start", "(Landroid/app/Activity;Ljava/lang/String;Z)Lcom/jasonpieterk/openview/TextPrompt;", &[JValue::Object(&activity), JValue::Object(&current), JValue::Bool(password.into())])?
            .l()?;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let answer = env.call_method(&box_, "result", "()Ljava/lang/String;", &[])?.l()?;
            if !answer.is_null() {
                let text: String = env.get_string(&JString::from(answer))?.into();
                return Ok(text.strip_prefix('T').map(str::to_string));
            }
        }
    })();
    done.unwrap_or_else(|_| {
        let _ = env.exception_clear();
        None
    })
}
