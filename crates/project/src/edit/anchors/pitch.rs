//! A saved decision travels with copies. Start a new search only
//! when first keeping pitch or adding a different microphone.

use std::{collections::BTreeSet, sync::Arc};

use super::{AnchorDraft, BeatMap, Id, Side};
use crate::Stretch;

const WAIT: &str = "Wait for Keep pitch to finish reading the recordings";

#[derive(Debug)]
pub(super) struct Pitch {
    cents: Option<i16>,
    ready: Option<(BTreeSet<Id>, Arc<Stretch>)>,
}

impl Pitch {
    pub(super) fn new(map: &BeatMap) -> Self {
        Self {
            cents: map.stretch.as_ref().map(|s| s.cents),
            ready: None,
        }
    }
}

impl AnchorDraft {
    /// Reject analysis of a draft from before a replacement or relink.
    #[must_use]
    pub fn same_originals(&self, project: &crate::Project) -> bool {
        self.before.files == project.sounds
    }

    /// None lets the pitch follow the speed.
    #[must_use]
    pub const fn tuning(&self) -> Option<i16> {
        self.pitch.cents
    }

    /// Change just the tuning. Keep any search in progress.
    ///
    /// # Errors
    /// The tuning is more than one octave from the original or
    /// the microphones need different extents for the same analysis.
    pub fn keep_pitch(&mut self, cents: Option<i16>) -> Result<(), &'static str> {
        if cents.is_some_and(|c| c.unsigned_abs() > 1200) {
            return Err("Tune between −1,200 and 1,200 cents");
        }
        if cents.is_some() && self.tuning().is_none() {
            let files = self.group();
            if files.len() > 1
                && self
                    .before
                    .files
                    .iter()
                    .any(|f| files.contains(&f.id) && f.frames != self.file().frames)
            {
                return Err("Keep pitch needs recordings of the same length");
            }
        }
        self.pitch.cents = cents;
        Ok(())
    }

    fn microphones(&self, sides: &[Side]) -> BTreeSet<Id> {
        sides
            .iter()
            .filter_map(|s| Some(s.read(&self.before.clips)?.sound))
            .collect()
    }

    /// A worker reads these originals together. None means there
    /// is no outstanding search. Making a saved map independent
    /// preserves even the decisions made with other microphones.
    #[must_use]
    pub fn pitch_originals(&self) -> Option<BTreeSet<Id>> {
        self.tuning()?;
        if self.map.stretch.is_some() && (self.independent.is_some() || self.linked.is_empty()) {
            return None;
        }
        let ids = self.group();
        if self.guide(&ids).is_some() {
            return None;
        }
        Some(ids)
    }

    pub(super) fn group(&self) -> BTreeSet<Id> {
        if self.independent.is_some() {
            self.microphones(&self.single)
        } else {
            let mut ids = self.microphones(&self.shared);
            ids.extend(self.microphones(&self.linked));
            ids
        }
    }

    fn guide(&self, ids: &BTreeSet<Id>) -> Option<&Arc<Stretch>> {
        if let Some(saved) = &self.map.stretch
            && (self.independent.is_some()
                || self.linked.is_empty()
                || ids.is_subset(&self.microphones(&self.shared)))
        {
            return Some(saved);
        }
        let (analysed, guide) = self.pitch.ready.as_ref()?;
        (ids == analysed).then_some(guide)
    }

    /// Supply a search for exactly these recordings. Apply checks
    /// the snapshot again in case the song changed under the draft.
    ///
    /// # Errors
    /// The selection changed or the recording intervals do not fit.
    pub fn periods(
        &mut self,
        ids: BTreeSet<Id>,
        forward: Vec<[u32; 2]>,
        reverse: Vec<[u32; 2]>,
    ) -> Result<(), &'static str> {
        if self.pitch_originals().as_ref() != Some(&ids) {
            return Err("The recordings for Keep pitch changed");
        }
        let mut guide = Stretch::periods(self.file().frames, forward, reverse);
        if let Some(saved) = &self.map.stretch {
            guide.unknown.clone_from(&saved.unknown);
        }
        guide
            .prepare(self.initial.clone())
            .ok_or("The attacks do not fit the recording")?;
        self.pitch.ready = Some((ids, Arc::new(guide)));
        Ok(())
    }

    pub(super) fn stretch(&self) -> Result<Option<Arc<Stretch>>, &'static str> {
        let Some(cents) = self.tuning() else {
            return Ok(None);
        };
        let mut guide = self.guide(&self.group()).ok_or(WAIT)?.clone();
        if guide.cents != cents {
            Arc::make_mut(&mut guide).cents = cents;
        }
        Ok(Some(guide))
    }
}
