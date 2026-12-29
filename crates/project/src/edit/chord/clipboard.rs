//! Complete notes, held in the window even after the originals go away.

use super::{Chord, Expansion, Hit, RANGE, Selection, Source};
use crate::{Edit, Id, Note, Project};
use std::collections::{HashMap, HashSet};
use timing::Quarters;

/// Note starts relative to the first selected start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteClipboard {
    hits: Vec<Hit>,
    sources: Vec<Id>,
}

impl NoteClipboard {
    /// The distinct clip IDs in order of selection.
    #[must_use]
    pub fn sources(&self) -> &[Id] {
        &self.sources
    }

    /// The notes in selection order, including their original source IDs.
    #[must_use]
    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    fn copy(selected: &[Hit]) -> Result<Self, &'static str> {
        let first = selected
            .iter()
            .map(|h| h.note.at)
            .min()
            .ok_or("Select notes first")?;
        let mut hits = selected.to_vec();
        let mut seen = HashSet::new();
        let mut sources = vec![];
        for hit in &mut hits {
            hit.note.at = hit.note.at.minus(first).map_err(|_| RANGE)?;
            if seen.insert(hit.clip) {
                sources.push(hit.clip);
            }
        }
        Ok(Self { hits, sources })
    }
}

impl Project {
    /// Take a snapshot without changing any source.
    ///
    /// # Errors
    /// The selection is stale or its exact offsets do not fit.
    pub fn copy_notes(&self, selected: &[Hit]) -> Result<NoteClipboard, &'static str> {
        self.note_sources(selected)?;
        NoteClipboard::copy(selected)
    }

    /// Prepare the clipboard and the deletion together.
    ///
    /// # Errors
    /// The selection is stale or its exact offsets do not fit.
    pub fn cut_notes(&self, selected: &[Hit]) -> Result<(NoteClipboard, Edit), &'static str> {
        let preview = self.selection(selected, Chord::Delete)?;
        Ok((
            NoteClipboard::copy(selected)?,
            self.finish_chord(preview, "Cut notes"),
        ))
    }

    /// A single source pastes into the active clip. Several keep their identities.
    ///
    /// # Errors
    /// Some destination is missing or the new notes cannot be written exactly.
    pub fn paste_notes(
        &self,
        copied: &NoteClipboard,
        active: Id,
        at: Quarters,
    ) -> Result<Edit, &'static str> {
        if at < Quarters::ZERO {
            return Err("Choose a start inside the clip");
        }
        let mut pending = HashMap::<Id, Vec<usize>>::new();
        let mut after = copied.hits.clone();
        for (i, h) in after.iter_mut().enumerate() {
            if copied.sources.len() == 1 {
                h.clip = active;
            }
            h.note.at = at.plus(h.note.at).map_err(|_| RANGE)?;
            pending.entry(h.clip).or_default().push(i);
        }
        let mut sources = Vec::with_capacity(pending.len());
        let mut bar = None;
        let mut budget = Expansion::default();
        for (index, clip) in self.clips.iter().enumerate() {
            let Some(hits) = pending.remove(&clip.id) else {
                continue;
            };
            // Pasting back onto identical notes must not even reorder them.
            let place = |note: &Note| (note.key, note.at.ratio());
            if let Some(mut same) = Source::find(index, clip, hits.clone(), &after, place) {
                for &(there, hit) in &same.originals {
                    after[hit].note.number = clip.notes[there].number;
                }
                // Still check this destination at commit, together with all
                // the others, but leave its notes in place.
                same.hits.clear();
                sources.push(same);
                continue;
            }
            let mut last = Quarters::ZERO;
            for &i in &hits {
                let n = &after[i].note;
                last = last.max(n.at.plus(n.length).map_err(|_| RANGE)?);
            }
            let mut source = Source {
                index,
                hits,
                last,
                length: clip.length,
                originals: vec![],
                sounds: None,
                changes: vec![],
            };
            if last > clip.length {
                let size = *bar.get_or_insert_with(|| self.bar_at(Quarters::ZERO));
                source
                    .grow(clip, Quarters::ZERO, size, &mut budget)
                    .map_err(|_| RANGE)?;
            }
            source.make_room(clip, &after, true).map_err(|_| RANGE)?;
            source.number_new(clip, &mut after).map_err(|_| RANGE)?;
            sources.push(source);
        }
        if !pending.is_empty() {
            return Err("Restore the missing clips or copy again");
        }
        let preview = Selection {
            sources,
            after,
            bar,
            in_place: false,
        };
        Ok(self.finish_chord(preview, "Paste notes"))
    }
}
