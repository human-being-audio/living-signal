mod beats;

use std::{collections::VecDeque, error::Error, fmt};

use crate::{Lap, Occurrence, OutOfRange, ProjectFrame, Pulse, Quarters, Repeat, Stretch, Tempo};

pub use beats::{Beat, Beats};

/// The part of the song that repeats, never empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loop {
    start: Quarters,
    end: Quarters,
}

impl Loop {
    #[must_use]
    pub fn new(start: Quarters, end: Quarters) -> Option<Self> {
        (start < end).then_some(Self { start, end })
    }

    /// The fewest frames a pass can last. One that ends between frames is
    /// sometimes a frame longer.
    #[must_use]
    pub fn shortest_pass(self, tempo: Tempo) -> u64 {
        let frames = self
            .length()
            .and_then(|length| length.whole_steps(tempo.frame_length()));
        frames
            .ok()
            .and_then(|frames| u64::try_from(frames).ok())
            .unwrap_or(0)
    }

    #[must_use]
    pub const fn start(self) -> Quarters {
        self.start
    }

    #[must_use]
    pub const fn end(self) -> Quarters {
        self.end
    }

    /// # Errors
    /// The length does not fit.
    pub fn length(self) -> Result<Quarters, OutOfRange> {
        self.end.minus(self.start)
    }
}

/// An exact position in the song, and how many times the loop had wrapped by
/// then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub position: Quarters,
    pub pass: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    /// Before the transport started, or after it stopped.
    Stopped,
    Rolling(Moment),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryError {
    NotRecorded,
    Forgotten,
    /// Recording more would need room the history does not have.
    Full,
    /// A change came after the moment it was for.
    Late,
    OutOfRange,
}

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotRecorded => "the transport has not reached this occurrence",
            Self::Forgotten => "this occurrence is older than the history kept",
            Self::Full => "the transport history is full",
            Self::Late => "the loop or the tempo changed too late for the devices to follow",
            Self::OutOfRange => "the song position left the supported range",
        })
    }
}

impl Error for HistoryError {}

impl From<OutOfRange> for HistoryError {
    fn from(OutOfRange: OutOfRange) -> Self {
        Self::OutOfRange
    }
}

/// One pass, or the rest of one after the tempo has changed. It lasts until the
/// next begins.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Turn {
    first: Occurrence,
    lap: Lap,
    pulse: Pulse,
    /// Where in the song the pass begins.
    from: Quarters,
    /// The last beat of the pass before, if it falls on the first frame of this one.
    owes: Option<Beat>,
}

/// Where the song was at each recorded occurrence. It never allocates after
/// `new`, and never answers from the current playhead.
///
/// A position is worked out from the last change of tempo before it, never from
/// another frame, and the end of a pass is kept to a part of a frame. So a loop that
/// ends between frames stays with the tempo for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportHistory {
    started: Occurrence,
    repeat: Option<Repeat>,
    turns: VecDeque<Turn>,
    capacity: usize,
    kept_from: Occurrence,
    recorded_to: Occurrence,
    /// Where it stopped, if it has. It never starts again.
    stopped: Option<Occurrence>,
}

/// Part of a range, cut where the song position jumps, and where the tempo or the
/// time signature changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece<'a> {
    pub offset: u32,
    pub len: u32,
    /// The transport at the first frame of the piece.
    pub transport: Transport,
    /// How fast it goes, counted from the first frame of the piece. While the song
    /// is stopped it stays at the speed that it had on its last frame, or that it
    /// will have on its first.
    pub tempo: Stretch,
    /// What that is from, and where the bars are.
    pub pulse: &'a Pulse,
}

impl TransportHistory {
    /// `capacity` counts loop passes, including the one that is playing.
    ///
    /// # Errors
    /// The loop is shorter than a frame.
    pub fn new(
        started: Occurrence,
        from: Quarters,
        pulse: impl Into<Pulse>,
        looping: Option<Loop>,
        capacity: usize,
    ) -> Result<Self, OutOfRange> {
        let pulse = pulse.into();
        let repeat = looping.map(|looping| pulse.tempo.repeat(looping));
        let repeat = repeat.transpose()?;
        let capacity = capacity.max(1);
        let mut turns = VecDeque::with_capacity(capacity);
        turns.push_back(Turn {
            first: started,
            lap: Lap::start(&pulse.tempo, started, from)?,
            pulse,
            from,
            owes: None,
        });
        Ok(Self {
            started,
            repeat: repeat.filter(|repeat| from < repeat.looping().end()),
            turns,
            capacity,
            kept_from: Occurrence::new(i64::MIN),
            recorded_to: started,
            stopped: None,
        })
    }

    /// Record every occurrence before `end`.
    ///
    /// # Errors
    /// The history is full. What fitted stays recorded.
    pub fn record_to(&mut self, end: Occurrence) -> Result<(), HistoryError> {
        while let Some(next) = self.next_pass().filter(|next| next.first() < end) {
            self.begin(next)?;
        }
        self.recorded_to = self.recorded_to.max(end);
        Ok(())
    }

    /// Repeat another part from an occurrence on, or none. If the song is behind
    /// that part by then, it plays on to its end. A loop that ends on this very
    /// occurrence comes back once more.
    ///
    /// # Errors
    /// The occurrence has been recorded already, the history is full, or the loop
    /// is shorter than a frame.
    pub fn change(&mut self, from: Occurrence, looping: Option<Loop>) -> Result<(), HistoryError> {
        let pulse = self.last()?.pulse.clone();
        let repeat = looping.map(|looping| pulse.tempo.repeat(looping));
        self.go_on(from, &pulse, repeat.transpose()?.as_ref())
    }

    /// The same for a loop that has been worked out already, and at other tempos,
    /// which it is from. They have to be the same as before up to there.
    ///
    /// # Errors
    /// As for [`TransportHistory::change`], or the tempo that is under way there is
    /// another one.
    pub fn go_on(
        &mut self,
        from: Occurrence,
        pulse: &Pulse,
        repeat: Option<&Repeat>,
    ) -> Result<(), HistoryError> {
        if from < self.recorded_to {
            return Err(HistoryError::Late);
        }
        if self.has_stopped_by(from) {
            return Ok(());
        }
        while let Some(next) = self.next_pass().filter(|next| next.first() <= from) {
            self.begin(next)?;
        }
        self.recorded_to = from;
        let last = self.turns.back_mut().ok_or(OutOfRange)?;
        if !pulse.is_shared_with(&last.pulse) {
            let lap = last.lap.carried(&last.pulse.tempo, &pulse.tempo, from);
            let lap = lap.ok_or(HistoryError::Late)?;
            let is_begun = last.first < from;
            let turn = Turn {
                first: from,
                lap,
                pulse: pulse.clone(),
                from: last.from,
                owes: last.owes.filter(|_| !is_begun),
            };
            if is_begun {
                self.remember(turn)?;
            } else {
                *last = turn;
            }
        }
        let Turn { lap, pulse, .. } = self.last()?;
        let place = lap.place_at(&pulse.tempo, from)?;
        let reached = repeat.filter(|repeat| place < repeat.looping().end());
        self.repeat = reached.copied();
        Ok(())
    }

    fn last(&self) -> Result<&Turn, OutOfRange> {
        self.turns.back().ok_or(OutOfRange)
    }

    /// Stop on an occurrence, for good. Once it has stopped, this changes
    /// nothing. Before anything is recorded it can stop at any time, even before
    /// it starts.
    ///
    /// # Errors
    /// The occurrence has been recorded already.
    pub fn stop(&mut self, from: Occurrence) -> Result<(), HistoryError> {
        if from < self.recorded_to && self.recorded_to > self.started {
            return Err(HistoryError::Late);
        }
        self.stopped = Some(self.stopped.map_or(from, |stopped| stopped.min(from)));
        Ok(())
    }

    fn has_stopped_by(&self, occurrence: Occurrence) -> bool {
        self.stopped.is_some_and(|stopped| stopped <= occurrence)
    }

    /// The pass after the last one begins.
    fn begin(&mut self, next: Lap) -> Result<(), HistoryError> {
        let last = self.last()?;
        let looping = self.repeat.as_ref().ok_or(OutOfRange)?.looping();
        let turn = Turn {
            first: next.first(),
            lap: next,
            pulse: last.pulse.clone(),
            from: looping.start(),
            owes: last.owed(looping.end(), next.first())?,
        };
        self.remember(turn)
    }

    fn remember(&mut self, turn: Turn) -> Result<(), HistoryError> {
        if self.turns.len() == self.capacity {
            // One that is over before anything still kept makes room.
            if self.turns.get(1).unwrap_or(&turn).first > self.kept_from {
                self.recorded_to = self.recorded_to.max(turn.first);
                return Err(HistoryError::Full);
            }
            self.turns.pop_front();
        }
        self.turns.push_back(turn);
        Ok(())
    }

    /// Release everything before `occurrence`.
    pub fn forget_before(&mut self, occurrence: Occurrence) {
        self.kept_from = self.kept_from.max(occurrence);
        while self
            .turns
            .get(1)
            .is_some_and(|next| next.first <= occurrence)
        {
            self.turns.pop_front();
        }
    }

    /// # Errors
    /// The occurrence is not in the history.
    pub fn at(&self, occurrence: Occurrence) -> Result<Transport, HistoryError> {
        Ok(self.now(occurrence)?.0)
    }

    /// The same with the tempo there, and what that is from.
    fn now(&self, occurrence: Occurrence) -> Result<(Transport, Stretch, &Pulse), HistoryError> {
        if occurrence < self.kept_from {
            return Err(HistoryError::Forgotten);
        }
        if occurrence >= self.recorded_to {
            return Err(HistoryError::NotRecorded);
        }
        let begun = self.turns_by(occurrence).checked_sub(1);
        let turn = begun.filter(|_| !self.has_stopped_by(occurrence));
        let Some(Turn { lap, pulse, .. }) = turn.map(|turn| &self.turns[turn]) else {
            return self.still(occurrence);
        };
        let tempo = lap.stretch_at(&pulse.tempo, occurrence)?;
        let tempo = tempo.counted_from(ProjectFrame::new(occurrence.get()))?;
        let moment = Moment {
            position: tempo.quarters_at(ProjectFrame::new(0))?,
            pass: lap.number(),
        };
        Ok((Transport::Rolling(moment), tempo, pulse))
    }

    /// The song is not rolling here. It goes at the speed of its last frame, or of
    /// its first if it has not played any.
    fn still(&self, here: Occurrence) -> Result<(Transport, Stretch, &Pulse), HistoryError> {
        // No pass begins after a stop, and the one that it is in is never forgotten.
        let turn = if here < self.started {
            self.turns.front()
        } else {
            self.turns.back()
        };
        let Turn { lap, pulse, .. } = turn.ok_or(OutOfRange)?;
        let last = self.stopped.filter(|_| here >= self.started);
        let last = last.map_or(self.started.get(), |stopped| {
            stopped.get().saturating_sub(1)
        });
        let last = Occurrence::new(last.max(self.started.get()));
        let tempo = lap.stretch_at(&pulse.tempo, last)?;
        let tempo = tempo.resting_at(ProjectFrame::new(last.get()));
        Ok((Transport::Stopped, tempo.ok_or(OutOfRange)?, pulse))
    }

    /// Cut `len` occurrences wherever the song position jumps, and where the tempo
    /// or the time signature changes. The first occurrence missing from the history
    /// ends the pieces with an error.
    #[must_use]
    pub fn pieces(&self, from: Occurrence, len: u32) -> Pieces<'_> {
        Pieces {
            history: self,
            from,
            len,
            done: 0,
        }
    }

    /// The pass after the last one recorded, unless the loop is never reached.
    fn next_pass(&self) -> Option<Lap> {
        let Turn { lap, pulse, .. } = self.turns.back()?;
        let next = lap.next(&pulse.tempo, self.repeat.as_ref()?).ok()?;
        (!self.has_stopped_by(next.first())).then_some(next)
    }

    /// How many turns have begun by `occurrence`.
    fn turns_by(&self, occurrence: Occurrence) -> usize {
        self.turns.partition_point(|turn| turn.first <= occurrence)
    }

    /// The first occurrence after `occurrence` that does not simply follow on.
    fn next_change(&self, occurrence: Occurrence) -> Occurrence {
        let next = self.turns.get(self.turns_by(occurrence));
        let next = next.map_or(self.recorded_to, |next| next.first.min(self.recorded_to));
        let stopped = self.stopped.filter(|&stopped| stopped > occurrence);
        stopped.map_or(next, |stopped| stopped.min(next))
    }
}

#[derive(Clone, Debug)]
pub struct Pieces<'a> {
    history: &'a TransportHistory,
    from: Occurrence,
    len: u32,
    done: u32,
}

impl<'a> Pieces<'a> {
    fn piece(&self, left: u32) -> Result<Piece<'a>, HistoryError> {
        let first = self
            .from
            .get()
            .checked_add(i64::from(self.done))
            .ok_or(OutOfRange)?;
        let (transport, tempo, pulse) = self.history.now(Occurrence::new(first))?;
        let change = self.history.next_change(Occurrence::new(first));
        let mut run = change.get().checked_sub(first).ok_or(OutOfRange)?;
        if let Some(end) = tempo.end() {
            run = run.min(end.get());
        }
        if let Transport::Rolling(Moment { position, .. }) = transport
            && let Some(bar) = pulse.meters.change_after(position)
        {
            run = run.min(tempo.frame_at(bar)?.get());
        }
        let len = u32::try_from(run).map_or(left, |run| run.min(left));
        Ok(Piece {
            offset: self.done,
            len,
            transport,
            tempo,
            pulse,
        })
    }
}

impl<'a> Iterator for Pieces<'a> {
    type Item = Result<Piece<'a>, HistoryError>;

    fn next(&mut self) -> Option<Self::Item> {
        let left = self.len.checked_sub(self.done).filter(|&left| left > 0)?;
        let piece = self.piece(left);
        // After an error there is nothing trustworthy left to hand out.
        self.done = piece.as_ref().map_or(self.len, |piece| {
            self.done
                .checked_add(piece.len)
                .expect("a piece never passes the end of its range")
        });
        Some(piece)
    }
}
