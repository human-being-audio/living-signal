//! Where a recording is silent because nothing got here.

use std::{iter, ops::Range};

use model::SoundWindow;
use serde::{Deserialize, Serialize};

use super::{FURTHEST, Sound};
use crate::document::Unknown;

/// Some frames of a recording that never arrived. Its file has silence for them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Gap {
    /// The first of them, in frames of the file.
    pub from: u64,
    /// `None` in the last one if nobody knows. From there on more can be missing, but there
    /// were too many places to keep them all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<u64>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Gap {
    #[must_use]
    pub fn new(from: u64, frames: Option<u64>) -> Self {
        Self {
            from,
            frames,
            unknown: Unknown::default(),
        }
    }

    /// The first frame after it, or as far as the file goes. `None` if it isn't in there.
    fn end(&self, file: u64) -> Option<u64> {
        let end = match self.frames {
            Some(frames) => self.from.checked_add(frames)?,
            None => file,
        };
        (self.from < end && end <= file).then_some(end)
    }
}

impl Sound {
    /// Leave out what can't be so: a gap that is empty, not in the file or not after the one
    /// before it. `false` if there was any.
    pub(crate) fn mend_gaps(&mut self) -> bool {
        let (before, file) = (self.lost.len(), self.frames);
        let mut from = 0;
        self.lost.retain(|gap| {
            let end = gap.end(file).filter(|_| gap.from >= from);
            from = end.unwrap_or(from);
            end.is_some()
        });
        self.lost.len() == before
    }

    /// The gaps in a part of what is heard of the sound, all of it or a window, in the order
    /// in which they are heard, and when that is. It counts what is heard at a rate, as
    /// [`SoundWindow::gain_at`] does. A gap can begin before the part and end after it. One
    /// that is too short for that rate is left out.
    pub fn gaps(
        &self,
        window: Option<SoundWindow>,
        rate: u32,
        heard: Range<i64>,
    ) -> impl Iterator<Item = (Range<i64>, &Gap)> {
        self.gaps_at(window, rate, heard, None)
    }

    /// For an anchored reading both boundaries go through the same
    /// inverse. Ages remain in order even outside the visible window.
    pub fn gaps_at<'a>(
        &'a self,
        window: Option<SoundWindow>,
        rate: u32,
        heard: Range<i64>,
        beat: Option<model::BeatReading<'a>>,
    ) -> impl Iterator<Item = (Range<i64>, &'a Gap)> {
        let ages = move |gap: &Gap| {
            let [from, end] = self.ages(gap, window, rate, beat).unwrap_or_default();
            from..end
        };
        // What is not in the window is at one end of it. Don't go through all of that.
        let first = heard.start.max(0);
        let length = window.map(|window| window.end.saturating_sub(window.first));
        let end = length.map_or(heard.end, |length| heard.end.min(length));
        // Backwards the last one in the file is heard first.
        let is_reversed = window.is_some_and(|window| window.reverse);
        let is_over = |gap: &Gap| ages(gap).end <= first;
        let at = self.lost.partition_point(|gap| is_over(gap) != is_reversed);
        let (before, after) = self.lost.split_at(at);
        let mut left = if is_reversed { before } else { after }.iter();
        let next = move || {
            if is_reversed {
                left.next_back()
            } else {
                left.next()
            }
        };
        iter::from_fn(next)
            .map(move |gap| (ages(gap), gap))
            .take_while(move |(ages, _)| ages.start < end)
            .filter(|(ages, _)| !ages.is_empty())
    }

    fn ages(
        &self,
        gap: &Gap,
        window: Option<SoundWindow>,
        rate: u32,
        beat: Option<model::BeatReading<'_>>,
    ) -> Option<[i64; 2]> {
        if self.rate == 0 || self.frames > FURTHEST {
            return None;
        }
        let part = [gap.from, gap.end(self.frames)?];
        if let Some(clock) = beat {
            let w = window?;
            let [a, b] = part.map(|at| clock.age(at));
            let age = |n: i64| {
                n.saturating_sub(w.first)
                    .clamp(0, w.end.saturating_sub(w.first).max(0))
            };
            let (a, b) = (age(a?), age(b?));
            return Some([a.min(b), a.max(b)]);
        }
        // Another speed reads the file itself. Everything else reads what a converter has
        // made of it, with one frame for each place before the end.
        let part = if window.is_some_and(|window| window.original.is_some()) {
            part.map(Some)
        } else {
            let place = |at: u64| u128::from(at) * u128::from(rate);
            part.map(|at| u64::try_from(place(at).div_ceil(self.rate.into())).ok())
        };
        let [Some(from), Some(end)] = part else {
            return None;
        };
        match window {
            Some(window) => window.ages_of([from, end]),
            None => Some([i64::try_from(from).ok()?, i64::try_from(end).ok()?]),
        }
    }
}
