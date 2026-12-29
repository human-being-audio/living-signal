//! Playing on with an edited song.

use std::{error::Error, fmt};

use timing::{Latency, Occurrence, OutOfRange};

use super::{Performance, Playing};
use crate::{
    Song,
    control::Hand,
    keys::{self, Press},
    segment::{NoteEvent, Window},
};

/// The edited song goes at another tempo, so it can only be played from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CannotFollow;

impl fmt::Display for CannotFollow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("this can only change while the song is stopped")
    }
}

impl Error for CannotFollow {}

/// The last event on each key given to this instrument, at most
/// 128, in key order. A hand can arrive before a scheduled release.
/// At equal times a release always precedes a strike.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Given(Vec<(u8, Occurrence, bool)>);

impl Given {
    pub(super) fn tell(&mut self, at: Occurrence, event: NoteEvent) {
        let (key, down) = match event {
            NoteEvent::On { key, .. } => (key, true),
            NoteEvent::Off { key, .. } => (key, false),
        };
        let next = (key, at, down);
        match self.0.binary_search_by_key(&key, |item| item.0) {
            Ok(i) => self.0[i] = self.0[i].max(next),
            Err(i) => self.0.insert(i, next),
        }
    }

    /// Nobody can join before this frame now. Releases from
    /// earlier only mattered to hands that could still arrive there.
    pub(super) fn forget_before(&mut self, before: Occurrence) {
        self.0.retain(|&(_, at, down)| down || at >= before);
    }

    fn lift(&mut self) -> Vec<u8> {
        self.0
            .drain(..)
            .filter_map(|(key, _, down)| down.then_some(key))
            .collect()
    }
}

impl Playing {
    /// After Undo a new strike cannot precede the last hand of the take.
    pub(super) fn fitting(&self, frame: Occurrence, event: NoteEvent) -> Occurrence {
        let first = self
            .closed
            .last()
            .map_or(frame, |last| last.frame.max(frame));
        keys::fitting(&self.presses, first, event)
    }

    /// The replacement can still be playing back earlier messages.
    /// Its written notes already describe this later boundary.
    pub(super) fn handed_to(&self) -> Occurrence {
        self.played_to.max(self.past.handed_to())
    }

    /// The track is gone, and with it everything that it was still about to do. Returns
    /// the keys that are down, which somebody has to let go.
    fn leave(&mut self) -> Vec<u8> {
        let at = self.handed_to();
        if let Some(recording) = self.recorded.last_mut() {
            recording.to.get_or_insert(at.max(recording.from));
            recording.removed = true;
        }
        self.past = super::past::Past::new(at);
        self.presses.retain(|press| press.frame < at);
        self.pressed.clear();
        self.let_go.clear();
        for event in keys::down_at(&self.presses, at) {
            let (NoteEvent::On { key, .. } | NoteEvent::Off { key, .. }) = event;
            self.presses.push(Press {
                frame: at,
                late: Latency::ZERO,
                event: NoteEvent::off(key),
                stopped: None,
            });
        }
        // Close the take at the boundary of the score, even if
        // this instrument is still playing from an earlier frame.
        self.closed.append(&mut self.presses);
        self.given.lift()
    }
}

/// Keys that a track was holding when an edit took it away. Nobody plays it any more,
/// so its instrument has to be told that they go up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Released {
    /// Its id.
    pub track: u64,
    /// The frame that it has been played to.
    pub at: Occurrence,
    pub keys: Vec<u8>,
}

impl Performance {
    /// Carry on with an edited song from wherever each track has been played
    /// to. Notes that are no longer there end. Notes that the edit would have
    /// started earlier wait for their next turn. If it has other tempos, they have to
    /// be changed first.
    ///
    /// Tracks and controls are known by their ids, so they can come, go and change
    /// places. Whatever a track that is gone was still holding is returned. If it comes
    /// back, it plays what was launched on it. A clip that is gone is not played any
    /// more, and nothing is played instead. Whoever joins does so where the others
    /// are, or on `from` if that is later: the first frame that somebody can still be
    /// told of. There may be no others.
    ///
    /// # Errors
    /// It goes at another tempo, or a position does not fit. Nothing changes.
    pub fn follow(
        &mut self,
        before: &Song,
        after: &Song,
        from: Occurrence,
    ) -> Result<Vec<Released>, CannotFollow> {
        if self.route.tempo() != after.tempo() {
            return Err(CannotFollow);
        }
        let mut next = self.clone();
        next.finish_retracing(before)
            .map_err(|OutOfRange| CannotFollow)?;
        let from = from.max(self.furthest());
        next.follow_clips(before, after)
            .map_err(|OutOfRange| CannotFollow)?;
        let released = next.take_on_tracks(before, after, from);
        next.take_on_controls(before, after, from);
        for track in 0..next.tracks.len() {
            next.tracks[track].past.edited = true;
            let stay = next.held(after, track);
            let stay = stay.map_err(|OutOfRange| CannotFollow)?;
            let Playing {
                pressed, let_go, ..
            } = &mut next.tracks[track];
            let gone = pressed.iter().filter(|key| !stay.contains(key));
            *let_go = gone.copied().collect();
        }
        *self = next;
        Ok(released)
    }

    /// Have what each track of the edited song has played so far, whatever its place is
    /// now. One that is new plays the Arrangement from a frame on.
    fn take_on_tracks(&mut self, before: &Song, after: &Song, from: Occurrence) -> Vec<Released> {
        let ids = (0..before.track_count()).map(|track| before.track_id(track));
        let mut were: Vec<_> = ids.zip(self.tracks.drain(..)).collect();
        for track in 0..after.track_count() {
            let id = after.track_id(track);
            let find = |all: &[(u64, Playing)]| all.iter().position(|&(other, _)| other == id);
            let playing = if let Some(at) = find(&were) {
                were.swap_remove(at).1
            } else if let Some(at) = find(&self.gone) {
                let (_, mut back) = self.gone.swap_remove(at);
                // It can have been further than the others when it went.
                back.pick_up(from.max(back.handed_to()));
                back
            } else {
                Playing::new(from)
            };
            self.tracks.push(playing);
        }
        let mut released = vec![];
        for (track, mut gone) in were {
            let (at, keys) = (gone.played_to, gone.leave());
            if !keys.is_empty() {
                released.push(Released { track, at, keys });
            }
            self.gone.push((track, gone));
        }
        released
    }

    /// The same for the controls. One whose lane has changed goes to where it is there.
    fn take_on_controls(&mut self, before: &Song, after: &Song, from: Occurrence) {
        let ids = (0..before.control_count()).map(|control| before.control_id(control));
        let lanes = (0..before.control_count()).map(|control| before.control(control));
        let mut were: Vec<_> = ids.zip(lanes.zip(self.hands.drain(..))).collect();
        for control in 0..after.control_count() {
            let id = after.control_id(control);
            let known = were.iter().position(|&(other, _)| other == id);
            let away = self.put_away.iter().position(|&(other, _)| other == id);
            let hand = if let Some(at) = known {
                let (_, (lane, mut hand)) = were.swap_remove(at);
                hand.follows(after.starts(control), lane != after.control(control));
                hand
            } else if let Some(at) = away {
                let (_, mut hand) = self.put_away.swap_remove(at);
                hand.follows(after.starts(control), true);
                hand.come_back(from);
                hand
            } else {
                Hand::joining(after.starts(control), from)
            };
            self.hands.push(hand);
        }
        let gone = were.into_iter().map(|(id, (_, hand))| (id, hand));
        self.put_away.extend(gone);
    }

    /// The keys a track is holding where it has been played to.
    pub(super) fn held(&self, song: &Song, track: usize) -> Result<Vec<u8>, OutOfRange> {
        let at = self.tracks[track].handed_to();
        let (window, mut keys) = (Window::new(&self.route, at..at)?, vec![]);
        if at <= self.tracks[track].picked_up {
            return Ok(keys);
        }
        let here = window.to;
        let mut segments = self.segments(song, track, here, here, Some(&window))?;
        segments.retain(|segment| window.touches(segment));
        for segment in segments {
            // The instrument may have joined after a return. Decide a
            // held note at its original attack, never at that pickup.
            segment.held(&self.route, &window, &mut keys)?;
        }
        Ok(keys)
    }
}
