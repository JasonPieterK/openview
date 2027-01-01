//! When to draw. Prices come many times a second, from several threads; a frame shows all
//! that have come since the last one. The first price after a pause is drawn at once, and those
//! that follow share frames, so none waits longer than `GAP`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Between two frames that only prices ask for: about 15 a second.
const GAP: Duration = Duration::from_millis(66);
/// What belongs together arrives within this time.
const TOGETHER: Duration = Duration::from_millis(8);
/// A frame this late was lost, and is asked for again.
const LOST: Duration = Duration::from_millis(100);

pub struct Pace {
    start: Instant,
    /// When the last frame took the news, in microseconds since `start`.
    drawn: AtomicU64,
    /// When the frame already asked for is due; 0 when there is none.
    due: AtomicU64,
}

impl Pace {
    pub fn new() -> Pace {
        Pace { start: Instant::now(), drawn: AtomicU64::new(0), due: AtomicU64::new(0) }
    }

    fn at(&self, now: Instant) -> u64 {
        now.saturating_duration_since(self.start).as_micros() as u64
    }

    /// News is there. How soon to draw it, or None when a frame soon enough is on its way.
    /// `at_once`: not a price, but an answer or a change that the person waits for.
    pub fn wake(&self, now: Instant, at_once: bool) -> Option<Duration> {
        let now = self.at(now);
        let soon = now + TOGETHER.as_micros() as u64;
        // The first frame of all waits for nothing.
        let next = match self.drawn.load(Ordering::SeqCst) {
            0 => soon,
            drawn => drawn + GAP.as_micros() as u64,
        };
        let when = if at_once { soon } else { soon.max(next) };
        let set = self.due.try_update(Ordering::SeqCst, Ordering::SeqCst, |due| {
            let coming = due != 0 && due <= when && now < due + LOST.as_micros() as u64;
            (!coming).then_some(when)
        });
        set.is_ok().then(|| Duration::from_micros(when - now))
    }

    /// A frame begins, for whatever reason, and takes all the news there is.
    pub fn drawn(&self, now: Instant) {
        self.drawn.store(self.at(now).max(1), Ordering::SeqCst);
        self.due.store(0, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_price_after_a_pause_is_drawn_at_once() {
        let p = Pace::new();
        let t = p.start + 1000 * MS;
        p.drawn(t);
        assert_eq!(p.wake(t + 500 * MS, false), Some(TOGETHER));
        assert_eq!(p.wake(t + 501 * MS, false), None, "the same frame shows this one too");
    }

    #[test]
    fn a_stream_of_prices_shares_frames_and_none_is_late() {
        let p = Pace::new();
        let (mut frames, mut asked, mut waiting) = (0, None, None);
        // A price each 3 ms for a second. A frame begins when asked for.
        for ms in 0..1000u32 {
            let now = p.start + (1000 + ms) * MS;
            if asked.is_some_and(|at| at <= now) {
                p.drawn(now);
                let since: Instant = waiting.take().unwrap();
                assert!(now - since <= GAP + MS, "a price waited {:?}", now - since);
                (frames, asked) = (frames + 1, None);
            }
            if ms % 3 == 0 {
                waiting.get_or_insert(now);
                if let Some(after) = p.wake(now, false) {
                    asked = Some(now + after);
                }
            }
        }
        assert!((13..=16).contains(&frames), "{frames} frames");
    }

    #[test]
    fn an_answer_does_not_wait_for_the_next_price() {
        let p = Pace::new();
        let t = p.start + 1000 * MS;
        p.drawn(t);
        assert_eq!(p.wake(t + 10 * MS, false), Some(56 * MS));
        assert_eq!(p.wake(t + 12 * MS, true), Some(TOGETHER));
        assert_eq!(p.wake(t + 13 * MS, true), None);
        assert_eq!(p.wake(t + 14 * MS, false), None);
    }

    #[test]
    fn a_frame_that_never_came_is_asked_for_again() {
        let p = Pace::new();
        let t = p.start + 1000 * MS;
        p.drawn(t);
        assert!(p.wake(t + 200 * MS, false).is_some());
        assert!(p.wake(t + 250 * MS, false).is_none());
        assert!(p.wake(t + 400 * MS, false).is_some());
        // Prices after a frame that another cause asked for ask anew.
        p.drawn(t + 410 * MS);
        assert_eq!(p.wake(t + 411 * MS, false), Some(65 * MS));
    }
}
