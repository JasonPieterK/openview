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

/// Frequencies played one after another, and how long each lasts, in the tone chosen: an index
/// into `chart_set::TONES`. The first has a tune of its own for every cue; in the others the
/// height tells a loss or a refusal (low) from a gain (high).
#[cfg_attr(not(windows), allow(dead_code))]
fn notes(cue: Cue, tone: u8) -> (Vec<f32>, f32) {
    let (own, each): (&[f32], f32) = match cue {
        Cue::Filled => (&[660.0, 990.0], 0.07),
        Cue::Rejected => (&[220.0, 180.0], 0.14),
        Cue::StopHit => (&[520.0, 390.0, 300.0], 0.11),
        Cue::TargetHit => (&[660.0, 830.0, 990.0], 0.09),
        Cue::Alert => (&[880.0, 0.0, 880.0], 0.1),
        Cue::Tap => (&[], 0.0),
    };
    let (tune, each): (&[f32], f32) = match tone {
        1 => (&[1568.0, 0.0, 1568.0, 0.0, 1568.0, 0.0, 1568.0], 0.055),
        2 => (&[1047.0], 0.6),
        3 => (&[784.0, 659.0, 523.0], 0.18),
        4 => (&[1319.0], 0.28),
        5 => (&[1760.0], 0.06),
        _ => return (own.to_vec(), each),
    };
    let height = match cue {
        Cue::Rejected => 0.5,
        Cue::StopHit => 0.67,
        Cue::TargetHit => 1.26,
        _ => 1.0,
    };
    (if own.is_empty() { Vec::new() } else { tune.iter().map(|f| f * height).collect() }, each)
}

/// A 16-bit mono WAV file.
#[cfg_attr(not(windows), allow(dead_code))]
fn wav(cue: Cue, tone: u8, volume: f32) -> Vec<u8> {
    const RATE: u32 = 22_050;
    let (freqs, seconds) = notes(cue, tone);
    let each = (RATE as f32 * seconds) as usize;
    let mut data = Vec::with_capacity(freqs.len() * each * 2);
    for &f in &freqs {
        for i in 0..each {
            // A quick rise and fall, so notes do not click.
            let edge = (i.min(each - i) as f32 / 200.0).min(1.0);
            // The bells ring out.
            let ring = if matches!(tone, 2..=4) { (-4.0 * i as f32 / each as f32).exp() } else { 1.0 };
            let v = (std::f32::consts::TAU * f * i as f32 / RATE as f32).sin() * edge * ring * 0.5 * volume.clamp(0.0, 1.0);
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
pub fn play(cue: Cue, tone: u8, volume: f32, _vibrate: bool) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundA(sound: *const u8, module: *const core::ffi::c_void, flags: u32) -> i32;
    }
    const ASYNC: u32 = 0x0001;
    const NO_DEFAULT: u32 = 0x0002;
    const MEMORY: u32 = 0x0004;
    // Kept for the life of the app: Windows reads them while they play. Twenty steps of
    // loudness, so there are never many.
    static FILES: Mutex<Option<HashMap<(u8, u8, u8), &'static [u8]>>> = Mutex::new(None);
    let step = (volume.clamp(0.0, 1.0) * 20.0).round() as u8;
    if step == 0 || cue == Cue::Tap {
        return;
    }
    let Ok(mut files) = FILES.lock() else { return };
    let file = *files.get_or_insert_with(HashMap::new).entry((cue as u8, tone, step)).or_insert_with(|| Box::leak(wav(cue, tone, f32::from(step) / 20.0).into_boxed_slice()));
    {
        // SAFETY: a complete WAV in static memory, as SND_MEMORY with SND_ASYNC needs.
        unsafe { PlaySoundA(file.as_ptr(), std::ptr::null(), ASYNC | NO_DEFAULT | MEMORY) };
    }
}

#[cfg(target_os = "android")]
pub fn play(cue: Cue, sound: u8, volume: f32, vibrate: bool) {
    use jni::objects::{GlobalRef, JObject, JValue};
    use std::sync::Mutex;
    // The player, and the loudness (0 to 100) it was made for.
    static TONE: Mutex<Option<(GlobalRef, i32)>> = Mutex::new(None);
    let loud = (volume.clamp(0.0, 1.0) * 100.0) as i32;
    let (ms, tone, length): (i64, i32, i32) = match cue {
        Cue::Tap => (8, 0, 0),
        Cue::Filled => (30, 24, 150),
        Cue::Rejected => (200, 97, 250),
        Cue::StopHit => (250, 97, 300),
        Cue::TargetHit => (120, 25, 200),
        Cue::Alert => (300, 25, 300),
    };
    // Android's own tones: the choice picks one of them.
    let tone = match sound {
        1 => 86,
        2 => 21,
        3 => 25,
        4 => 24,
        5 => 28,
        _ => tone,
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
        if loud > 0 && length > 0 {
            let Ok(mut held) = TONE.lock() else { return Ok(()) };
            if held.as_ref().is_none_or(|h| h.1 != loud) {
                if let Some((old, _)) = held.take() {
                    env.call_method(&old, "release", "()V", &[])?;
                }
                // Stream 5 is notifications.
                let made = env.new_object("android/media/ToneGenerator", "(II)V", &[JValue::Int(5), JValue::Int(loud)])?;
                *held = Some((env.new_global_ref(made)?, loud));
            }
            if let Some((player, _)) = held.as_ref() {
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
pub fn play(_cue: Cue, _tone: u8, _volume: f32, _vibrate: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_are_well_formed_wav_files() {
        for cue in [Cue::Filled, Cue::Rejected, Cue::StopHit, Cue::TargetHit, Cue::Alert] {
            for tone in 0..openview::chart_set::TONES.len() as u8 {
                let f = wav(cue, tone, 1.0);
                assert_eq!(&f[..4], b"RIFF");
                assert_eq!(u32::from_le_bytes(f[40..44].try_into().unwrap()) as usize, f.len() - 44);
                assert!(f.len() > 1000, "{cue:?} {tone}");
                // The slider's loudness is in the samples.
                let peak = |f: &[u8]| f[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap();
                assert!(peak(&f) > peak(&wav(cue, tone, 0.4)) * 2);
            }
        }
    }
}
