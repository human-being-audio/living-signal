//! Where the song is, for one that hears it at a time of its own.

use std::sync::Arc;

use timing::{Beats, HistoryError, Occurrence, OutOfRange, Pieces, TransportHistory};

use crate::{
    changes::Changes,
    engine::{Buffers, Start},
    seat::Turns,
    stop::Stop,
};

/// What the song did, as far as somebody has come with it. All that hear it are told the
/// same, and each comes to it in its own time.
#[derive(Debug)]
pub(crate) struct Course {
    history: TransportHistory,
    changes: Arc<Changes>,
    /// How many of them it has come to.
    changed: usize,
    stop: Arc<Stop>,
}

impl Course {
    pub(crate) fn new(start: &Start, buffers: Buffers, turns: &Turns) -> Result<Self, OutOfRange> {
        Ok(Self {
            history: TransportHistory::new(
                Occurrence::new(start.pre_roll.into()),
                start.from,
                start.pulse.clone(),
                start.looping,
                buffers.passes,
            )?,
            changes: Arc::clone(turns.teller.changes()),
            changed: 0,
            stop: Arc::clone(&turns.stop),
        })
    }

    /// The first moment of the song that isn't played any more.
    pub(crate) fn stops_at(&self) -> Option<Occurrence> {
        self.stop.at()
    }

    /// Nobody asks for anything before that again.
    pub(crate) fn forget_before(&mut self, first: Occurrence) {
        self.history.forget_before(first);
    }

    /// Go on from one moment of the song to before another.
    pub(crate) fn follow(
        &mut self,
        first: Occurrence,
        end: Occurrence,
    ) -> Result<(), HistoryError> {
        if let Some(stop) = self.stop.at() {
            self.history.stop(stop.max(first))?;
        }
        while let Some(change) = self.changes.get(self.changed).filter(|new| new.from < end) {
            let repeat = change.repeat.as_ref();
            self.history.go_on(change.from, &change.pulse, repeat)?;
            self.changed += 1;
        }
        self.history.record_to(end)
    }

    pub(crate) fn pieces(&self, from: Occurrence, len: u32) -> Pieces<'_> {
        self.history.pieces(from, len)
    }

    pub(crate) fn beats(&self, from: Occurrence, end: Occurrence) -> Beats<'_> {
        self.history.beats(from, end)
    }
}
