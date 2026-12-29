//! Keep the right edges of a group of clips where they are.

use timing::Quarters;

use crate::{Edit, Id, Placement, Project};

/// Change how a selection on the Arrangement plays its clips.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phrase {
    /// Divide only the placements with this beat strictly inside.
    Split { at: Quarters },
    /// Trim the left edges of all placements that cross the same instant.
    TrimTo { at: Quarters },
    /// Move each start by this much, leaving at least a step where possible.
    Trim { by: Quarters, step: Quarters },
    /// A positive amount plays a later part of the clip at the same beat.
    Slip { by: Quarters },
    /// A fresh draw for each placement, including joined pieces.
    RollAgain,
}

/// A preview that can be applied as one edit. A split keeps the same new
/// identities between the preview, the edit and a later redo.
#[derive(Clone, Debug, PartialEq)]
pub struct Replacement {
    change: Phrase,
    before: Vec<(usize, Placement)>,
    after: Vec<(usize, Placement)>,
    // What the track and clip numbers meant when the preview was made.
    sources: Vec<(Id, Id, Quarters)>,
}

impl Replacement {
    /// The whole selection after the edit, including clips that were not cut.
    #[must_use]
    pub fn after(&self) -> &[(usize, Placement)] {
        &self.after
    }

    /// A reroll can include unselected pieces of a split.
    #[must_use]
    pub const fn keeps_selection(&self) -> bool {
        matches!(self.change, Phrase::RollAgain)
    }

    pub(in crate::edit) const fn name(&self) -> &'static str {
        match self.change {
            Phrase::RollAgain => "Roll again",
            Phrase::Split { .. } => "Split clips",
            Phrase::Trim { .. } | Phrase::TrimTo { .. } => "Trim clips",
            Phrase::Slip { .. } => "Slip clips",
        }
    }
}

impl Phrase {
    fn limited(self, placed: &[(usize, Placement)]) -> Option<Self> {
        let Self::Trim { mut by, step } = self else {
            return Some(self);
        };
        if step <= Quarters::ZERO {
            return None;
        }
        if by < Quarters::ZERO {
            // Extending over an unselected clip can cut it. Every selected
            // clip keeps its end, so its next neighbor must stop there.
            let mut ordered: Vec<_> = placed.iter().collect();
            ordered.sort_unstable_by_key(|(track, p)| (*track, p.at));
            let mut last = None;
            for &(track, p) in ordered {
                let edge = match last {
                    Some((on, end)) if on == track => end,
                    _ => Quarters::ZERO,
                };
                by = by.max(edge.minus(p.at).ok()?);
                last = Some((track, p.at.plus(p.length).ok()?));
            }
        } else {
            let shortest = placed.iter().map(|(_, p)| p.length).min()?;
            by = by.min(shortest.minus(step.min(shortest)).ok()?);
        }
        Some(Self::Trim { by, step })
    }
}

impl Project {
    /// Plan one change to all the placements. Nothing is offered for a stale
    /// selection, an inexact result or a gesture that changes nothing.
    #[must_use]
    pub fn phrase(&self, placed: &[(usize, Placement)], change: Phrase) -> Option<Edit> {
        let change = change.limited(placed)?;
        if !self.still_selected(placed) {
            return None;
        }
        if change == Phrase::RollAgain {
            return self.roll_again(placed);
        }
        let mut after = Vec::with_capacity(placed.len());
        let mut sources = Vec::with_capacity(placed.len());
        for &(track, p) in placed {
            let source = self.source_ids((track, p))?;
            sources.push(source);
            let end = self.through(track, p).ok()?;
            let shift = |by, id| self.shifted(p, by, source.2, id).ok();
            let new = match change {
                Phrase::Split { at } if p.at < at && at < end => {
                    let length = at.minus(p.at).ok()?;
                    after.push((track, Placement { length, ..p }));
                    Placement {
                        at,
                        length: end.minus(at).ok()?,
                        continues: true,
                        ..shift(length, Id::new())?
                    }
                }
                Phrase::TrimTo { at } if p.at < at && at < end => Placement {
                    at,
                    length: end.minus(at).ok()?,
                    ..shift(at.minus(p.at).ok()?, p.id)?
                },
                Phrase::Split { .. } | Phrase::TrimTo { .. } | Phrase::RollAgain => p,
                Phrase::Trim { by, .. } => Placement {
                    at: p.at.plus(by).ok()?,
                    length: p.length.minus(by).ok()?,
                    ..shift(by, p.id)?
                },
                Phrase::Slip { by } => shift(by, p.id)?,
            };
            after.push((track, new));
        }
        if after == placed {
            return None;
        }
        if matches!(change, Phrase::Trim { by, .. } if by < Quarters::ZERO) {
            self.check_left(&after).ok()?;
        }
        for &(track, p) in &after {
            self.through(track, p).ok()?;
        }
        Some(Edit::Phrase(Replacement {
            change,
            before: placed.to_vec(),
            after,
            sources,
        }))
    }

    pub(in crate::edit) fn replace_phrase(&mut self, edit: &Replacement) {
        let sources = edit.before.iter().map(|&p| self.source_ids(p));
        if self.still_selected(&edit.before) && sources.eq(edit.sources.iter().copied().map(Some)) {
            self.replace_selected(&edit.before, &edit.after);
        }
    }
}

impl Project {
    /// A certain or silent note can never change its mind.
    #[must_use]
    pub fn can_roll(&self, p: &Placement) -> bool {
        self.clips
            .get(p.clip as usize)
            .is_some_and(|c| c.notes.iter().any(|n| (1..1000).contains(&n.chance)))
    }

    fn roll_again(&self, selected: &[(usize, Placement)]) -> Option<Edit> {
        use std::collections::{HashMap, HashSet};
        let ids: HashSet<_> = selected.iter().map(|(_, p)| p.id).collect();
        let tracks: HashSet<_> = selected.iter().map(|(track, _)| *track).collect();
        let mut seeds = HashMap::new();
        let (mut before, mut after, mut sources) = (vec![], vec![], vec![]);
        for (track, contents) in self
            .tracks
            .iter()
            .enumerate()
            .filter(|(t, _)| tracks.contains(t))
        {
            let line = Placement::in_time(&contents.placements);
            for (pieces, turn) in self.runs(&line) {
                let start = pieces.first()?;
                if !pieces.iter().any(|p| ids.contains(&p.id)) || !self.can_roll(start) {
                    continue;
                }
                let seed = *seeds.entry(turn.rolls.seed).or_insert_with(Id::new);
                for &piece in pieces {
                    let source = self.source_ids((track, piece))?;
                    let phase = turn.offset.plus(piece.at.minus(turn.at).ok()?).ok()?;
                    let count = phase.whole_steps(source.2).ok()?;
                    let rolls = crate::Rolls {
                        seed,
                        turn: turn.rolls.turn.checked_add(count)?,
                    };
                    sources.push(source);
                    before.push((track, piece));
                    after.push((
                        track,
                        Placement {
                            rolls: Some(rolls),
                            ..piece
                        },
                    ));
                }
            }
        }
        if before.is_empty() {
            return None;
        }
        Some(Edit::Phrase(Replacement {
            change: Phrase::RollAgain,
            before,
            after,
            sources,
        }))
    }
}
