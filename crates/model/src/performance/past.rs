//! Written notes already handed to an instrument. A new engine may
//! need to play part of them again after the musician edited the clip.
//! Keep the hands apart. They can arrive after the song was queued.

use std::{collections::VecDeque, ops::Range, sync::Arc};

use timing::{Occurrence, OutOfRange};
use touch::KEYS;

use super::{Gesture, NoteEvent, Performance, Playing, Song, keys};
use crate::segment::MOST;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Past {
    /// Everything in [from, to) was sent, including the silences.
    from: Occurrence,
    pub(super) to: Occurrence,
    /// If an unedited score is being read again before the retained
    /// span, the old instrument has already been told up to here.
    retracing: Option<Occurrence>,
    sent: Arc<VecDeque<Gesture>>,
    trimmed: bool,
    /// At the left edge keep only the last release and the last
    /// surviving strike per key. A release can also end a finger.
    earlier: Vec<Gesture>,
    pub(super) edited: bool,
    /// At most one strike per key, by its place in the take.
    pub(super) fingers: Vec<(u8, usize)>,
}

impl Past {
    pub(super) fn new(at: Occurrence) -> Self {
        Self {
            from: at,
            to: at,
            retracing: None,
            sent: Arc::default(),
            trimmed: false,
            earlier: vec![],
            edited: false,
            fingers: vec![],
        }
    }

    fn available_from(&self) -> Option<Occurrence> {
        // Even before its first block, a replacement may have
        // discarded the part before its entry.
        (self.edited && (self.trimmed || self.retracing.is_some())).then_some(self.from)
    }

    pub(super) fn lost(&self, at: Occurrence) -> bool {
        self.available_from().is_some_and(|first| at < first)
    }

    fn started(&self) -> bool {
        self.from < self.to || self.trimmed
    }

    pub(super) fn includes(&self, at: Occurrence) -> bool {
        self.from <= at && at <= self.to && self.started()
    }

    pub(super) fn handed_to(&self) -> Occurrence {
        self.retracing.unwrap_or(self.to)
    }

    pub(super) fn remember(&mut self, events: &[Gesture], end: Occurrence) {
        if end <= self.to {
            return;
        }
        if !events.is_empty() {
            Arc::make_mut(&mut self.sent).extend(events);
        }
        self.to = end;
        if let Some(until) = self.retracing {
            self.trimmed = true;
            if end >= until {
                self.retracing = None;
            }
        }
        // Bound the history even in a very long performance. Treat
        // everything on one frame as a unit at either end.
        if self.sent.len() > MOST {
            let last = self.sent.len().saturating_sub(MOST + 1);
            let edge = Occurrence::new(self.sent[last].at.get().saturating_add(1));
            self.forget_before(edge);
        }
    }

    fn forget_before(&mut self, before: Occurrence) {
        if before <= self.from {
            return;
        }
        self.from = before.min(self.to);
        self.trimmed = true;
        if self.sent.front().is_none_or(|item| item.at >= self.from) {
            return;
        }
        let sent = Arc::make_mut(&mut self.sent);
        while let Some(old) = sent.pop_front_if(|item| item.at < self.from) {
            self.earlier.retain(|item| {
                item.key() != old.key()
                    || matches!(
                        (item.event, old.event),
                        (NoteEvent::Off { .. }, NoteEvent::On { .. })
                    )
            });
            self.earlier.push(old);
        }
    }

    fn between(&self, time: Range<Occurrence>) -> impl Iterator<Item = Gesture> {
        let first = self.sent.partition_point(|item| item.at < time.start);
        self.sent
            .range(first..)
            .take_while(move |item| item.at < time.end)
            .copied()
    }
}

impl Playing {
    /// Outside the retained span only an unchanged score can be
    /// retraced. A finger may already have been down at its start.
    pub(super) fn retrace(&mut self, from: Occurrence) {
        // A later entry must first cross the gap if the score was
        // edited or a finger is waiting for a written release.
        if self.past.includes(from) || self.past.lost(from) {
            return;
        }
        if self.past.to < from {
            // Bringing a deleted track back can leave only releases
            // at the old edge. None of those is waiting for a note.
            let until = self.presses.partition_point(|p| p.frame < from);
            let pending = self.presses[..until]
                .iter()
                .rev()
                .take_while(|p| p.frame >= self.past.to)
                .any(|p| matches!(p.event, NoteEvent::On { .. }));
            if self.past.edited || !self.past.fingers.is_empty() || pending {
                return;
            }
        }
        self.restart(from);
    }

    pub(super) fn restart(&mut self, from: Occurrence) {
        let mut past = Past::new(from);
        if self.past.started() || self.past.retracing.is_some() {
            past.retracing = Some(self.past.handed_to().max(from));
        }
        for (i, press) in self
            .presses
            .iter()
            .enumerate()
            .take_while(|(_, p)| p.frame < from)
        {
            past.key(i, press);
        }
        self.past = past;
        self.pressed.clear();
        self.let_go.clear();
    }

    /// A finger can have let go of a written note or the other way
    /// round, including before this instrument's first block.
    pub(super) fn known_releases(
        &self,
        at: Occurrence,
        ends: &mut [Option<Occurrence>; KEYS as usize],
    ) {
        for press in self.presses.iter().take_while(|p| p.frame < at) {
            let (key, up) = match press.event {
                NoteEvent::Off { key, .. } => (key, press.frame),
                NoteEvent::On { key, .. } => {
                    // A rewind can start after the written release.
                    let Some(stop) = press.stopped.filter(|stop| stop.at <= at) else {
                        continue;
                    };
                    (key, stop.at)
                }
            };
            let end = &mut ends[usize::from(key)];
            *end = Some(end.map_or(up, |last| last.max(up)));
        }
    }

    /// The song's prior attacks and the fingers still down, with
    /// their real timestamps. The final pass orders the two together.
    fn down(&self, at: Occurrence) -> Vec<Gesture> {
        let mut strikes = [None; KEYS as usize];
        let mut ends = [None; KEYS as usize];
        let prior = self.past.sent.iter().take_while(|item| item.at < at);
        for &item in self.past.earlier.iter().chain(prior) {
            let k = usize::from(item.key());
            match item.event {
                NoteEvent::On { .. } => strikes[k] = Some(item),
                NoteEvent::Off { .. } => {
                    ends[k] = Some(item.at);
                    strikes[k] = None;
                }
            }
        }
        self.known_releases(at, &mut ends);
        let hands = keys::strikes(&self.presses, at)
            .into_iter()
            .map(|(frame, event)| Gesture::hand(frame, event));
        let mut written: Vec<_> = strikes.into_iter().flatten().collect();
        written.sort_unstable();
        written
            .into_iter()
            .chain(hands)
            .filter(|item| ends[usize::from(item.key())].is_none_or(|off| off <= item.at))
            .collect()
    }

    /// The written keys in `pressed` still describe the first unsent
    /// frame. Do not press or release them again during this replay.
    pub(super) fn supply(
        &mut self,
        time: Range<Occurrence>,
        joining: bool,
        events: &mut Vec<Gesture>,
    ) {
        if time.is_empty() {
            return;
        }
        self.remember_releases(events, time.end);
        let start = time.start;
        if !self.past.includes(start) || !joining && start == self.past.to {
            self.past.remember(events, time.end);
            return;
        }
        let mut saved = if joining { self.down(start) } else { vec![] };
        saved.extend(self.past.between(time.clone()));
        self.past.remember(events, time.end);
        saved.append(events);
        if joining {
            // At the join itself a song release has already cancelled
            // the strike. The new instrument never received that note.
            let mut up = 0_u128;
            saved.retain(|item| {
                if item.at == start && matches!(item.event, NoteEvent::Off { .. }) {
                    up |= 1_u128 << item.key();
                    return false;
                }
                true
            });
            saved.retain(|item| item.at >= start || up & (1_u128 << item.key()) == 0);
        }
        *events = saved;
    }
}

impl Past {
    fn key(&mut self, i: usize, press: &keys::Press) {
        let (NoteEvent::Off { key, .. } | NoteEvent::On { key, .. }) = press.event;
        self.fingers.retain(|&(k, _)| k != key);
        if matches!(press.event, NoteEvent::On { .. }) && press.stopped.is_none() {
            self.fingers.push((key, i));
        }
    }
}

impl Playing {
    /// A musician can press a key after the instrument has already
    /// been told about the next few buffers of the song.
    pub(super) fn press(&mut self, mut press: keys::Press) {
        if press.frame < self.past.to {
            if let NoteEvent::On { key, .. } = press.event {
                let mut after = self.past.between(press.frame..self.past.to);
                press.stopped = after.find_map(|item| match item.event {
                    NoteEvent::Off { key: k, velocity } if key == k && item.at > press.frame => {
                        Some(keys::Stop {
                            at: item.at,
                            velocity,
                            order: item.written_order(),
                        })
                    }
                    _ => None,
                });
            }
            self.past.key(self.presses.len(), &press);
        }
        self.presses.push(press);
    }

    /// Save just the first release which actually cut short a finger.
    /// At the same time a release precedes a new press of that key.
    fn remember_releases(&mut self, events: &[Gesture], end: Occurrence) {
        if self.presses.is_empty() || self.past.to >= end {
            return;
        }
        let mut next = self
            .presses
            .partition_point(|press| press.frame < self.past.to);
        if next == self.presses.len() && self.past.fingers.is_empty() {
            return;
        }
        for event in events {
            let NoteEvent::Off { key, velocity } = event.event else {
                continue;
            };
            while self.presses.get(next).is_some_and(|p| p.frame < event.at) {
                self.past.key(next, &self.presses[next]);
                next = next.saturating_add(1);
            }
            if let Some(i) = self.past.fingers.iter().position(|&(k, _)| k == key) {
                let (_, finger) = self.past.fingers.swap_remove(i);
                self.presses[finger].stopped = Some(keys::Stop {
                    at: event.at,
                    velocity,
                    order: event.written_order(),
                });
            }
        }
        while self.presses.get(next).is_some_and(|p| p.frame < end) {
            self.past.key(next, &self.presses[next]);
            next = next.saturating_add(1);
        }
    }
}

impl Performance {
    /// The same with nothing played by hand so far, and no key down.
    #[must_use]
    pub fn without_hands(mut self) -> Self {
        for track in &mut self.tracks {
            track.presses.clear();
            track.closed.clear();
            track.given = super::following::Given::default();
            track.past.fingers.clear();
            track.recorded.clear();
        }
        self
    }

    /// Forget what was played by hand before a frame, on every track where no key
    /// was down by then. Nobody can join in before it any more.
    pub fn forget_hands_before(&mut self, frame: Occurrence) {
        for Playing {
            presses,
            past,
            closed,
            given,
            ..
        } in &mut self.tracks
        {
            given.forget_before(frame);
            if closed.last().is_some_and(|p| p.frame < frame) {
                closed.clear();
            }
            let old = presses.partition_point(|press| press.frame < frame);
            if old > 0 && keys::down_at(presses, frame).is_empty() {
                presses.drain(..old);
                past.fingers.retain_mut(|(_, i)| {
                    if *i < old {
                        return false;
                    }
                    *i = i.saturating_sub(old);
                    true
                });
            }
        }
    }

    /// A first edit may arrive before the new instrument has caught
    /// up with the old one. Keep the old score to its actual boundary
    /// while leaving playback and audio cues where they were.
    pub(super) fn finish_retracing(&mut self, song: &Song) -> Result<(), OutOfRange> {
        for track in 0..self.tracks.len() {
            let playing = &self.tracks[track];
            if !playing.past.edited && playing.past.to < playing.played_to {
                self.skip_to(song, track, playing.played_to)?;
            }
            // A second jump can still fall before the first
            // instrument's deadline. Finish up to that frame.
            let playing = &self.tracks[track];
            let Some(to) = playing.past.retracing else {
                continue;
            };
            let (played_to, sounding) = (playing.played_to, playing.sounding);
            self.deliver(song, track, to, None)?;
            let playing = &mut self.tracks[track];
            (playing.played_to, playing.sounding) = (played_to, sounding);
        }
        Ok(())
    }

    /// The past before this is not available for a device change.
    /// Without edits the score still says exactly what to play.
    #[must_use]
    pub fn earliest_history(&self, track: usize) -> Option<Occurrence> {
        self.tracks.get(track)?.past.available_from()
    }

    /// When nobody can warm up from that far back, remember only
    /// the state of the keys, not every individual gesture.
    pub fn forget_written_before(&mut self, before: Occurrence) {
        for track in &mut self.tracks {
            track.past.forget_before(before);
        }
    }
}
