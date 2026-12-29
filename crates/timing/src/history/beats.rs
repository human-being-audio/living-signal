use super::{TransportHistory, Turn};
use crate::{BarPlace, Occurrence, OutOfRange, Quarters};

/// A beat of the time signature, on the first frame at or after it. That is where a
/// note on the beat begins too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beat {
    pub on: Occurrence,
    /// Whether a bar begins with it.
    pub is_first: bool,
}

impl Turn {
    /// The beat on a frame of it, if there is one, and the place of the next beat.
    fn beat_on(&self, on: Occurrence) -> Result<(Option<Beat>, Quarters), OutOfRange> {
        let (tempo, meters) = (&self.pulse.tempo, &self.pulse.meters);
        let place = self.lap.place_at(tempo, on)?;
        let BarPlace { bar, beat, past } = meters.place_at(place)?;
        let last = place.minus(past)?;
        let is_here = last >= self.from && self.lap.frame_at(tempo, last)? == on;
        let beat = Beat {
            on,
            is_first: beat == 0,
        };
        // A bar line is a beat too, so the next one is never further than this.
        Ok((
            is_here.then_some(beat),
            last.plus(meters.meter_in(bar).beat())?,
        ))
    }

    /// The first beat from one frame of it to before another.
    fn beat_in(&self, from: Occurrence, end: Occurrence) -> Result<Option<Beat>, OutOfRange> {
        let (beat, next) = self.beat_on(from)?;
        if beat.is_some() {
            return Ok(beat);
        }
        if self.owes.is_some() && from == self.first {
            return Ok(self.owes);
        }
        let on = self.lap.frame_at(&self.pulse.tempo, next)?;
        if on >= end {
            return Ok(None);
        }
        Ok(self.beat_on(on)?.0)
    }

    /// The last beat of what repeats, if it is so late that the next pass has begun by
    /// its frame.
    pub(super) fn owed(&self, end: Quarters, next: Occurrence) -> Result<Option<Beat>, OutOfRange> {
        let BarPlace { beat, past, .. } = self.pulse.meters.place_at(end)?;
        let last = end.minus(past)?;
        // One at the very end is not played, and the one before that is long over.
        let is_late = past > Quarters::ZERO && self.lap.frame_at(&self.pulse.tempo, last)? >= next;
        Ok(is_late.then_some(Beat {
            on: next,
            is_first: beat == 0,
        }))
    }
}

impl TransportHistory {
    /// Every beat that was played from one occurrence to before another, as far as it
    /// is recorded and kept. There is never more than one on a frame: what the song has
    /// come to by then counts.
    #[must_use]
    pub fn beats(&self, from: Occurrence, end: Occurrence) -> Beats<'_> {
        let end = end.min(self.recorded_to);
        Beats {
            history: self,
            next: from.max(self.started).max(self.kept_from),
            end: self.stopped.map_or(end, |stopped| end.min(stopped)),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Beats<'a> {
    history: &'a TransportHistory,
    next: Occurrence,
    end: Occurrence,
}

impl Iterator for Beats<'_> {
    type Item = Beat;

    fn next(&mut self) -> Option<Beat> {
        let turns = &self.history.turns;
        while self.next < self.end {
            let after = self.history.turns_by(self.next);
            let turn = turns.get(after.checked_sub(1)?)?;
            let end = turns
                .get(after)
                .map_or(self.end, |next| next.first.min(self.end));
            if let Some(beat) = turn.beat_in(self.next, end).ok()? {
                self.next = Occurrence::new(beat.on.get().checked_add(1)?);
                return Some(beat);
            }
            self.next = end;
        }
        None
    }
}
