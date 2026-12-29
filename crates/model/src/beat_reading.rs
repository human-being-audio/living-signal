//! How a mapped recording fits in one pass of the Arrangement. The
//! editor, waveforms, transients and marks for lost sound share this
//! inverse. A performance uses its actual route instead.

use std::ops::Range;

use timing::{OutOfRange, ProjectFrame, Quarters, TempoMap};

use crate::Follow;

#[derive(Clone, Copy, Debug)]
pub struct BeatReading<'a> {
    pub follow: &'a Follow,
    pub tempo: &'a TempoMap,
    pub reverse: bool,
    pub zero: Quarters,
    pub first: i64,
    pub length: i64,
}

impl Follow {
    /// Song beat under recording beat zero.
    ///
    /// # Errors
    /// A difference of beats cannot be represented.
    pub fn zero(&self, base: Quarters, reverse: bool) -> Result<Quarters, OutOfRange> {
        let base = base.plus(self.fade_offset)?;
        if reverse {
            base.plus(self.to)
        } else {
            base.minus(self.from)
        }
    }

    /// When the final boundary is reached, counting from the envelope origin.
    ///
    /// # Errors
    /// A sum or difference of beats cannot be represented.
    pub fn end(&self, base: Quarters) -> Result<Quarters, OutOfRange> {
        base.plus(self.fade_offset)?.plus(self.to.minus(self.from)?)
    }

    /// Place the envelope at its origin, before any crop or slip.
    ///
    /// # Errors
    /// One of the boundaries does not fit in song time.
    pub fn playing<'a>(
        &'a self,
        tempo: &'a TempoMap,
        base: Quarters,
        reverse: bool,
    ) -> Result<BeatReading<'a>, OutOfRange> {
        if self.from >= self.to {
            return Err(OutOfRange);
        }
        let first = tempo.frame_at(base)?.get();
        let end = tempo.frame_at(self.end(base)?)?.get();
        let length = end
            .checked_sub(first)
            .filter(|n| *n >= 0)
            .ok_or(OutOfRange)?;
        Ok(BeatReading {
            follow: self,
            tempo,
            first,
            length,
            reverse,
            zero: self.zero(base, reverse)?,
        })
    }
}

impl BeatReading<'_> {
    /// Age in output frames at a boundary of the original file.
    #[must_use]
    pub fn age(self, boundary: u64) -> Option<i64> {
        let at = self
            .follow
            .map
            .beat_at(Quarters::from_ratio(boundary.into(), 1)?)?;
        let beat = if self.reverse {
            self.zero.minus(at)
        } else {
            self.zero.plus(at)
        }
        .ok()?;
        self.tempo
            .frame_at(beat)
            .ok()?
            .get()
            .checked_sub(self.first)
    }

    /// Both endpoints are boundaries, exchanged on a reverse.
    #[must_use]
    pub fn ages(self, frames: Range<u64>) -> Option<Range<i64>> {
        let a = self.age(frames.start)?;
        let b = self.age(frames.end)?;
        let left = a.min(b).max(0);
        let right = a.max(b).min(self.length);
        (left < right).then_some(left..right)
    }

    fn at(self, age: i64) -> Option<Quarters> {
        let at = self
            .tempo
            .quarters_at(ProjectFrame::new(self.first.checked_add(age)?));
        let beat = if self.reverse {
            self.zero.minus(at)
        } else {
            at.minus(self.zero)
        }
        .ok()?;
        self.follow
            .map
            .frame_at(beat.max(self.follow.from).min(self.follow.to))
    }

    /// Cover the interval with whole file frames. Useful for the overview
    /// and for narrowing a transient search. Playback uses the precise path.
    #[must_use]
    pub fn frames(self, ages: Range<i64>) -> Option<Range<u64>> {
        let a = self.at(ages.start)?;
        let b = self.at(ages.end)?;
        let (n, d) = a.min(b).ratio();
        let left = u64::try_from(n.checked_div(d)?).ok()?;
        let (n, d) = a.max(b).ratio();
        let right = u64::try_from(
            n.checked_div(d)?
                .checked_add(i128::from(n.checked_rem(d)? != 0))?,
        )
        .ok()?;
        Some(left..right)
    }
}
