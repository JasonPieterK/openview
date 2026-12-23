//! All movement eases out and can be interrupted: each frame heads for the newest target.

use eframe::egui::{self, emath::easing, Id};

/// Seconds for dialogs and fades.
pub const TIME: f32 = 0.24;

/// Smoothly follow `target`; the first call starts on it.
pub fn follow(ctx: &egui::Context, id: Id, target: f64, rate: f32) -> f64 {
    let still = ctx.global_style().animation_time <= 0.0;
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    let prev = ctx.data(|d| d.get_temp::<f64>(id)).filter(|p| p.is_finite());
    let next = match prev {
        Some(p) if !still => {
            let n = p + (target - p) * f64::from(1.0 - (-rate * dt).exp());
            if (target - n).abs() <= target.abs().max(1.0) * 1e-6 {
                target
            } else {
                ctx.request_repaint();
                n
            }
        }
        _ => target,
    };
    ctx.data_mut(|d| d.insert_temp(id, next));
    next
}

/// 0 to 1 while `on`, back to 0 when it ends.
pub fn presence(ctx: &egui::Context, id: Id, on: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, on, TIME.min(ctx.global_style().animation_time * 1.1), easing::cubic_out)
}

/// Eased progress of something that started `age` seconds ago.
pub fn entered(ctx: &egui::Context, age: f32, seconds: f32) -> f32 {
    if ctx.global_style().animation_time <= 0.0 || age >= seconds {
        return 1.0;
    }
    ctx.request_repaint();
    easing::cubic_out(age / seconds)
}
