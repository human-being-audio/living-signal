//! Keep room for live keys on both sides of the handover.

use engine::{Controls, Engine, Payload, Schedule, ScheduleError};
use model::NoteEvent;
use timing::{Latency, NodeId, Nudge, Occurrence, OutOfRange, RenderFrame};

use super::{Entry, Part, payload};
use crate::SessionError;

type Owed = Vec<(NodeId, RenderFrame, Payload)>;

pub(crate) trait Delivery: Schedule {
    /// Offline, all notes are part of the song.
    fn tell(
        &mut self,
        node: NodeId,
        at: Occurrence,
        event: Payload,
        _hand: bool,
        _owed: &mut Owed,
    ) -> Result<(), ScheduleError> {
        self.schedule(node, at, event)
    }
}

impl Delivery for Box<dyn Engine> {}

impl Delivery for Controls {
    fn tell(
        &mut self,
        node: NodeId,
        at: Occurrence,
        event: Payload,
        hand: bool,
        owed: &mut Owed,
    ) -> Result<(), ScheduleError> {
        if !hand {
            return self.schedule(node, at, event);
        }
        // The song can take every one of its places. Keep these in the
        // same allowance as keys pressed after the handover.
        let behind = self.plan().plan().nodes[node.index()].input_latency;
        let due = at.arrives(behind)?;
        let sent = self.play_by_hand(node, due, event);
        if sent != Err(ScheduleError::Full) {
            return sent;
        }
        // A new engine can pick up a long history of old presses. Use the
        // song's room too before deferring a release to the next handover.
        match self.schedule(node, at, event) {
            Err(ScheduleError::Full) if matches!(event, Payload::NoteOff { .. }) => {
                owed.push((node, due, event));
                Ok(())
            }
            result => result,
        }
    }
}

impl Part<Controls> {
    /// Whether a track has the same instrument as in another part, working
    /// somewhere else.
    pub(crate) fn shares(&self, track: u64, other: &Self) -> bool {
        let plays = |part: &Self, node: NodeId| {
            part.entries
                .tracks
                .get(&track)
                .is_some_and(|on| on.node == node)
                || part.entries.receivers.get(&node) == Some(&track)
        };
        self.remotes.iter().any(|one| {
            plays(self, one.node)
                && other
                    .remotes
                    .iter()
                    .any(|two| plays(other, two.node) && one.turn.is_same(&two.turn))
        })
    }

    /// The frame of its own on which a track has to be told of something, for it
    /// to sound together with this frame of the song.
    pub(crate) fn enters(&self, track: u64, frame: Occurrence) -> Result<Occurrence, SessionError> {
        let at = frame.arrives(self.entries.wait)?;
        Ok(self.entries.reached(at, self.entries.tracks.get(&track))?)
    }

    /// A key goes down or up by hand on a frame of its track. `heard` is the
    /// frame of the song that it was played to.
    pub(crate) fn press(
        &mut self,
        (track, id): (usize, u64),
        event: NoteEvent,
        enters: Occurrence,
        heard: Occurrence,
    ) -> Result<(), SessionError> {
        let Some(&entry) = self.entries.tracks.get(&id) else {
            // Its devices are still to come. If it is still down by then, they hear it.
            let late = u32::try_from(enters.get() - heard.get()).unwrap_or(0);
            let late = Latency::new(late);
            self.performance.press(track, enters, late, event);
            return Ok(());
        };
        let at = self.entries.in_engine(enters, entry)?;
        let at = at.arrives(entry.behind)?;
        // A nudged track is meant to be nudged, so that is no reason to move
        // what was played.
        let still = Entry {
            nudge: Nudge::default(),
            ..entry
        };
        let late = self.entries.in_song(at, still)?.get() - heard.get();
        let late = Latency::new(u32::try_from(late).unwrap_or(0));
        let tell = |told: Occurrence| -> Result<(), SessionError> {
            let later = told.get().checked_sub(enters.get()).ok_or(OutOfRange)?;
            let at = RenderFrame::new(at.get().checked_add(later).ok_or(OutOfRange)?);
            match (
                self.engine.play_by_hand(entry.node, at, payload(event)),
                event,
            ) {
                (Err(ScheduleError::Full), NoteEvent::Off { .. }) => {
                    self.owed.push((entry.node, at, payload(event)));
                    Ok(())
                }
                (sent, _) => Ok(sent?),
            }
        };
        let strike = self.performance.strike_at(track, enters);
        let sent = self
            .performance
            .try_press(track, enters, late, event, tell)?;
        if matches!(event, NoteEvent::On { .. }) {
            let when = self.entries.in_engine(strike, entry)?;
            self.entries.room.pressed(entry.node, when, sent.is_none());
        }
        Ok(())
    }

    /// Whether a key can go down on a track now, and come up again. What is still owed
    /// goes first, or the end of an older note would end the new one.
    pub(crate) fn has_room(&mut self, track: usize, id: u64, enters: Occurrence) -> bool {
        self.settle();
        let Some(&entry) = self.entries.tracks.get(&id) else {
            return true;
        };
        let pending = self.performance.pending_key_count(track);
        let strike = self.performance.strike_at(track, enters);
        let at = self.entries.in_engine(strike, entry);
        self.owed.is_empty()
            && self.engine.can_press(entry.node, pending)
            && at.is_ok_and(|when| {
                self.entries
                    .room
                    .can_press(entry.node, when, self.engine.next())
            })
    }

    /// Say what there was no room for before. The key that has gone up may not even be
    /// down yet, so it is never said early.
    pub(crate) fn settle(&mut self) {
        let next = self.engine.next();
        let engine = &mut self.engine;
        self.owed.retain(|&(node, at, payload)| {
            let sent = engine.play_by_hand(node, at.max(next), payload);
            sent == Err(ScheduleError::Full)
        });
    }
}
