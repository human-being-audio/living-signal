//! A groove is a snapshot. No source clip is needed when applying it.
use timing::{OutOfRange, Quarters};
use touch::Velocity;

use super::{Edit, Hit, Project, RANGE, Selection, quantize};

/// Typical timing and peak velocity at an occupied step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Accent {
    index: i64,
    offset: Quarters,
    peak: Velocity,
}

/// One bar of exact, repeating differences from a straight grid.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Groove {
    step: Quarters,
    count: i64,
    accents: Vec<Accent>,
}

impl Groove {
    /// How many different steps were played.
    #[must_use]
    pub fn len(&self) -> usize {
        self.accents.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.accents.is_empty()
    }

    /// Length of the original grid step.
    #[must_use]
    pub const fn step(&self) -> Quarters {
        self.step
    }

    /// How many steps fit in the bar, including the silent ones.
    #[must_use]
    pub const fn steps(&self) -> i64 {
        self.count
    }

    /// Occupied steps in order, numbered from zero. A negative offset
    /// is early. The last value is the velocity of the strongest key.
    pub fn accents(&self) -> impl ExactSizeIterator<Item = (i64, Quarters, Velocity)> {
        self.accents.iter().map(|a| (a.index, a.offset, a.peak))
    }

    /// A tie belongs to the later step. Wrap only the step number.
    /// An attack just before the downbeat keeps a negative offset.
    fn nearest(&self, at: Quarters) -> Result<(i64, Quarters), OutOfRange> {
        let mut index = at.whole_steps(self.step)?;
        let mut offset = at.minus(self.step.times(index)?)?;
        if offset >= self.step.minus(offset)? {
            index = index.checked_add(1).ok_or(OutOfRange)?;
            offset = offset.minus(self.step)?;
        }
        Ok((index.rem_euclid(self.count), offset))
    }

    fn learn(&mut self, before: &[Hit]) -> Result<(), OutOfRange> {
        // A ten-note chord has one vote, just like a single key.
        let mut hits: Vec<_> = before.iter().map(|h| &h.note).collect();
        hits.sort_unstable_by_key(|n| n.at);
        let mut strikes = Vec::new();
        for chord in hits.chunk_by(|a, b| a.at == b.at) {
            let (index, offset) = self.nearest(chord[0].at)?;
            let peak = chord.iter().map(|n| n.velocity).max().ok_or(OutOfRange)?;
            strikes.push(Accent {
                index,
                offset,
                peak,
            });
        }

        // Space depends on played notes, never on the grid denominator.
        strikes.sort_unstable_by_key(|s| (s.index, s.offset));
        for same in strikes.chunk_by_mut(|a, b| a.index == b.index) {
            let mid = (same.len() - 1) / 2;
            let mut typical = same[mid];
            typical.peak = same.select_nth_unstable_by_key(mid, |s| s.peak).1.peak;
            self.accents.push(typical);
        }
        Ok(())
    }

    fn target(
        &self,
        at: Quarters,
        chord: &[usize],
        after: &mut [Hit],
        timing: u8,
        velocity: u8,
    ) -> Result<Quarters, OutOfRange> {
        let (index, offset) = self.nearest(at)?;
        let Ok(i) = self.accents.binary_search_by_key(&index, |a| a.index) else {
            return Ok(at);
        };
        let accent = self.accents[i];
        if velocity != 0 {
            accent.apply(chord, after, velocity)?;
        }
        match timing {
            0 => Ok(at),
            100 => at.minus(offset)?.plus(accent.offset),
            _ => at.plus(quantize::share(
                accent.offset.minus(offset)?,
                i128::from(timing),
                100,
            )?),
        }
    }
}

impl Accent {
    /// Move the whole chord by one signed amount. Half a unit rounds
    /// away from zero. An imported note can already be below SOFTEST.
    fn apply(self, chord: &[usize], after: &mut [Hit], amount: u8) -> Result<(), OutOfRange> {
        let values = || {
            chord
                .iter()
                .map(|&i| i32::from(after[i].note.velocity.get()))
        };
        let low = values().min().ok_or(OutOfRange)?;
        let high = values().max().ok_or(OutOfRange)?;
        let difference = i32::from(self.peak.get()) - high;
        let delta = difference.signum() * ((difference.abs() * i32::from(amount) + 50) / 100);
        let less = (i32::from(Velocity::SOFTEST.get()) - low).min(0);
        let by = delta.max(less);
        for &i in chord {
            let note = &mut after[i].note;
            let value = i32::from(note.velocity.get()) + by;
            note.velocity = Velocity::new(u16::try_from(value).map_err(|_| OutOfRange)?);
        }
        Ok(())
    }
}

impl Project {
    /// Copy the timing and accents of a selection, relative to clip time.
    ///
    /// # Errors
    /// The selection is stale or empty, the bar does not contain a whole
    /// number of steps, or an exact position is out of range.
    pub fn copy_groove(
        &self,
        before: &[Hit],
        step: Quarters,
        bar: Quarters,
    ) -> Result<Groove, &'static str> {
        self.note_sources(before)?;
        let count = bar.whole_steps(step).map_err(|_| RANGE)?;
        if count <= 0 || step.times(count).map_err(|_| RANGE)? != bar {
            return Err("Choose a grid that divides the bar into whole steps");
        }
        let mut groove = Groove {
            step,
            count,
            accents: Vec::new(),
        };
        groove.learn(before).map_err(|_| RANGE)?;
        Ok(groove)
    }

    /// Preview both percentages without changing any source.
    ///
    /// # Errors
    /// As for [`Project::groove`].
    pub fn preview_groove(
        &self,
        before: &[Hit],
        groove: &Groove,
        timing: u8,
        velocity: u8,
    ) -> Result<Vec<Hit>, &'static str> {
        Ok(self
            .groove_selection(before, groove, timing, velocity)?
            .after)
    }

    /// Apply timing and velocity in one edit across all selected clips.
    ///
    /// # Errors
    /// The selection is stale or empty, a percentage exceeds 100 or
    /// a result cannot be expressed exactly.
    pub fn groove(
        &self,
        before: &[Hit],
        groove: &Groove,
        timing: u8,
        velocity: u8,
    ) -> Result<Edit, &'static str> {
        let preview = self.groove_selection(before, groove, timing, velocity)?;
        Ok(self.finish_chord(preview, "Apply groove"))
    }

    fn groove_selection(
        &self,
        before: &[Hit],
        groove: &Groove,
        timing: u8,
        velocity: u8,
    ) -> Result<Selection, &'static str> {
        if timing > 100 || velocity > 100 {
            return Err("Choose timing and velocity from 0 to 100%");
        }
        let sources = self.note_sources(before)?;
        let after = if timing == 0 && velocity == 0 {
            before.to_vec()
        } else {
            quantize::align_to(self, &sources, before, |at, chord, after| {
                groove.target(at, chord, after, timing, velocity)
            })?
        };
        Ok(Selection::in_place(sources, before, after))
    }
}
