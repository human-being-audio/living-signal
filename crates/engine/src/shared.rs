//! A device that more than one engine has. There is only one of it. While devices change,
//! a new engine catches up with the one that plays, and the device goes on for whichever
//! of them is heard. It never notices.

use std::{
    sync::{
        Arc, OnceLock,
        atomic::{
            AtomicBool, AtomicI64, AtomicU32, AtomicU64,
            Ordering::{Acquire, Relaxed, Release},
        },
    },
    time::{Duration, Instant},
};

use crate::{
    keys::Missed,
    processor::{Frame, SILENCE},
    turned::LastTold,
};

/// No frame at all.
pub(crate) const NEVER: i64 = i64::MIN;

/// At most this long in one request, across all of a device's pieces.
const LONGEST: Duration = Duration::from_millis(3);

/// How long to wait for one block while an engine catches up, before anyone
/// hears it. One that needs longer than this could not keep up anyway.
const CATCHING_UP: Duration = Duration::from_millis(25);

/// A frame that more than one thread can see.
#[derive(Debug, Default)]
pub(crate) struct Remembered([AtomicU32; 2]);

impl Remembered {
    pub(crate) fn get(&self) -> Frame {
        let Self([left, right]) = self;
        [left, right].map(|side| f32::from_bits(side.load(Relaxed)))
    }

    pub(crate) fn set(&self, frame: Frame) {
        for (place, side) in self.0.iter().zip(frame) {
            place.store(side.to_bits(), Relaxed);
        }
    }
}

/// What a device has said lately, by the frames of its track. One engine writes it down,
/// and any other can read it at the same time.
#[derive(Debug)]
pub(crate) struct Said {
    /// Every connected pair has the same clock but different samples.
    pub(crate) extra: Vec<Said>,
    /// Its length is a power of two.
    frames: OnceLock<Box<[Remembered]>>,
    /// Where it is meant to begin. Until then nobody knows.
    starts: AtomicI64,
    /// The first frame that was written down, and the first that is not yet.
    from: AtomicI64,
    to: AtomicI64,
}

impl Said {
    /// With room for so many frames.
    pub(crate) fn new(remembers: usize) -> Self {
        let said = Self::later();
        said.begin(remembers, NEVER);
        said
    }

    pub(crate) fn with_outputs(remembers: usize, extra: usize) -> Self {
        let mut main = Self::new(remembers);
        main.extra = (0..extra).map(|_| Self::new(remembers)).collect();
        main
    }

    /// One that is made room for later on.
    pub(crate) const fn later() -> Self {
        Self {
            extra: vec![],
            frames: OnceLock::new(),
            starts: AtomicI64::new(i64::MAX),
            from: AtomicI64::new(NEVER),
            to: AtomicI64::new(NEVER),
        }
    }

    /// Have it begin on a frame, or as soon after that as somebody writes. It can't be
    /// done twice.
    pub(crate) fn begin(&self, remembers: usize, starts: i64) {
        let room = remembers.max(1).next_power_of_two();
        self.frames
            .get_or_init(|| (0..room).map(|_| Remembered::default()).collect());
        self.starts.store(starts, Release);
    }

    fn frames(&self) -> &[Remembered] {
        self.frames.get().map_or(&[], |frames| frames)
    }

    fn room(&self) -> i64 {
        i64::try_from(self.frames().len()).unwrap_or(i64::MAX)
    }

    /// The places of so many frames from one on, in time order. They can go round the end
    /// once.
    fn places(&self, frame: i64, count: usize) -> impl Iterator<Item = &Remembered> {
        let frames = self.frames();
        // The length is a power of two, so this is the remainder.
        let mask = (frames.len() as u64).wrapping_sub(1);
        #[expect(clippy::cast_possible_truncation, reason = "it is inside")]
        let at = (frame.cast_unsigned() & mask) as usize;
        let (before, after) = frames.split_at(at.min(frames.len()));
        after.iter().chain(before).take(count)
    }

    /// The first frame that nobody knows yet. `None` if nothing was said so far.
    pub(crate) fn to(&self) -> Option<i64> {
        let to = self.to.load(Acquire);
        (to != NEVER).then_some(to)
    }

    /// The same, or where it is meant to begin.
    fn ends(&self) -> i64 {
        self.to().unwrap_or_else(|| self.starts.load(Acquire))
    }

    /// The frames that can still be read. There are none if it hasn't begun.
    pub(crate) fn known(&self) -> std::ops::Range<i64> {
        let Some(to) = self.to() else { return 0..0 };
        let from = self.from.load(Relaxed);
        from.max(to.saturating_sub(self.room()))..to
    }

    /// What it said from this frame on, and silence where that is not known.
    pub(crate) fn recall(&self, frame: i64, out: &mut [Frame]) {
        let known = self.known();
        let until = |place: i64| {
            let frames = usize::try_from(place.saturating_sub(frame).max(0));
            frames.unwrap_or(usize::MAX).min(out.len())
        };
        let (from, to) = (until(known.start), until(known.end));
        let (before, rest) = out.split_at_mut(from);
        before.fill(SILENCE);
        let (own, after) = rest.split_at_mut(to.saturating_sub(from));
        after.fill(SILENCE);
        let (first, count) = (frame.max(known.start), own.len());
        for (out, said) in own.iter_mut().zip(self.places(first, count)) {
            *out = said.get();
        }
    }

    pub(crate) fn remember(&self, frame: i64, said: &[Frame]) {
        if self.frames().is_empty() {
            return;
        }
        let to = self.to.load(Relaxed);
        if to == NEVER {
            self.from.store(frame, Relaxed);
        } else {
            // Nobody asked for what was skipped.
            let from = to.max(frame.saturating_sub(self.room()));
            let skipped = usize::try_from(frame.saturating_sub(from)).unwrap_or(0);
            for place in self.places(from, skipped) {
                place.set(SILENCE);
            }
        }
        for (place, said) in self.places(frame, said.len()).zip(said) {
            place.set(*said);
        }
        let end = frame.saturating_add(i64::try_from(said.len()).unwrap_or(i64::MAX));
        self.to.store(end, Release);
    }

    fn forget(&self) {
        for pair in &self.extra {
            pair.forget();
        }
        self.from.store(NEVER, Release);
        self.to.store(NEVER, Release);
    }
}

/// How many others a device can hear and still be shared.
pub(crate) const HEARS: usize = 2;

/// How far a device has got, and which engine it goes on for.
#[derive(Debug)]
pub(crate) struct State {
    pub(crate) asked_to: AtomicI64,
    /// The first frame that it was asked for since it started over.
    pub(crate) began: AtomicI64,
    pub(crate) starts_over: AtomicBool,
    /// The engine that is heard, and how many there have been.
    owner: AtomicU64,
    engines: AtomicU64,
    /// The last frame that it heard of each of the others.
    pub(crate) heard: [Remembered; 1 + crate::EXTRA_PAIRS],
    /// The keys that it has been told are down, one bit for each.
    keys: [AtomicU64; 2],
    /// Real strikes that the device was too busy to accept.
    pub(crate) missed: Missed,
    /// Where it was told to put its settings. It keeps them when a song starts
    /// over.
    pub(crate) turned: LastTold,
    /// How many frames the sound card asks for at once. 0 if nobody waits, and
    /// the most there is while an engine catches up.
    callback: AtomicU32,
    /// When it last asked, in nanoseconds since this was made.
    asked_at: AtomicI64,
    spent: AtomicU64,
    made: Instant,
}

impl State {
    pub(crate) fn new() -> Self {
        Self {
            asked_to: AtomicI64::new(NEVER),
            began: AtomicI64::new(NEVER),
            starts_over: AtomicBool::new(true),
            owner: AtomicU64::new(0),
            engines: AtomicU64::new(0),
            heard: Default::default(),
            keys: Default::default(),
            missed: Missed::new(),
            turned: LastTold::new(),
            callback: AtomicU32::new(0),
            asked_at: AtomicI64::new(NEVER),
            spent: AtomicU64::new(0),
            made: Instant::now(),
        }
    }

    /// Another engine has it too. Returns its number.
    pub(crate) fn enter(&self) -> u64 {
        self.engines.fetch_add(1, Relaxed) + 1
    }

    /// Whether this is the engine that is heard.
    pub(crate) fn hears(&self, number: u64) -> bool {
        self.owner.load(Acquire) == number
    }

    pub(crate) fn keys(&self) -> u128 {
        let [low, high] = &self.keys;
        u128::from(high.load(Relaxed)) << 64 | u128::from(low.load(Relaxed))
    }

    #[expect(clippy::cast_possible_truncation, reason = "each has its half")]
    pub(crate) fn set_keys(&self, keys: u128) {
        let [low, high] = &self.keys;
        low.store(keys as u64, Relaxed);
        high.store((keys >> 64) as u64, Relaxed);
        self.missed.clear();
    }

    // A new device might have been prepared after the request began.
    fn nanos(&self, at: Instant) -> i64 {
        let count = |d: Duration| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX);
        match at.checked_duration_since(self.made) {
            Some(since) => count(since),
            None => -count(self.made.saturating_duration_since(at)),
        }
    }

    /// Only the engine that collects a reply charges its time.
    pub(crate) fn charged(&self, elapsed: Duration) {
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        let used = self.spent.load(Relaxed).saturating_add(nanos);
        self.spent.store(used, Relaxed);
    }

    /// How long anyone can wait for an answer. `None` is as long as it takes.
    pub(crate) fn patience(&self, sample_rate: u32, now: Instant) -> Option<Duration> {
        match self.callback.load(Relaxed) {
            0 => None,
            u32::MAX => Some(CATCHING_UP),
            callback => {
                // Divide last, rounding each limit down to whole nanoseconds.
                let share = |scale| {
                    Duration::from_nanos(u64::from(callback) * scale / u64::from(sample_rate))
                };
                let own = share(500_000_000).min(LONGEST);
                let spent = Duration::from_nanos(self.spent.load(Relaxed));
                let asked = self.asked_at.load(Relaxed);
                let age = self.nanos(now).saturating_sub(asked);
                let elapsed = Duration::from_nanos(u64::try_from(age).unwrap_or(0));
                let left = share(750_000_000).saturating_sub(elapsed);
                Some(own.saturating_sub(spent).min(left))
            }
        }
    }
}

/// Has one engine heard, as far as a device goes that others have too.
#[derive(Clone, Debug)]
pub struct Turn {
    editor: Option<Arc<crate::editor::Inbox>>,
    state: Arc<State>,
    said: Arc<Said>,
    number: u64,
}

impl Turn {
    pub(crate) fn new(state: &Arc<State>, said: &Arc<Said>, number: u64) -> Self {
        Self {
            editor: None,
            state: Arc::clone(state),
            said: Arc::clone(said),
            number,
        }
    }

    pub(crate) fn with_editor(mut self, editor: &Arc<crate::editor::Inbox>) -> Self {
        self.editor = Some(Arc::clone(editor));
        self
    }

    /// Collect what was turned in this device, on the player thread.
    /// False means at least one gesture was lost. Lift any still held.
    #[must_use]
    pub fn collect(&self, into: &mut Vec<crate::Performed>) -> bool {
        !self.state.hears(self.number)
            || self
                .editor
                .as_ref()
                .is_none_or(|editor| editor.collect(into))
    }

    /// The player has caught up to this value. Permit its next turn
    /// from this input frame, unless a later gesture has taken over.
    pub fn follow(&self, value: crate::Performed, from: i64) {
        if let Some(editor) = &self.editor {
            editor.permit(value, from);
        }
    }

    /// From now on this engine asks, and any other only listens.
    pub fn take(&self) {
        self.state.owner.store(self.number, Release);
    }

    /// The same for a song that starts over, which has nothing to do with what
    /// was before.
    pub fn begin(&self) {
        if let Some(editor) = &self.editor {
            editor.begin();
        }
        self.take();
        self.said.forget();
        self.state.asked_to.store(NEVER, Release);
        self.state.set_keys(0);
        self.state.starts_over.store(true, Release);
    }

    /// Nobody has asked the device for anything for this many frames, because
    /// nothing was left to hear. Its time went on.
    pub fn sleep(&self, frames: i64) {
        self.state.began.fetch_sub(frames, Relaxed);
    }

    /// The first frame of its track that nobody knows the sound of yet. The least there
    /// is if it has said nothing so far, and the most if nobody can know when it will.
    #[must_use]
    pub fn said_to(&self) -> i64 {
        self.said.ends()
    }

    /// Whether both are about the same device.
    #[must_use]
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }

    /// The sound card has asked for so many frames at this moment, which decides how long
    /// anyone can wait. 0 is as long as it takes.
    pub fn hurry(&self, callback: u32, asked: Instant) {
        let asked = self.state.nanos(asked);
        if self.state.asked_at.swap(asked, Relaxed) != asked {
            self.state.spent.store(0, Relaxed);
        }
        self.state.callback.store(callback, Relaxed);
    }

    /// The same for an engine that isn't heard yet, and catches up on a thread
    /// that can wait a little.
    pub fn catch_up(&self) {
        self.hurry(u32::MAX, Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_piece_spends_the_same_callbacks_allowance() {
        let state = Arc::new(State::new());
        let said = Arc::new(Said::new(8));
        let one = Turn::new(&state, &said, 1);
        let two = Turn::new(&state, &said, 2);
        let at = Instant::now();
        let ms = Duration::from_millis;
        let left = |elapsed| state.patience(48_000, at + ms(elapsed));
        assert_eq!(left(0), None);
        one.hurry(2_400, at);
        assert_eq!(left(0), Some(ms(3)));
        state.charged(ms(2));
        assert_eq!(left(30), Some(ms(1)));
        two.hurry(2_400, at);
        assert_eq!(left(30), Some(ms(1)));
        assert_eq!(left(37), Some(Duration::from_micros(500)));
        assert_eq!(left(40), Some(Duration::ZERO));
        two.hurry(2_400, at + ms(50));
        assert_eq!(left(50), Some(ms(3)));
        state.charged(ms(4));
        assert_eq!(left(54), Some(Duration::ZERO));
        two.catch_up();
        assert_eq!(left(60), Some(ms(25)));
        two.hurry(0, at + ms(70));
        assert_eq!(left(70), None);
    }

    #[test]
    fn even_a_very_short_buffer_leaves_half_for_the_other_devices() {
        let state = Arc::new(State::new());
        let turn = Turn::new(&state, &Arc::new(Said::new(8)), 1);
        let at = Instant::now();
        turn.hurry(32, at);
        let left = |ns| state.patience(96_000, at + Duration::from_nanos(ns));
        assert_eq!(left(0), Some(Duration::from_nanos(166_666)));
        assert_eq!(left(249_999), Some(Duration::from_nanos(1)));
        assert_eq!(left(250_000), Some(Duration::ZERO));
    }
}
