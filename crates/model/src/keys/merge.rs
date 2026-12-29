//! One note at a time on each key. Pressing again restarts it, and
//! the first to let go ends it. Do this in the instrument's order.

use std::{collections::BTreeSet, num::NonZeroU16, sync::Arc};

use timing::{Occurrence, OutOfRange, Quarters, Route};
use touch::{KEYS, Tuning, Velocity};

use super::{Sound, Touch};
use crate::{Note, NoteFields, cycle::subtract, note_order::repeated};

/// Earlier messages come from a clip. Every live message has its place
/// in the original stream even after the press and release are paired.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Position {
    Written(Option<NonZeroU16>),
    Hand(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Edge {
    frame: Occurrence,
    position: Position,
    press: bool,
    key: u8,
    index: usize,
    caught: bool,
}

impl Edge {
    fn beat(self, sounds: &[Sound]) -> Quarters {
        let note = &sounds[self.index].note;
        if self.press {
            note.from
        } else if self.caught {
            note.stopped.map_or(note.to, |stop| stop.at)
        } else {
            note.to
        }
    }

    fn release(self, sounds: &[Sound]) -> Velocity {
        let note = &sounds[self.index].note;
        if self.caught {
            note.stopped.map_or(note.release, |stop| stop.velocity)
        } else {
            note.release
        }
    }

    fn same_key(self, sounds: &[Sound]) -> (bool, Touch, Quarters) {
        let note = &sounds[self.index].note;
        let touch = if self.press {
            note.touch
        } else {
            (self.release(sounds), Tuning::NONE)
        };
        (self.press, touch, self.beat(sounds))
    }
}

#[derive(Clone, Copy)]
struct Down {
    index: usize,
    from: Quarters,
    order: Option<NonZeroU16>,
}

#[derive(Default)]
struct Key {
    down: Option<Down>,
    end: Quarters,
}

/// Which position the instrument hears. A held note can be replaced
/// by another attack before it has lasted even one frame.
#[derive(Clone, Copy)]
enum Target {
    Press(usize),
    Release(usize),
    Held(usize),
}

impl Target {
    const fn press(self) -> bool {
        !matches!(self, Self::Release(_))
    }
}

/// Merge only where a hand and the written music meet. At another
/// sample rate several separate notes can start on the same frame.
/// Preserve their exact beats and fields, including any short taps.
fn untouched(sounds: &[Sound]) -> Vec<bool> {
    let mut keep = vec![true; sounds.len()];
    if sounds
        .iter()
        .all(|s| matches!(s.note.press_order, Position::Written(_)))
    {
        return keep;
    }
    if sounds
        .iter()
        .all(|s| matches!(s.note.press_order, Position::Hand(_)))
    {
        keep.fill(false);
        return keep;
    }
    let mut by_key: Vec<_> = (0..sounds.len()).collect();
    by_key.sort_unstable_by_key(|&i| (sounds[i].note.key, sounds[i].on, sounds[i].note.from));
    let mut from = 0;
    while from < by_key.len() {
        let first = &sounds[by_key[from]];
        let mut end = first.off;
        let mut until = first.note.to;
        let mut to = from;
        let mut hand = false;
        while let Some(&i) = by_key.get(to) {
            let s = &sounds[i];
            // Touching at the exact end is not an overlap. A start
            // rounded onto that frame can still precede the end beat.
            if s.note.key != first.note.key || (s.on >= end && s.note.from >= until) {
                break;
            }
            end = end.max(s.off);
            until = until.max(s.note.to);
            hand |= matches!(s.note.press_order, Position::Hand(_));
            to = to.saturating_add(1);
        }
        if hand {
            for &i in &by_key[from..to] {
                keep[i] = false;
            }
        }
        from = to;
    }
    keep
}

struct Writing {
    keys: [Key; KEYS as usize],
    notes: Vec<Note>,
    fields: NoteFields,
    /// The order of this frame's presses and releases.
    order: Vec<(u8, Target)>,
}

impl Writing {
    fn keep(&mut self, sound: &Sound, origin: Quarters) -> Result<usize, OutOfRange> {
        let note = sound.note;
        let order = |position| match position {
            Position::Written(order) => order,
            Position::Hand(_) => None,
        };
        let at = subtract(note.from, origin)?;
        if let Some(fields) = &sound.fields {
            self.fields.insert((note.key, at), Arc::clone(fields));
        }
        let index = self.notes.len();
        self.notes.push(Note {
            at,
            length: note.to.minus(note.from)?,
            key: note.key,
            velocity: note.touch.0,
            tuning: note.touch.1,
            release: note.release,
            press_order: order(note.press_order),
            release_order: order(note.release_order),
        });
        Ok(index)
    }

    fn apply(
        &mut self,
        sounds: &[Sound],
        edge: Edge,
        origin: Quarters,
        route: &Route,
    ) -> Result<(), OutOfRange> {
        let key = edge.key;
        let state = &mut self.keys[usize::from(key)];
        // A missing release belongs to that finger alone. A later
        // strike could have replaced it before this frame.
        if edge.caught && state.down.is_none_or(|held| held.index != edge.index) {
            return Ok(());
        }
        // Two beats on one frame can be the wrong way round.
        let mut beat = edge.beat(sounds).max(state.end);
        if let Some(held) = state.down.take()
            && sounds[held.index].on < edge.frame
        {
            // The first release ends the winning attack. A one-frame
            // minimum can put that release later than its written beat.
            if beat <= held.from {
                beat = route.quarters_at(edge.frame)?;
                if beat <= held.from {
                    return Err(OutOfRange);
                }
            }
            let at = subtract(held.from, origin)?;
            let source = &sounds[held.index];
            if let Some(extra) = &source.fields {
                self.fields.insert((key, at), Arc::clone(extra));
            }
            let (velocity, tuning) = source.note.touch;
            // Pressing it again is not letting go.
            let release = if edge.press {
                Velocity::NONE
            } else {
                edge.release(sounds)
            };
            self.order.push((key, Target::Release(self.notes.len())));
            self.notes.push(Note {
                at,
                length: beat.minus(held.from)?,
                key,
                velocity,
                tuning,
                release,
                press_order: held.order,
                release_order: None,
            });
            state.end = beat;
        }
        if edge.press {
            state.down = Some(Down {
                index: edge.index,
                from: beat,
                order: None,
            });
            self.order.push((key, Target::Held(edge.index)));
        }
        Ok(())
    }

    /// Only renumber a frame where something has changed. Clear any old
    /// positions when pitch order alone now gives the right result.
    fn number(&mut self) -> Result<(), OutOfRange> {
        self.order.retain(|&(key, target)| match target {
            Target::Held(index) => self.keys[usize::from(key)]
                .down
                .is_some_and(|held| held.index == index),
            Target::Press(_) | Target::Release(_) => true,
        });
        let sorted = self
            .order
            .is_sorted_by_key(|&(key, target)| (target.press(), key));
        for (place, &(key, target)) in (1_usize..).zip(&self.order) {
            let rank = if sorted {
                None
            } else {
                NonZeroU16::new(u16::try_from(place).map_err(|_| OutOfRange)?)
            };
            match target {
                Target::Held(_) => {
                    self.keys[usize::from(key)]
                        .down
                        .as_mut()
                        .ok_or(OutOfRange)?
                        .order = rank;
                }
                Target::Press(index) => self.notes[index].press_order = rank,
                Target::Release(index) => self.notes[index].release_order = rank,
            }
        }
        Ok(())
    }
}

pub(super) fn merged(
    sounds: &[Sound],
    origin: Quarters,
    route: &Route,
) -> Result<(Vec<Note>, NoteFields), OutOfRange> {
    if sounds.is_empty() {
        return Ok((vec![], NoteFields::new()));
    }
    let mut writing = Writing {
        keys: std::array::from_fn(|_| Key::default()),
        notes: Vec::with_capacity(sounds.len()),
        fields: NoteFields::new(),
        order: vec![],
    };
    let exact = untouched(sounds);
    let mut kept = Vec::with_capacity(sounds.len());
    for (sound, keep) in sounds.iter().zip(exact) {
        kept.push(keep.then(|| writing.keep(sound, origin)).transpose()?);
    }
    if writing.notes.len() == sounds.len() {
        return Ok((writing.notes, writing.fields));
    }
    let mut events = Vec::with_capacity(sounds.len().saturating_mul(2));
    for (index, sound) in sounds.iter().enumerate() {
        let key = sound.note.key;
        events.push(Edge {
            frame: sound.on,
            position: sound.note.press_order,
            press: true,
            caught: false,
            key,
            index,
        });
        events.push(Edge {
            frame: sound.off,
            position: sound.note.release_order,
            press: false,
            caught: false,
            key,
            index,
        });
    }
    if sounds.iter().any(|s| s.note.stopped.is_some()) {
        restore_releases(sounds, &mut events, route)?;
    }
    events.sort_unstable();
    for frame in events.chunk_by_mut(|a, b| a.frame == b.frame) {
        if frame.iter().all(|e| kept[e.index].is_some()) {
            continue;
        }
        repeated(frame, |edge| edge.key, |edge| edge.same_key(sounds));
        writing.order.clear();
        for &edge in frame.iter() {
            if let Some(i) = kept[edge.index] {
                let target = if edge.press {
                    Target::Press(i)
                } else {
                    Target::Release(i)
                };
                writing.order.push((edge.key, target));
            } else {
                writing.apply(sounds, edge, origin, route)?;
            }
        }
        writing.number()?;
    }
    Ok((writing.notes, writing.fields))
}

/// A song edit can remove the release that ended a live note. Restore
/// it in the take without losing the physical release, which can still
/// end a new strike on that key.
fn restore_releases(
    sounds: &[Sound],
    events: &mut Vec<Edge>,
    route: &Route,
) -> Result<(), OutOfRange> {
    let written: BTreeSet<_> = sounds
        .iter()
        .filter(|s| matches!(s.note.release_order, Position::Written(_)))
        .map(|s| (s.off, s.note.key))
        .collect();
    for (index, sound) in sounds.iter().enumerate() {
        let Some(stop) = sound.note.stopped else {
            continue;
        };
        let frame = route.frame_at(stop.at)?;
        let key = sound.note.key;
        if !written.contains(&(frame, key)) {
            events.push(Edge {
                frame,
                position: Position::Written(stop.order),
                press: false,
                caught: true,
                key,
                index,
            });
        }
    }
    Ok(())
}
