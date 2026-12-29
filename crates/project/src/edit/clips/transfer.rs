//! Move music between the two views without launching anything.

mod copies;

pub(super) use copies::{Copies, Destination};

use std::collections::{BTreeMap, HashSet};

use timing::Quarters;

use crate::{Clip, Edit, Id, List, Placement, Project, Row, Slot};

type Placed = (usize, Placement);
const STALE: &str = "Select the clips again";
const EMPTY: &str = "Choose a scene or slot with clips";
const RANGE: &str = "Try a shorter selection";

/// A new row and any new clips it needs. Both lists share the original clips.
#[derive(Clone, Debug, PartialEq)]
pub struct MakeScene {
    row: Row,
    index: usize,
    tracks: Vec<Id>,
    selected: Vec<Placed>,
    before: List<Clip>,
    clips: List<Clip>,
}

impl MakeScene {
    /// The identity of the new scene.
    #[must_use]
    pub const fn id(&self) -> Id {
        self.row.id
    }

    /// How many new clips were needed beyond the ones the row could reuse.
    #[must_use]
    pub fn copies(&self) -> usize {
        self.clips.len() - self.before.len()
    }
}

/// The complete set of new placements. The source is checked again on commit.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrange {
    from: Origin,
    after: Vec<Placed>,
    sources: Vec<(Id, Id, Quarters)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Origin {
    Paste,
    Duplicate(Vec<Placed>),
    Row(FromRow),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct FromRow {
    index: usize,
    id: Id,
    track: Option<usize>,
}

impl Arrange {
    /// The clips to select after the edit, in the order they were offered.
    #[must_use]
    pub fn after(&self) -> &[Placed] {
        &self.after
    }

    pub(super) fn duplicated(&self, project: &Project) -> Option<&[Placed]> {
        let Origin::Duplicate(selected) = &self.from else {
            return None;
        };
        self.after
            .iter()
            .map(|&p| project.source_ids(p))
            .eq(self.sources.iter().copied().map(Some))
            .then_some(selected)
    }

    pub(in crate::edit) const fn name(&self) -> &'static str {
        match self.from {
            Origin::Paste => "Paste clips",
            Origin::Duplicate(_) => "Duplicate clips",
            Origin::Row(FromRow { track: Some(_), .. }) => "Arrange clip",
            Origin::Row(_) => "Arrange scene",
        }
    }
}

impl FromRow {
    fn clips(self, project: &Project) -> Option<impl Iterator<Item = (usize, u32)> + '_> {
        let row = project.scenes.get(self.index)?;
        if row.id != self.id {
            return None;
        }
        let slots = row.slots.iter().copied().enumerate();
        Some(slots.filter_map(move |(track, slot)| match slot {
            Slot::Clip(clip) if self.track.is_none_or(|one| one == track) => Some((track, clip)),
            _ => None,
        }))
    }
}

impl Project {
    pub(super) fn selection_span(
        &self,
        selected: &[Placed],
    ) -> Result<(Quarters, Quarters), &'static str> {
        let mut first = selected.first().ok_or("Select clips first")?.1.at;
        let mut last = first;
        if !self.still_selected(selected) {
            return Err(STALE);
        }
        for &(track, p) in selected {
            first = first.min(p.at);
            last = last.max(self.through(track, p).map_err(|_| RANGE)?);
        }
        Ok((first, last.minus(first).map_err(|_| RANGE)?))
    }

    /// Copy a selection to a new scene. One complete turn uses the original
    /// clip. Other selections need a clip with the rests and offsets written in.
    ///
    /// # Errors
    /// The selection has changed, is too short or would take too much work.
    pub fn make_scene(&self, selected: &[Placed]) -> Result<Edit, &'static str> {
        let (first, length) = self.selection_span(selected)?;
        let mut lines = BTreeMap::<usize, Vec<Placement>>::new();
        for &(track, p) in selected {
            lines.entry(track).or_default().push(p);
        }
        if !model::Clip::long_enough(length) {
            return Err("Select at least a 256th note");
        }
        let mut row = Row {
            name: format!("Scene {}", self.scenes.len() + 1),
            slots: vec![Slot::Empty; self.tracks.len()],
            ..Row::default()
        };
        let mut clips = self.clips.clone();
        let mut copies = Copies::default();
        for (track, mut placed) in lines {
            placed.sort_unstable_by_key(|p| p.at);
            let line = self.arrangement(&placed);
            let clip = copies.clip(
                self,
                &line,
                first,
                length,
                &mut clips,
                Destination::Launcher,
            )?;
            row.slots[track] = Slot::Clip(clip);
        }
        Ok(Edit::MakeScene(MakeScene {
            row,
            index: self.scenes.len(),
            tracks: self.tracks.iter().map(|t| t.id).collect(),
            selected: selected.to_vec(),
            before: self.clips.clone(),
            clips,
        }))
    }

    pub(in crate::edit) fn append_scene(&mut self, edit: &MakeScene) {
        if self.scenes.len() == edit.index
            && self.clips.are_still(&edit.before)
            && self
                .tracks
                .iter()
                .map(|t| t.id)
                .eq(edit.tracks.iter().copied())
            && self.still_selected(&edit.selected)
        {
            self.clips.clone_from(&edit.clips);
            self.scenes.push(edit.row.clone());
        }
    }

    /// Start one slot or all the clips in a scene together on the Arrangement.
    /// A scene lasts one turn of its longest clip. Shorter clips repeat.
    ///
    /// # Errors
    /// There are no clips to arrange or some placement cannot be made exactly.
    pub fn arrange(
        &self,
        row: usize,
        track: Option<usize>,
        at: Quarters,
    ) -> Result<Edit, &'static str> {
        let from = FromRow {
            index: row,
            id: self.scenes.get(row).ok_or(EMPTY)?.id,
            track,
        };
        let mut add = vec![];
        let mut longest = Quarters::ZERO;
        for (track, clip) in from.clips(self).ok_or(EMPTY)? {
            let length = self.clips.get(clip as usize).ok_or(STALE)?.length;
            longest = longest.max(length);
            add.push((
                track,
                Placement {
                    clip,
                    at,
                    length,
                    ..Placement::default()
                },
            ));
        }
        if add.is_empty() {
            return Err(EMPTY);
        }
        for (_, p) in &mut add {
            p.length = longest;
        }
        self.transfer(add, Origin::Row(from))
    }

    /// Paste new copies with fresh identities. They can cover old placements,
    /// but never each other.
    ///
    /// # Errors
    /// Nothing is being pasted or some placement cannot be made exactly.
    pub fn paste(&self, mut add: Vec<Placed>) -> Result<Edit, &'static str> {
        if add.is_empty() {
            return Err("Copy clips first");
        }
        self.reroll_copies(&mut add);
        self.transfer(add, Origin::Paste)
    }

    /// Repeat the entire selected span immediately after itself.
    ///
    /// # Errors
    /// Some source is missing or a destination cannot be made exactly.
    pub fn duplicate(&self, selected: &[Placed]) -> Result<Edit, &'static str> {
        let (_, length) = self.selection_span(selected)?;
        let mut add = Vec::with_capacity(selected.len());
        for &(track, p) in selected {
            let at = p.at.plus(length).map_err(|_| RANGE)?;
            add.push((track, Placement { at, ..p }));
        }
        self.reroll_copies(&mut add);
        self.transfer(add, Origin::Duplicate(selected.to_vec()))
    }

    /// New identities, but one new seed for the related pieces of
    /// each split. Copying the right half alone also gives it a seed.
    fn reroll_copies(&self, add: &mut [Placed]) {
        let mut families = BTreeMap::new();
        for (_, piece) in add {
            let id = Id::new();
            if piece.rolls.is_some() || self.has_chance(piece.clip) {
                let old = piece.draws();
                let seed = *families.entry(old.seed).or_insert(id);
                piece.rolls = (piece.continues || seed != id || old.turn != 0)
                    .then_some(crate::Rolls { seed, ..old });
            }
            piece.id = id;
        }
    }

    pub(super) fn put_back(&self, add: Vec<Placed>) -> Result<Edit, &'static str> {
        if add.is_empty() {
            return Err("Cut clips first");
        }
        let cut: HashSet<_> = add.iter().map(|(_, p)| p.id).collect();
        // Undo may already have brought the original back.
        if self
            .tracks
            .iter()
            .flat_map(|t| &t.placements)
            .any(|p| cut.contains(&p.id))
        {
            return self.paste(add);
        }
        self.transfer(add, Origin::Paste)
    }

    fn transfer(&self, after: Vec<Placed>, from: Origin) -> Result<Edit, &'static str> {
        let mut ordered: Vec<_> = after.iter().collect();
        ordered.sort_unstable_by_key(|(track, p)| (*track, p.at));
        let mut last = None;
        for &(track, p) in ordered {
            if last.is_some_and(|(on, end)| on == track && end > p.at) {
                return Err("Keep the new clips apart");
            }
            let end = self
                .through(track, p)
                .map_err(|_| "Choose a place that fits")?;
            last = Some((track, end));
        }
        let sources = after.iter().map(|&p| self.source_ids(p).ok_or(STALE));
        let sources = sources.collect::<Result<_, _>>()?;
        // Every surviving piece of a covered clip must fit too. Use the
        // same checks as the real edit on shared tracks.
        let mut trial = Self {
            tracks: self.tracks.clone(),
            clips: self.clips.clone(),
            ..Self::default()
        };
        if !trial.replace_selected(&[], &after) {
            return Err("Choose another place for the clips");
        }
        Ok(Edit::Arrange(Arrange {
            from,
            after,
            sources,
        }))
    }

    pub(in crate::edit) fn put_group(&mut self, edit: &Arrange) {
        match &edit.from {
            Origin::Row(from) => {
                let Some(clips) = from.clips(self) else {
                    return;
                };
                if !clips.eq(edit.after.iter().map(|(track, p)| (*track, p.clip))) {
                    return;
                }
            }
            Origin::Duplicate(selected) if !self.still_selected(selected) => return,
            Origin::Duplicate(_) | Origin::Paste => {}
        }
        let sources = edit.after.iter().map(|&p| self.source_ids(p));
        if sources.eq(edit.sources.iter().copied().map(Some)) {
            self.replace_selected(&[], &edit.after);
        }
    }
}
