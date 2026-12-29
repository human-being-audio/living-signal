//! Charge for inspecting repeated notes separately from keeping them.

use timing::OutOfRange;

use crate::{Clip, segment::MOST};

const INSPECTIONS: usize = 1 << 20;

pub(in super::super) struct Budget {
    track: usize,
    all: usize,
    low: bool,
    pub(in super::super) remaining: usize,
}

impl Budget {
    pub(super) const fn new() -> Self {
        Self {
            track: MOST,
            all: INSPECTIONS,
            low: false,
            remaining: MOST,
        }
    }

    pub(super) const fn next_track(&mut self) {
        self.track = MOST;
    }

    pub(super) fn inspect(&mut self, count: usize) -> Result<(), OutOfRange> {
        self.track = self.track.checked_sub(count).ok_or(OutOfRange)?;
        self.all = self.all.checked_sub(count).ok_or(OutOfRange)?;
        self.low |= self.track <= MOST / 4 || self.all <= INSPECTIONS / 4;
        Ok(())
    }

    pub(super) fn keep(&mut self, count: usize) -> Result<(), OutOfRange> {
        self.remaining = self.remaining.checked_sub(count).ok_or(OutOfRange)?;
        Ok(())
    }

    pub(super) fn expand(&mut self, clip: &Clip, turns: usize) -> Result<(), OutOfRange> {
        let size = 1_usize
            .saturating_add(clip.notes().len())
            .saturating_add(clip.cuts().len());
        let count = size.saturating_mul(turns);
        self.inspect(count)?;
        self.keep(count)
    }

    pub(in super::super) const fn many_draws(&self) -> bool {
        self.low
    }
}
