//! A note already played belongs to the take. Retain a shared version
//! of the source only when an edit would change its draw or its notes.
//! Each track can have a different frontier because of compensation.

use std::{collections::HashMap, sync::Arc};

use timing::{Occurrence, OutOfRange, Quarters, Route};

use crate::{
    Clip, ClipId, Placement,
    cycle::turns,
    segment::{MOST, Segment},
};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Earlier {
    pub(super) until: Occurrence,
    pub(super) clip: Clip,
    placed: Option<Placement>,
}

impl Earlier {
    /// A launched clip already counts from its committed beat. For an
    /// Arrangement placement find the old turn at this entrance, even
    /// when a loop or a launch cut off the beginning of the placement.
    pub(super) fn segment<'a>(
        &'a self,
        part: Segment<'a>,
        route: &Route,
    ) -> Result<Segment<'a>, OutOfRange> {
        let mut old = Segment {
            clip: &self.clip,
            ..part
        };
        if let Some(p) = self.placed
            && self.clip.has_chance()
        {
            let elapsed = route.place(part.from)?.minus(p.at)?;
            let phase = p.offset.plus(elapsed)?;
            old.rolls = p.rolls.after(turns(phase, self.clip.length())?)?;
            old.offset = Clip::wrap(phase, self.clip.length())?;
        }
        Ok(old)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    clip: Source,
    /// None is a launch.
    at: Option<(i128, i128)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Source {
    Name(u64),
    Index(ClipId),
}

fn source(id: ClipId, clip: &Clip) -> Source {
    clip.origin().map_or(Source::Index(id), Source::Name)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Versions {
    changes: HashMap<Key, Arc<Vec<Earlier>>>,
    count: usize,
}

impl Versions {
    pub(super) fn record(
        &mut self,
        id: ClipId,
        before: &Clip,
        until: Occurrence,
        placed: Option<Placement>,
    ) -> Result<(), OutOfRange> {
        let key = Key {
            clip: source(id, before),
            at: placed.map(|p| p.at.ratio()),
        };
        let list = self.changes.entry(key).or_default();
        // A source can be launched more than once. Two edits can
        // also reach the same boundary without playing in between.
        if list.last().is_some_and(|past| past.until >= until) {
            return Ok(());
        }
        if self.count >= MOST {
            return Err(OutOfRange);
        }
        self.count = self.count.saturating_add(1);
        Arc::make_mut(list).push(Earlier {
            until,
            clip: before.clone(),
            placed,
        });
        Ok(())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub(super) fn edits(&self, id: ClipId, clip: &Clip, at: Option<Quarters>) -> &[Earlier] {
        self.changes
            .get(&Key {
                clip: source(id, clip),
                at: at.map(Quarters::ratio),
            })
            .map_or(&[], |list| list.as_slice())
    }
}
