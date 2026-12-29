//! Sounds that stay in their files. A reel says in good time what it will read, and how long
//! it can wait for that depends on who hears it.

use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering::Relaxed},
};

use model::SoundWindow;
use sound::{Patience, Sound};

use super::{FADE, Frame, gained, leading};

/// How long the reels of a rig wait for a disk. Before anybody hears them, that is a moment.
#[derive(Clone, Debug, Default)]
pub(crate) struct Waits(Arc<AtomicU8>);

impl Waits {
    pub(crate) fn set(&self, patience: Patience) {
        let number = match patience {
            Patience::Brief => 0,
            Patience::None | Patience::Glance => 1,
            Patience::Endless => 2,
        };
        self.0.store(number, Relaxed);
    }

    pub(crate) fn get(&self) -> Patience {
        match self.0.load(Relaxed) {
            0 => Patience::Brief,
            1 => Patience::None,
            _ => Patience::Endless,
        }
    }
}

/// What a piece reads, if that isn't in memory as a whole.
#[derive(Clone, Debug)]
pub(crate) struct Groove {
    /// The original, if the piece plays that.
    pub(super) sound: Sound,
    /// Fixed when the reader is made, even for very different file rates.
    pub(super) reach: usize,
    window: Option<SoundWindow>,
}

impl Groove {
    pub(super) fn of(file: &Sound, window: Option<SoundWindow>) -> Option<Self> {
        let rate = window.and_then(|w| w.map_rate.or_else(|| w.original.map(|range| range.rate)));
        let sound = match rate {
            Some(rate) => file.original(rate)?,
            None => file,
        };
        if sound.whole().is_some() {
            return None;
        }
        let reach = if let Some(original) = window.and_then(|w| w.original) {
            sound::varispeed::Plan::new(original.rate, original.output, original.speed.ratio())
                .ok()?
                .reach()
        } else if window.is_some_and(|w| w.map_rate.is_some()) {
            sound::varispeed::Follower::FILTER_REACH
        } else {
            0
        };
        Some(Self {
            sound: sound.playback_only(),
            reach,
            window,
        })
    }

    /// The frame that is needed first to go on from an age, and whether it goes backwards
    /// from there.
    pub(super) fn place(&self, age: i64) -> Option<(usize, bool)> {
        let age = age.max(0);
        let Some(window) = self.window else {
            return Some((usize::try_from(age).ok()?, false));
        };
        if window.map_rate.is_some() {
            let first = if window.reverse {
                window.end.checked_sub(1)?
            } else {
                window.first
            };
            return self.near(first, window.reverse);
        }
        let at = window.frame_at(age)?;
        let at = if let Some(original) = window.original {
            let at = original.whole_at(at, window.reverse)?;
            if window.reverse {
                at.saturating_add(self.reach as u64)
                    .min(original.end.checked_sub(1)?)
            } else {
                at.saturating_sub(self.reach as u64).max(original.first)
            }
        } else {
            u64::try_from(at).ok()?
        };
        Some((usize::try_from(at).ok()?, window.reverse))
    }

    pub(super) fn near(&self, frame: i64, reverse: bool) -> Option<(usize, bool)> {
        let first = usize::try_from(frame.max(0)).ok()?;
        let halo = self.reach;
        let first = if reverse {
            first.saturating_add(halo)
        } else {
            first.saturating_sub(halo)
        };
        Some((first.min(self.sound.length().checked_sub(1)?), reverse))
    }

    pub(super) fn curve(&self, position: i128, reverse: bool, waits: &Waits) {
        let Some(first) = i64::try_from(position >> 59)
            .ok()
            .and_then(|n| self.near(n, reverse))
        else {
            return;
        };
        self.request(first, waits);
    }

    /// It is heard from this age on. This only makes a note of it.
    pub(super) fn want(&self, age: i64) {
        if let Some((from, backwards)) = self.place(age) {
            self.sound.want(from, backwards);
        }
    }

    /// It will be heard from this age on. Call it before the audio thread hears of that.
    pub(super) fn prepare(&self, age: i64, waits: &Waits) {
        if self.window.is_some_and(|w| w.map_rate.is_some()) {
            return;
        }
        if let Some(first) = self.place(age) {
            self.request(first, waits);
        }
    }

    fn request(&self, (from, backwards): (usize, bool), waits: &Waits) {
        match waits.get() {
            // Whoever reads it brings it.
            Patience::Endless => {}
            Patience::None | Patience::Glance => self.sound.want_now(from, backwards),
            Patience::Brief => {
                self.sound.want_now(from, backwards);
                self.sound.read(from, &mut [[0.0; 2]], Patience::Brief);
            }
        }
    }

    /// Where it begins, to keep that in memory.
    pub(crate) fn begins(&self) -> Option<(Sound, usize, bool)> {
        let (from, backwards) = self.place(0)?;
        Some((self.sound.clone(), from, backwards))
    }
}

/// The frames of a selection from an age on, as they are in the file. What is before the
/// selection or after it stays as it is in `out`.
pub(super) fn copy<const ENVELOPE: bool>(
    file: &Sound,
    (window, level): (SoundWindow, f32),
    next: i64,
    out: &mut [Frame],
    who: Patience,
) {
    let before = leading(next, out.len());
    let end = window.end.saturating_sub(window.first);
    let next = next.max(0);
    let left = usize::try_from(end.saturating_sub(next)).unwrap_or(0);
    let out = &mut out[before..];
    let length = left.min(out.len());
    let mut near = [[0.0; 2]; FADE as usize];
    let mut ages = next..end;
    for out in out[..length].chunks_mut(near.len()) {
        let near = &mut near[..out.len()];
        // The earliest frame of the file, which is heard last if it goes backwards.
        let last = i64::try_from(near.len() - 1).unwrap_or(0);
        let first = if window.reverse { last } else { 0 };
        let from = window.frame_at(ages.start.saturating_add(first));
        let Some(from) = from.and_then(|at| usize::try_from(at).ok()) else {
            return;
        };
        file.read(from, near, who);
        if window.reverse {
            near.reverse();
        }
        for ((out, &mut read), age) in out.iter_mut().zip(near).zip(&mut ages) {
            let read = gained(read, level);
            *out = if ENVELOPE {
                gained(read, window.gain_at(age))
            } else {
                read
            };
        }
    }
}
