//! Each player remembers the cuts it can still read. A change of
//! window can reach the scheduler before its new reader is on stage.

use std::{collections::HashMap, sync::Arc};

use crate::{Clip, Cut, Song};

/// The file readings that an engine can still use during edits.
/// Keep one of these per engine on the scheduling side.
#[derive(Default, Clone, Debug)]
pub struct PreparedCuts {
    by_clip: HashMap<u64, Option<Arc<[Cut]>>>,
    // Only choices that this very player has been asked to read
    // differently. One per track and original slot, never per turn.
    selected: HashMap<(u64, u64, usize), Box<Cut>>,
}

impl PreparedCuts {
    /// Keep just the shared source lists, with no audio or notes.
    #[must_use]
    pub fn of(song: &Song) -> Self {
        let mut prepared = Self::default();
        for clip in song.clips() {
            if let Some(id) = clip.origin()
                && !clip.cuts().is_empty()
            {
                // A hand-built song may give two clips the same id.
                // Do not guess which one it meant.
                prepared
                    .by_clip
                    .entry(id)
                    .and_modify(|v| *v = None)
                    .or_insert_with(|| Some(clip.shared_cuts()));
            }
        }
        prepared
    }
}

/// A track can use an edit immediately if it knows the new reading.
pub(crate) struct Readings<'a> {
    pub prepared: &'a mut PreparedCuts,
    pub track: u64,
    pub knows: &'a dyn Fn(&Cut) -> bool,
}

impl Readings<'_> {
    pub(crate) fn earlier(&mut self, clip: &Clip, index: usize, new: &Cut) -> Option<&Cut> {
        let id = clip.origin()?;
        let list = self.prepared.by_clip.get(&id)?.as_ref()?;
        let initial = list.get(index)?;
        if initial.sound != new.sound || initial.at != new.at || initial.length != new.length {
            return None;
        }
        let key = (self.track, id, index);
        let selected = &mut self.prepared.selected;
        let old = selected.get(&key).map_or(initial, AsRef::as_ref);
        if std::ptr::eq(old, new) || old == new {
            return None;
        }
        if (self.knows)(new) {
            if initial == new {
                selected.remove(&key);
            } else {
                selected.insert(key, Box::new(new.clone()));
            }
            return None;
        }
        let fallback = selected.get(&key).map_or(initial, AsRef::as_ref);
        (self.knows)(fallback).then_some(fallback)
    }
}
