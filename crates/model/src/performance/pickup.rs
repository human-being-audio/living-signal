//! A finger and a clip can be holding the same key. The first
//! release from either side silences it until another strike.

use timing::{Loop, Occurrence, OutOfRange, Quarters};
use touch::KEYS;

use super::{Gesture, NoteEvent, Performance, Song, Source, Window, keys};
use crate::{
    Clip,
    cycle::{add, subtract},
    segment::{History, Segment},
};

type Releases = [Option<Occurrence>; KEYS as usize];

impl Performance {
    /// Jumping over an unchanged score does not require queueing
    /// every skipped note. Keep only releases still owed to a hand.
    pub(super) fn skip_to(
        &mut self,
        song: &Song,
        track: usize,
        to: Occurrence,
    ) -> Result<(), OutOfRange> {
        let part = &mut self.tracks[track];
        let first = part.presses.partition_point(|p| p.frame < part.past.to);
        let end = part.presses.partition_point(|p| p.frame < to);
        let held = std::mem::take(&mut part.past.fingers)
            .into_iter()
            .map(|(_, i)| i);
        // A release can only cut a finger short up to its next gesture.
        let mut until = [to; KEYS as usize];
        for i in (first..end).rev().chain(held) {
            let press = self.tracks[track].presses[i];
            let hand = Gesture::hand(press.frame, press.event);
            let end = std::mem::replace(&mut until[usize::from(hand.key())], press.frame);
            if matches!(press.event, NoteEvent::On { .. }) && press.stopped.is_none() {
                let stop = self.first_release(song, track, hand, end)?;
                self.tracks[track].presses[i].stopped = stop;
            }
        }
        self.tracks[track].restart(to);
        Ok(())
    }

    fn first_release(
        &self,
        song: &Song,
        track: usize,
        hand: Gesture,
        until: Occurrence,
    ) -> Result<Option<keys::Stop<Occurrence>>, OutOfRange> {
        let key = hand.key();
        let last = |at| -> Result<_, OutOfRange> {
            let mut ends = [None; KEYS as usize];
            self.releases(song, track, &[hand], at, &mut ends)?;
            Ok(ends[usize::from(key)].filter(|&end| end > hand.at))
        };
        let Some(mut first) = last(until)? else {
            return Ok(None);
        };
        // At least one release has happened by `first`, none by
        // `before`. Each look back cuts the remaining span in half.
        let mut before = hand.at;
        while before.get().abs_diff(first.get()) > 1 {
            let middle = Occurrence::new(before.get().midpoint(first.get()));
            if let Some(earlier) = last(middle)? {
                first = earlier;
            } else {
                before = middle;
            }
        }
        let window = Window::new(&self.route, first..crate::segment::following(first)?)?;
        let from = self.route.quarters_at(first)?;
        let mut events = vec![];
        for part in self.segments(song, track, from, window.to, Some(&window))? {
            if window.touches(&part) {
                part.play(&self.route, &window, &mut events, false)?;
            }
        }
        events.sort_unstable();
        for item in events {
            if let NoteEvent::Off { key: k, velocity } = item.event
                && k == key
            {
                return Ok(Some(keys::Stop {
                    at: first,
                    velocity,
                    order: item.written_order(),
                }));
            }
        }
        Err(OutOfRange)
    }

    /// Only the first block needs to look before the join. Keep the
    /// time and source of each strike until the final ordering pass.
    pub(super) fn pick_up(
        &mut self,
        song: &Song,
        track: usize,
        at: Occurrence,
        parts: &[Segment<'_>],
        written: &mut Vec<Gesture>,
    ) -> Result<Vec<Gesture>, OutOfRange> {
        let presses = &self.tracks[track].presses;
        let before = presses.partition_point(|press| press.frame < at);
        let prior = written.iter().any(|item| item.at < at);
        if before == 0 && !prior {
            return Ok(vec![]);
        }
        let mut ends = [None; KEYS as usize];
        if prior {
            // Two disjoint notes can start on the same frame. The
            // shorter one can already have ended both.
            let mut search = History::new(at);
            for attack in written.iter().filter(|note| note.at < at) {
                search.keys |= 1_u128 << attack.key();
                search.since = search.since.min(attack.at);
            }
            for part in parts {
                part.last_releases(&self.route, at, &mut ends, &mut search)?;
            }
        }
        self.tracks[track].known_releases(at, &mut ends);
        let mut held: Vec<_> = keys::strikes(&presses[..before], at)
            .into_iter()
            .map(|(frame, event)| Gesture::hand(frame, event))
            .collect();
        if !held.is_empty() {
            self.releases(song, track, &held, at, &mut ends)?;
        }
        let stays = |item: &Gesture| {
            item.at >= at || ends[usize::from(item.key())].is_none_or(|end| end <= item.at)
        };
        held.retain(stays);
        written.retain(|item| {
            if stays(item) {
                return true;
            }
            // Its attack was silenced. Its eventual release can still
            // end a hand that comes in before then.
            self.tracks[track].pressed.push(item.key());
            false
        });
        Ok(held)
    }

    /// Which keys can this track release? A long hold on another
    /// pitch never has to look through all the passes of a loop.
    fn pitches(&self, song: &Song, track: usize) -> u128 {
        let placed = song.track(track).iter().map(|p| p.clip);
        let launched = self.tracks[track]
            .switches
            .iter()
            .filter_map(|change| match change.to {
                Source::Launcher(id) => Some(id),
                _ => None,
            });
        placed
            .chain(launched)
            .filter_map(|id| song.clip(id))
            .fold(0, |keys, clip| keys | clip.pitches)
    }

    /// A turn that cannot release any of the outstanding keys. Resume
    /// on the switch itself, where the old source can owe a release.
    /// If an extra calculation does not fit, search normally.
    fn quiet_since(
        &self,
        song: &Song,
        track: usize,
        end: Occurrence,
        keys: u128,
    ) -> Option<Occurrence> {
        let change = self.switches_before(track, end).last();
        if let Some(switch) = change {
            match switch.to {
                Source::Stopped => return Some(switch.frame),
                Source::Launcher(id) => {
                    return (song.clip(id)?.pitches & keys == 0).then_some(switch.frame);
                }
                Source::Arrangement => {}
            }
        }
        // Keep the intro and the pass in which the loop or tempo
        // changed. Only after its return is the repeated span certain.
        let turns = self.route.changes().take_while(|&(at, _)| at < end);
        let (number, region) = if let Some((at, region)) = turns.last() {
            let beat = self.route.quarters_at(at).ok()?;
            (self.route.pass_at(beat).ok()?, region?)
        } else {
            (0, self.route.first()?)
        };
        let first = self
            .route
            .frame_at(self.route.pass(number).ok()?.to?)
            .ok()?;
        let since = change.map_or(first, |switch| first.max(switch.frame));
        if since >= end || repeats(song, track, region, keys).ok()? {
            return None;
        }
        Some(since)
    }

    /// Look backwards a pass at a time. A later release settles the
    /// question for that pitch. Stop at the earliest remaining strike.
    fn releases(
        &self,
        song: &Song,
        track: usize,
        held: &[Gesture],
        at: Occurrence,
        ends: &mut Releases,
    ) -> Result<(), OutOfRange> {
        let pitches = self.pitches(song, track);
        let mut end = at;
        let mut search = History::new(at);
        loop {
            let mut open = held.iter().filter(|note| {
                let key = note.key();
                note.at < end
                    && pitches & (1 << key) != 0
                    && ends[usize::from(key)].is_none_or(|off| off <= note.at)
            });
            let Some(first) = open.next() else {
                return Ok(());
            };
            let keys = open.fold(1_u128 << first.key(), |set, note| set | (1 << note.key()));
            if let Some(since) = self.quiet_since(song, track, end, keys) {
                end = since;
                continue;
            }
            let last = Occurrence::new(end.get().checked_sub(1).ok_or(OutOfRange)?);
            let number = self.route.pass_at(self.route.quarters_at(last)?)?;
            let pass = self.route.pass(number)?;
            let edge = pass
                .from
                .map(|beat| self.route.frame_at(beat))
                .transpose()?;
            let from = edge.map_or(first.at, |edge| edge.max(first.at));
            if from >= end {
                return Err(OutOfRange);
            }
            search.keys = keys;
            search.since = from;
            let window = Window::new(&self.route, from..end)?;
            let start = self.route.quarters_at(from)?;
            for part in self.segments(song, track, start, window.to, Some(&window))? {
                if window.touches(&part) {
                    part.last_releases(&self.route, end, ends, &mut search)?;
                }
            }
            end = from;
        }
    }
}

/// Test the actual beats of the Arrangement, before rounding. A short
/// note missed on one pass might still be heard on another.
fn repeats(song: &Song, track: usize, region: Loop, keys: u128) -> Result<bool, OutOfRange> {
    for placed in song.track(track) {
        if placed.at >= region.end() {
            break;
        }
        let clip = song.clip(placed.clip).ok_or(OutOfRange)?;
        if clip.pitches & keys == 0 {
            continue;
        }
        let part = Segment::of(clip, placed)?.between(Some(region.start()), Some(region.end()))?;
        let Some(part) = part else { continue };
        let length = subtract(part.to.ok_or(OutOfRange)?, part.from)?;
        if length >= clip.length() {
            return Ok(true);
        }
        // A shorter placement can still wrap once at the clip end.
        let end = add(part.offset, length)?;
        if contains(clip, keys, part.offset, end)?
            || (end > clip.length()
                && contains(clip, keys, Quarters::ZERO, subtract(end, clip.length())?)?)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn contains(clip: &Clip, keys: u128, from: Quarters, to: Quarters) -> Result<bool, OutOfRange> {
    for index in clip.indices(from, to)? {
        let note = &clip.notes()[index];
        if clip.possible(index)
            && keys & (1 << note.key) != 0
            && note.at < to
            && note.at.plus(note.length)? > from
        {
            return Ok(true);
        }
    }
    Ok(false)
}
