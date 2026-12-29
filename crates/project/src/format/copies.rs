//! A private checkpoint can repeat the same bar thousands of times.
//! Resolve a flat set of copies before any normal repair or editing.

use std::{
    borrow::Cow,
    collections::{HashMap, hash_map::Entry},
    fmt,
    hash::{Hash, Hasher},
};

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{IntoDeserializer, SeqAccess, Visitor, value::SeqAccessDeserializer},
};

use super::{Id, Mends, NOTE_COPIES, OpenError, Written, WrittenClip};
use crate::Note;

const COPIES: usize = 1 << 16;
const NOTES: usize = 1 << 20;

#[derive(Default)]
pub(super) struct Notes<'a> {
    pub(super) list: Cow<'a, [Note]>,
    pub(super) from: Option<Id>,
}

impl<'a> Notes<'a> {
    pub(super) const fn of(list: &'a [Note]) -> Self {
        Self {
            list: Cow::Borrowed(list),
            from: None,
        }
    }
}

impl Serialize for Notes<'_> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self.from {
            Some(id) => id.serialize(to),
            None => self.list.serialize(to),
        }
    }
}

struct Read;

impl<'de> Visitor<'de> for Read {
    type Value = Notes<'static>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the notes or the id of the clip to copy them from")
    }

    fn visit_str<E: serde::de::Error>(self, id: &str) -> Result<Self::Value, E> {
        Ok(Notes {
            from: Some(Id::deserialize(id.into_deserializer())?),
            ..Notes::default()
        })
    }

    fn visit_seq<A: SeqAccess<'de>>(self, notes: A) -> Result<Self::Value, A::Error> {
        let list = Vec::deserialize(SeqAccessDeserializer::new(notes))?;
        Ok(Notes {
            list: Cow::Owned(list),
            from: None,
        })
    }
}

impl<'de> Deserialize<'de> for Notes<'_> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(Read)
    }
}

/// Unknown fields can be arbitrarily large. They must stay explicit.
fn plain(notes: &[Note]) -> bool {
    (1..=64).contains(&notes.len())
        && notes
            .iter()
            .all(|n| n.extra.is_none() && n.chance == 1000 && n.rolls_as.is_none())
}

#[derive(Eq)]
struct Bar<'a>(&'a [Note]);

impl PartialEq for Bar<'_> {
    fn eq(&self, other: &Self) -> bool {
        // Musical equality alone deliberately ignores the note number.
        self.0 == other.0
            && self
                .0
                .iter()
                .zip(other.0)
                .all(|(a, b)| a.number == b.number)
    }
}

impl Hash for Bar<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for n in self.0 {
            (
                n.number,
                n.at.ratio(),
                n.length.ratio(),
                n.key,
                n.velocity,
                n.release,
                n.tuning,
                n.press_order,
                n.release_order,
            )
                .hash(state);
        }
    }
}

#[derive(Default)]
struct Count {
    copies: usize,
    notes: usize,
}

impl Count {
    fn fits(&mut self, notes: usize) -> bool {
        if self.copies == COPIES || notes > NOTES - self.notes {
            return false;
        }
        self.copies += 1;
        self.notes += notes;
        true
    }
}

pub(super) fn pack(clips: &mut [WrittenClip<'_>]) -> bool {
    let mut seen = HashMap::new();
    let mut count = Count::default();
    for clip in clips {
        let Cow::Borrowed(notes) = clip.notes.list else {
            continue;
        };
        if !plain(notes) || matches!(clip.id, Id::NOBODY | Id::MASTER) {
            continue;
        }
        let room = seen.len() < COPIES;
        match seen.entry(Bar(notes)) {
            Entry::Vacant(key) => {
                if room {
                    key.insert(clip.id);
                }
            }
            Entry::Occupied(key) if count.fits(notes.len()) => {
                clip.notes.from = Some(*key.get());
            }
            Entry::Occupied(_) => {}
        }
    }
    count.copies != 0
}

pub(super) fn expand(written: &mut Written<'_>, mends: &mut Mends) -> Result<(), OpenError> {
    let clips = &mut written.clips;
    if !clips.iter().any(|c| c.notes.from.is_some()) {
        return Ok(());
    }
    let invalid = || OpenError::Broken("A copy of the notes cannot be read.".into());
    let named = written.needs.as_ref().and_then(|n| n.as_array());
    if !named.is_some_and(|a| a.iter().any(|n| n == NOTE_COPIES)) {
        // A string in an ordinary song is still a damaged note list.
        // Salvage the clip, never follow the id. The strict checkpoint
        // reader refuses anything that needed this repair.
        for (i, clip) in clips.iter_mut().enumerate() {
            if clip.notes.from.take().is_some() {
                let name = if clip.name.is_empty() {
                    format!("clip {}", i + 1)
                } else {
                    clip.name.to_string()
                };
                mends.add(format!("notes in {name} that can't be read"));
            }
        }
        return Ok(());
    }
    // Index only named sources. An unrelated large song with just one
    // copy should not need a second index of the entire song.
    let mut places = HashMap::new();
    for (i, id) in clips.iter().filter_map(|c| c.notes.from).enumerate() {
        if i >= COPIES || matches!(id, Id::NOBODY | Id::MASTER) {
            return Err(invalid());
        }
        places.insert(id, None);
    }
    for (i, clip) in clips.iter().enumerate() {
        if let Some(index) = places.get_mut(&clip.id)
            && index.replace(i).is_some()
        {
            return Err(invalid());
        }
    }
    let mut count = Count::default();
    let mut copies = Vec::new();
    for (to, clip) in clips.iter().enumerate() {
        if let Some(id) = clip.notes.from {
            let from = places.get(&id).copied().flatten().ok_or_else(invalid)?;
            let source = &clips[from].notes;
            if source.from.is_some() || !plain(&source.list) || !count.fits(source.list.len()) {
                return Err(invalid());
            }
            copies.push((to, from));
        }
    }
    for (to, from) in copies {
        let notes = clips[from].notes.list.clone();
        clips[to].notes = Notes {
            list: notes,
            from: None,
        };
    }
    Ok(())
}

#[cfg(test)]
mod checks;
