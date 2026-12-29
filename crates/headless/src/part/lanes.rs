//! A control may turn knobs at different distances from the source.
//! Read the lane once and deliver only as far as each clock needs.
//! A later delivery must never get ahead of another lane at that device.

use std::collections::{HashMap, VecDeque};

use engine::{Payload, ScheduleError};
use model::Song;
use timing::{NodeId, Occurrence, OutOfRange, RenderFrame};

use super::{Entries, Entry, Part, SessionError, Turned, hands::Delivery};

type Change = (Occurrence, f64);
type Told = Vec<(NodeId, Occurrence, Payload, bool)>;
type Through<'a> = dyn Fn(&Entries, Option<&Entry>) -> Result<Occurrence, OutOfRange> + 'a;

pub(super) fn places(
    primary: &[Turned],
    also: &[Turned],
    entry: impl Fn(NodeId, u32) -> Result<Entry, SessionError>,
) -> Result<HashMap<u64, Vec<Entry>>, SessionError> {
    let mut places = HashMap::new();
    for on in primary {
        let first = entry(on.node, on.setting)?;
        if places.insert(on.control, vec![first]).is_some() {
            return Err(SessionError::WrongTracks);
        }
    }
    for on in also {
        let list = places
            .get_mut(&on.control)
            .ok_or(SessionError::WrongTracks)?;
        list.push(entry(on.node, on.setting)?);
    }
    Ok(places)
}

impl Entries {
    /// Pick up a lane from the earliest moment any device needs.
    pub(super) fn pickup(&self, id: u64, first: RenderFrame) -> Result<Occurrence, OutOfRange> {
        let Some(places) = self.controls.get(&id) else {
            return Ok(self.reached(first, None)?.max(self.from));
        };
        let mut from = self.in_song(first, places[0])?;
        for &entry in &places[1..] {
            from = from.min(self.in_song(first, entry)?);
        }
        Ok(from.max(self.from))
    }

    fn say(&self, entry: Entry, (frame, value): Change, told: &mut Told) -> Result<(), OutOfRange> {
        let at = self.in_engine(frame, entry)?;
        told.push((
            entry.node,
            at,
            Payload::Set {
                setting: entry.setting,
                value,
            },
            false,
        ));
        Ok(())
    }
}

const MAX_WAITING: usize = 65_536;

#[derive(Debug)]
struct Path {
    entry: Entry,
    waiting: VecDeque<Change>,
}

#[derive(Debug)]
pub(crate) struct Later {
    first: RenderFrame,
    paths: HashMap<(NodeId, u32), Path>,
    waiting: usize,
}

impl Later {
    pub(crate) fn new(first: RenderFrame) -> Self {
        Self {
            first,
            paths: HashMap::new(),
            waiting: 0,
        }
    }

    fn deliver(
        &mut self,
        entries: &Entries,
        through: &Through<'_>,
        told: &mut Told,
    ) -> Result<(), OutOfRange> {
        for path in self.paths.values_mut() {
            let end = through(entries, Some(&path.entry))?;
            while path.waiting.front().is_some_and(|&(at, _)| at < end) {
                if let Some(change) = path.waiting.pop_front() {
                    self.waiting -= 1;
                    entries.say(path.entry, change, told)?;
                }
            }
        }
        Ok(())
    }

    fn share(
        &mut self,
        entries: &Entries,
        entry: Entry,
        end: Occurrence,
        changes: &[Change],
        told: &mut Told,
    ) -> Result<(), SessionError> {
        let path = self
            .paths
            .entry((entry.node, entry.setting))
            .or_insert_with(|| Path {
                entry,
                waiting: VecDeque::new(),
            });
        // A warm start can hear this path later in the song than the
        // lane's pickup. Only its last value so far belongs at that start.
        let first = entries.in_song(self.first, entry)?.max(entries.from);
        let skip = changes
            .partition_point(|&(at, _)| at <= first)
            .saturating_sub(1);
        for &(at, value) in &changes[skip..] {
            let at = first.max(at);
            if at < end {
                entries.say(entry, (at, value), told)?;
            } else {
                if self.waiting >= MAX_WAITING {
                    return Err(ScheduleError::Full.into());
                }
                path.waiting.push_back((at, value));
                self.waiting += 1;
            }
        }
        Ok(())
    }
}

impl<E: Delivery> Part<E> {
    pub(super) fn lanes(
        &mut self,
        song: &Song,
        through: &Through<'_>,
        told: &mut Told,
    ) -> Result<(), SessionError> {
        let entries = &self.entries;
        self.later.deliver(entries, through, told)?;
        for index in 0..song.control_count() {
            let Some(places) = entries.controls.get(&song.control_id(index)) else {
                self.performance
                    .play_control(song, index, through(entries, None)?)?;
                continue;
            };
            let mut end = through(entries, Some(&places[0]))?;
            for place in &places[1..] {
                end = end.max(through(entries, Some(place))?);
            }
            let changes = self.performance.play_control(song, index, end)?;
            if let &[entry] = places.as_slice() {
                for change in changes {
                    entries.say(entry, change, told)?;
                }
            } else if !changes.is_empty() {
                for &entry in places {
                    let to = through(entries, Some(&entry))?;
                    self.later.share(entries, entry, to, &changes, told)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
