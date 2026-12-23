//! Short sounds, and vibration on the phone. Tones are made in code.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cue {
    Filled,
    Rejected,
    StopHit,
    TargetHit,
    Alert,
    /// A touch on the phone: vibration only.
    Tap,
}

/// Frequencies played one after another, and how long each lasts.
#[cfg_attr(not(windows), allow(dead_code))]
fn notes(cue: Cue) -> (&'static [f32], f32) {
    match cue {
        Cue::Filled => (&[660.0, 990.0], 0.07),
        Cue::Rejected => (&[220.0, 180.0], 0.14),
        Cue::StopHit => (&[520.0, 390.0, 300.0], 0.11),
        Cue::TargetHit => (&[660.0, 830.0, 990.0], 0.09),
        Cue::Alert => (&[880.0, 0.0, 880.0], 0.1),
        Cue::Tap => (&[], 0.0),
    }
}

/// A 16-bit mono WAV file.
#[cfg_attr(not(windows), allow(dead_code))]
fn wav(cue: Cue) -> Vec<u8> {
    const RATE: u32 = 22_050;
    let (freqs, seconds) = notes(cue);
    let each = (RATE as f32 * seconds) as usize;
    let mut data = Vec::with_capacity(freqs.len() * each * 2);
    for &f in freqs {
        for i in 0..each {
            // A quick rise and fall, so notes do not click.
            let edge = (i.min(each - i) as f32 / 200.0).min(1.0);
            let v = (std::f32::consts::TAU * f * i as f32 / RATE as f32).sin() * edge * 0.25;
            data.extend_from_slice(&((v * f32::from(i16::MAX)) as i16).to_le_bytes());
        }
    }
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for v in [16u32, 0x0001_0001, RATE, RATE * 2, 0x0010_0002] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.append(&mut data);
    out
}

#[cfg(windows)]
pub fn play(cue: Cue, sound: bool, _vibrate: bool) {
    use std::sync::OnceLock;
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundA(sound: *const u8, module: *const core::ffi::c_void, flags: u32) -> i32;
    }
    const ASYNC: u32 = 0x0001;
    const NO_DEFAULT: u32 = 0x0002;
    const MEMORY: u32 = 0x0004;
    // Kept for the life of the app: Windows reads them while they play.
    static FILES: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    if !sound || cue == Cue::Tap {
        return;
    }
    let files = FILES.get_or_init(|| [Cue::Filled, Cue::Rejected, Cue::StopHit, Cue::TargetHit, Cue::Alert].map(wav).into());
    if let Some(file) = files.get(cue as usize) {
        // SAFETY: a complete WAV in static memory, as SND_MEMORY with SND_ASYNC needs.
        unsafe { PlaySoundA(file.as_ptr(), std::ptr::null(), ASYNC | NO_DEFAULT | MEMORY) };
    }
}

#[cfg(target_os = "android")]
pub fn play(cue: Cue, sound: bool, vibrate: bool) {
    use jni::objects::{GlobalRef, JObject, JValue};
    use std::sync::OnceLock;
    static TONE: OnceLock<GlobalRef> = OnceLock::new();
    let (ms, tone, length): (i64, i32, i32) = match cue {
        Cue::Tap => (8, 0, 0),
        Cue::Filled => (30, 24, 150),
        Cue::Rejected => (200, 97, 250),
        Cue::StopHit => (250, 97, 300),
        Cue::TargetHit => (120, 25, 200),
        Cue::Alert => (300, 25, 300),
    };
    let ctx = ndk_context::android_context();
    // SAFETY: both pointers come from the running activity and live as long as it does.
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }) else { return };
    let Ok(mut env) = vm.attach_current_thread() else { return };
    let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
    let done = (|| -> jni::errors::Result<()> {
        if vibrate {
            let name = env.new_string("vibrator")?;
            let service = env.call_method(&activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&name)])?.l()?;
            env.call_method(&service, "vibrate", "(J)V", &[JValue::Long(ms)])?;
        }
        if sound && length > 0 {
            if TONE.get().is_none() {
                // Stream 5 is notifications.
                let made = env.new_object("android/media/ToneGenerator", "(II)V", &[JValue::Int(5), JValue::Int(70)])?;
                let _ = TONE.set(env.new_global_ref(made)?);
            }
            if let Some(player) = TONE.get() {
                env.call_method(player, "startTone", "(II)Z", &[JValue::Int(tone), JValue::Int(length)])?;
            }
        }
        Ok(())
    })();
    if done.is_err() {
        let _ = env.exception_clear();
    }
}

#[cfg(not(any(windows, target_os = "android")))]
pub fn play(_cue: Cue, _sound: bool, _vibrate: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_are_well_formed_wav_files() {
        for cue in [Cue::Filled, Cue::Rejected, Cue::StopHit, Cue::TargetHit, Cue::Alert] {
            let f = wav(cue);
            assert_eq!(&f[..4], b"RIFF");
            assert_eq!(u32::from_le_bytes(f[40..44].try_into().unwrap()) as usize, f.len() - 44);
            assert!(f.len() > 1000, "{cue:?}");
        }
    }
}
