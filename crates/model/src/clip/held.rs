//! Notes that can still be sounding across a group of starts.
//! Keep their original order, including ties on a chord.

use std::sync::Arc;

use super::{Note, Quarters};

const GROUP: usize = 64;

/// Only the isolated notes need indices. The final chord, and often
/// more, can be read as one slice starting at `first`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Edge {
    /// End of this group's isolated indices in the shared list.
    through: usize,
    /// First note of the contiguous suffix in the original clip.
    first: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Held {
    edges: Box<[Edge]>,
    indices: Box<[usize]>,
}

impl Held {
    pub(super) fn prepare(notes: &[Note], longest: Quarters, pitches: u128) -> Option<Arc<Self>> {
        // If the longest note spans no whole group, the usual time
        // search looks back fewer than two groups already.
        let (groups, _) = notes.as_chunks::<GROUP>();
        if groups.len() < 2
            || groups.iter().all(|group| {
                group[0]
                    .at
                    .plus(longest)
                    .is_ok_and(|end| end < group[GROUP - 1].at)
            })
        {
            return None;
        }
        Some(Arc::new(Self::index(notes, groups, pitches)))
    }

    fn index(notes: &[Note], groups: &[[Note; GROUP]], pitches: u128) -> Self {
        let mut edges = Vec::with_capacity(groups.len().saturating_add(1));
        edges.push(Edge::default());
        let mut indices = vec![];
        let mut down: Vec<(usize, Quarters)> = vec![];
        for (base, group) in (0..notes.len()).step_by(GROUP).zip(groups) {
            let at = group[GROUP - 1].at;
            let mut seen = 0_u128;
            down.retain(|&(index, end)| {
                if end > at {
                    seen |= 1 << notes[index].key;
                    return true;
                }
                false
            });
            // On each key only its last start in this group can still
            // be down. Find those backwards, then restore their order.
            let older = down.len();
            for (i, note) in group.iter().enumerate().rev() {
                let key = 1_u128 << note.key;
                if seen & key != 0 {
                    continue;
                }
                seen |= key;
                let end = note.end().expect("every note was checked");
                if end > at {
                    down.push((base.saturating_add(i), end));
                }
                if seen == pitches {
                    break;
                }
            }
            down[older..].reverse();
            // Notes on one key never overlap. At most 128 survive.
            let mut first = base.saturating_add(GROUP);
            let mut separate = down.len();
            for (i, &(index, _)) in down.iter().enumerate().rev() {
                if index.saturating_add(1) != first {
                    break;
                }
                first = index;
                separate = i;
            }
            indices.extend(down[..separate].iter().map(|&(index, _)| index));
            edges.push(Edge {
                through: indices.len(),
                first,
            });
        }
        Self {
            edges: edges.into(),
            indices: indices.into(),
        }
    }

    /// All possible holds before the given number of starts. Follow
    /// these indices in order, then read straight on from `first`.
    pub(super) fn before(&self, starts: usize) -> (&[usize], usize) {
        let group = starts / GROUP;
        let prior = self.edges[group.saturating_sub(1)];
        let edge = self.edges[group];
        (&self.indices[prior.through..edge.through], edge.first)
    }
}
