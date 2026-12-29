//! Draws follow the notes in one source. A new group uses the smallest
//! selected note number, independent of the order of selection.

use std::{collections::HashMap, num::NonZeroU32};

use super::{Hit, Note, Source};

impl Source {
    pub(super) fn group(&self, after: &mut [Hit], together: bool) {
        if together && self.hits.len() < 2 {
            return;
        }
        let shared = if together {
            self.hits
                .iter()
                .map(|&i| after[i].note.number)
                .min()
                .and_then(NonZeroU32::new)
        } else {
            None
        };
        for &i in &self.hits {
            after[i].note.rolls_as = shared;
            after[i].note.forget_roll();
        }
    }

    /// When the owner of a shared draw leaves, the others still play
    /// together. Give them a number of their own before freeing that one.
    pub(super) fn leave_groups(&self, notes: &mut [Note], after: &[Hit]) {
        if self
            .originals
            .iter()
            .all(|&(index, hit)| notes[index].rolls_as == after[hit].note.rolls_as)
        {
            return;
        }
        let mut freed: HashMap<_, _> = self
            .originals
            .iter()
            .filter_map(|&(_, hit)| after[hit].note.draw_number().map(|id| (id, None)))
            .collect();
        let mut selected = self.originals.iter().map(|&(index, _)| index).peekable();
        for (index, n) in notes.iter_mut().enumerate() {
            if selected.next_if_eq(&index).is_some() {
                continue;
            }
            if let Some(new) = n.rolls_as.and_then(|group| freed.get_mut(&group)) {
                *new = new.or_else(|| NonZeroU32::new(n.number));
                n.rolls_as = *new;
            }
        }
    }
}
