use std::{
    sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering},
    time::Instant,
};

use headless::Moment;

/// Which frame of a stage is being played at any moment, told by the audio thread
/// each time it is asked for more. Neither side ever waits for the other.
#[derive(Debug)]
pub(crate) struct Clock {
    began: Instant,
    /// Odd while the rest is being changed.
    turn: AtomicU32,
    /// The first frame of what was last asked for, how many there were, and when
    /// that was, in nanoseconds. A stage that began in the middle of that, or
    /// slept through it, has not played the first of them.
    frame: AtomicI64,
    frames: AtomicU32,
    nanos: AtomicU64,
    /// When that first frame is heard, by the clock that inputs go by. 0 if nobody knows.
    heard: AtomicU64,
}

impl Clock {
    pub(crate) fn new() -> Self {
        Self {
            began: Instant::now(),
            turn: AtomicU32::new(0),
            frame: AtomicI64::new(0),
            frames: AtomicU32::new(0),
            nanos: AtomicU64::new(0),
            heard: AtomicU64::new(0),
        }
    }

    /// Only the audio thread may call this.
    pub(crate) fn tell(&self, frame: i64, frames: u32, now: Instant, heard: u64) {
        let turn = self.turn.load(Ordering::Relaxed);
        self.turn.store(turn.wrapping_add(1), Ordering::SeqCst);
        self.frame.store(frame, Ordering::SeqCst);
        self.frames.store(frames, Ordering::SeqCst);
        self.nanos.store(self.nanos(now), Ordering::SeqCst);
        self.heard.store(heard, Ordering::SeqCst);
        self.turn.store(turn.wrapping_add(2), Ordering::SeqCst);
    }

    fn nanos(&self, at: Instant) -> u64 {
        u64::try_from(at.saturating_duration_since(self.began).as_nanos()).unwrap_or(u64::MAX)
    }

    /// The frame that was being played, and how long the next answer takes to be
    /// heard. `None` before there is any sound, or while it is being changed.
    pub(crate) fn at(&self, when: Instant, sample_rate: u32) -> Option<Moment> {
        // It is changed in a few nanoseconds, a few hundred times a second.
        (0..8).find_map(|_| self.read(when, sample_rate))
    }

    /// A frame, and when it is heard, in nanoseconds of the clock that inputs go by. It is
    /// the first of what was asked for last. `None` if there isn't any sound, or nobody
    /// knows, or while it is being changed.
    pub(crate) fn heard(&self) -> Option<(i64, u64)> {
        let turn = self.turn.load(Ordering::SeqCst);
        let frame = self.frame.load(Ordering::SeqCst);
        let heard = self.heard.load(Ordering::SeqCst);
        let is_same = turn.is_multiple_of(2) && self.turn.load(Ordering::SeqCst) == turn;
        (is_same && heard > 0).then_some((frame, heard))
    }

    fn read(&self, when: Instant, sample_rate: u32) -> Option<Moment> {
        let turn = self.turn.load(Ordering::SeqCst);
        let frame = self.frame.load(Ordering::SeqCst);
        let frames = self.frames.load(Ordering::SeqCst);
        let nanos = self.nanos.load(Ordering::SeqCst);
        if turn == 0 || turn % 2 == 1 || self.turn.load(Ordering::SeqCst) != turn {
            return None;
        }
        let since = i128::from(self.nanos(when)) - i128::from(nanos);
        let since = (since * i128::from(sample_rate)).div_euclid(1_000_000_000);
        // Sound that stopped being asked for is not being played either.
        let since = i64::try_from(since).ok()?.min(i64::from(frames));
        Some(Moment {
            sound: frame.checked_add(since)?,
            // Until it is asked again, and 2 ms for the news to get there.
            margin: frames.saturating_add(sample_rate / 500),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn moments_between_two_answers_are_told_apart() {
        let clock = Clock::new();
        let at = |micros| clock.began + Duration::from_micros(micros);
        assert_eq!(clock.at(at(500), 48_000), None, "nothing has played");
        assert_eq!(clock.heard(), None);
        clock.tell(9_600, 480, at(1_000), 77);
        assert_eq!(clock.heard(), Some((9_600, 77)));
        let sound = |micros| clock.at(at(micros), 48_000).unwrap().sound;
        assert_eq!(sound(1_000), 9_600);
        assert_eq!(sound(6_000), 9_840);
        assert_eq!(sound(500), 9_576, "pressed just before it was asked");
        assert_eq!(sound(90_000), 10_080, "no further than there is sound");
        assert_eq!(clock.at(at(1_000), 48_000).unwrap().margin, 576);
    }
}
