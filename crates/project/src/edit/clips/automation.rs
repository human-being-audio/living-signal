//! A clip carries the half-open interval of each lane on its own track.

use std::collections::{HashMap, HashSet};

use timing::Quarters;

use crate::{
    Address, Beside, Clip, Control, Edit, Id, List, Placement, Project, Step, Track,
    edit::expansion::Expansion,
    lane::interval::{Replacement, splice_from},
};

type Placed = (usize, Placement);
type Spans = HashMap<Id, Vec<Replacement>>;

const STALE: &str = "Select the clips again";
const MISSING: &str = "A copied clip or control has changed. Copy the clips again";
const ACROSS: &str = "Keep automation on its track or turn off Automation follows clips";
const LIMIT: &str = "Select fewer clips or automation points";
const RANGE: &str = "Choose a place that fits the clips and their automation";

#[derive(Clone, Debug, PartialEq)]
struct Piece {
    track: Id,
    clip: Id,
    cycle: Quarters,
    placed: Placement,
}

#[derive(Clone, Debug, PartialEq)]
struct Target {
    track: Id,
    turns: Address,
    control: Id,
}

impl Target {
    fn of(project: &Project, c: &Control) -> Result<Self, &'static str> {
        let (track, _) = project.part_at(c.turns.part).ok_or(MISSING)?;
        let track = project.tracks.get(track).ok_or(MISSING)?;
        Ok(Self {
            track: track.id,
            turns: c.turns.clone(),
            control: c.id,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Lane {
    target: Target,
    steps: Vec<Step>,
}

/// What Copy heard at that instant. It survives Cut and track reordering.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipLanes {
    pieces: Vec<Piece>,
    lanes: Vec<Lane>,
    fields: Beside,
}

#[derive(Clone, Debug, PartialEq)]
struct Write {
    index: usize,
    target: Target,
    before: Vec<Step>,
    after: Vec<Step>,
}

/// A complete change to placements and controls. It can only be applied
/// to the parts of the project for which it was prepared.
#[derive(Clone, Debug, PartialEq)]
pub struct Follow {
    name: &'static str,
    after: Vec<Placed>,
    tracks: Vec<usize>,
    before: List<Track>,
    written: List<Track>,
    clips: List<Clip>,
    lanes: Vec<Write>,
    active: Vec<(usize, Id)>,
    fields: Beside,
    beside: Beside,
}

fn active<'a>(project: &'a Project, tracks: &'a [usize]) -> impl Iterator<Item = (usize, Id)> + 'a {
    let places = project.parts_at();
    let on = move |c: &Control| Some(places.get(&c.turns.part)?.0);
    let is_on = move |c: &Control| on(c).is_some_and(|on| tracks.binary_search(&on).is_ok());
    project
        .controls
        .iter()
        .enumerate()
        .filter(move |(_, c)| !c.steps.is_empty() && is_on(c))
        .map(|(i, c)| (i, c.id))
}

impl Follow {
    /// Which placements to select after the gesture.
    #[must_use]
    pub fn after(&self) -> &[Placed] {
        &self.after
    }
    pub(in crate::edit) const fn name(&self) -> &'static str {
        self.name
    }

    fn current(&self, project: &Project) -> bool {
        // Placement equality deliberately ignores identity. A new
        // occurrence at the same beat still invalidates this preview.
        let tracks = self.tracks.iter().zip(&self.before).all(|(&i, old)| {
            let Some(track) = project.tracks.get(i) else {
                return false;
            };
            std::ptr::eq(track, old)
                || (track == old
                    && track
                        .placements
                        .iter()
                        .map(|p| p.id)
                        .eq(old.placements.iter().map(|p| p.id)))
        });
        tracks
            && project.clips == self.clips
            && project.beside == self.fields
            && active(project, &self.tracks).eq(self.active.iter().copied())
            && self.lanes.iter().all(|write| {
                let Some(c) = project.controls.get(write.index) else {
                    return false;
                };
                Target::of(project, c).as_ref() == Ok(&write.target) && c.steps == write.before
            })
    }
}

impl Project {
    /// Copy the original control lanes alongside a selection of clips.
    ///
    /// # Errors
    /// A placement or target is stale or the copy exceeds the work budget.
    pub fn copy_lanes(&self, selected: &[Placed]) -> Result<ClipLanes, &'static str> {
        if selected.is_empty() || !self.still_selected(selected) {
            return Err(STALE);
        }
        let mut budget = Expansion::default();
        budget.spend(selected.len()).map_err(|_| LIMIT)?;
        let mut tracks = HashSet::new();
        let mut pieces = Vec::with_capacity(selected.len());
        for &p in selected {
            let (track, clip, cycle) = self.source_ids(p).ok_or(STALE)?;
            tracks.insert(p.0);
            pieces.push(Piece {
                track,
                clip,
                cycle,
                placed: p.1,
            });
        }
        let places = self.parts_at();
        let is_on = |c: &Control| {
            let place = places.get(&c.turns.part);
            place.is_some_and(|(track, _)| tracks.contains(track))
        };
        let mut lanes = Vec::new();
        for c in &self.controls {
            if !c.steps.is_empty() && is_on(c) {
                budget.spend(c.steps.len()).map_err(|_| LIMIT)?;
                lanes.push(Lane {
                    target: Target::of(self, c)?,
                    steps: c.steps.clone(),
                });
            }
        }
        Ok(ClipLanes {
            pieces,
            lanes,
            fields: self.beside.clone(),
        })
    }

    /// Carry automation with a move, deletion or duplication on the Arrangement.
    ///
    /// # Errors
    /// A target has changed, a point cannot be represented, or the edit
    /// would have to guess the value of a plugin setting.
    pub fn follow(&self, edit: Edit) -> Result<Edit, &'static str> {
        let (selected, remove, after) = match &edit {
            Edit::Place { remove, add } => {
                if !add.is_empty()
                    && (remove.len() != add.len()
                        || remove.iter().zip(add).any(|((_, a), (_, b))| a.id != b.id))
                {
                    return Err(STALE);
                }
                (remove.as_slice(), remove.as_slice(), add.as_slice())
            }
            Edit::Arrange(group) => (group.duplicated(self).ok_or(STALE)?, &[][..], group.after()),
            _ => return Err(STALE),
        };
        let copied = self.copy_lanes(selected)?;
        if copied.lanes.is_empty() {
            return Ok(edit);
        }
        self.plan(edit.name(), remove, after, &copied)
    }

    /// Paste a clipboard in its original order onto the same tracks.
    ///
    /// # Errors
    /// A clip or control no longer matches, or the paste cannot be exact.
    pub fn paste_lanes(&self, add: Vec<Placed>, copied: &ClipLanes) -> Result<Edit, &'static str> {
        self.paste_with(self.paste(add)?, copied)
    }

    /// First successful paste of a cut selection. The notes keep their draws.
    ///
    /// # Errors
    /// The selection or its automation no longer fits.
    pub fn paste_cut(
        &self,
        add: Vec<Placed>,
        lanes: Option<&ClipLanes>,
    ) -> Result<Edit, &'static str> {
        let edit = self.put_back(add)?;
        if let Some(copied) = lanes {
            self.paste_with(edit, copied)
        } else {
            Ok(edit)
        }
    }

    fn paste_with(&self, edit: Edit, copied: &ClipLanes) -> Result<Edit, &'static str> {
        if copied.lanes.is_empty() {
            return Ok(edit);
        }
        let Edit::Arrange(group) = &edit else {
            return Err(STALE);
        };
        self.plan(edit.name(), &[], group.after(), copied)
    }

    fn plan(
        &self,
        name: &'static str,
        remove: &[Placed],
        after: &[Placed],
        copied: &ClipLanes,
    ) -> Result<Edit, &'static str> {
        let changes = copied.spans(self, remove, after)?;
        let mut trial = Self {
            tracks: self.tracks.clone(),
            clips: self.clips.clone(),
            ..Self::default()
        };
        if !trial.replace_selected(remove, after) {
            return Err(RANGE);
        }
        let mut tracks: Vec<_> = remove.iter().chain(after).map(|(t, _)| *t).collect();
        tracks.sort_unstable();
        tracks.dedup();
        let (lanes, beside) = copied.write(self, &changes)?;
        Ok(Edit::Follow(Box::new(Follow {
            name,
            after: after.to_vec(),
            active: active(self, &tracks).collect(),
            before: self.tracks.only(&tracks),
            written: trial.tracks.only(&tracks),
            tracks,
            clips: self.clips.clone(),
            lanes,
            fields: self.beside.clone(),
            beside,
        })))
    }

    pub(in crate::edit) fn carry(&mut self, edit: &Follow) {
        if edit.current(self) {
            self.tracks.share_into(&edit.tracks, &edit.written);
            for write in &edit.lanes {
                self.controls[write.index].steps.clone_from(&write.after);
            }
            self.beside.clone_from(&edit.beside);
        }
    }
}

impl ClipLanes {
    fn spans(
        &self,
        project: &Project,
        remove: &[Placed],
        after: &[Placed],
    ) -> Result<Spans, &'static str> {
        if !after.is_empty() && after.len() != self.pieces.len() {
            return Err(MISSING);
        }
        let mut changes: Spans = self
            .lanes
            .iter()
            .map(|lane| (lane.target.track, Vec::new()))
            .collect();
        for (i, item) in self.pieces.iter().enumerate() {
            let old = item.placed;
            let intervals = changes.get_mut(&item.track);
            if let Some(&(track, p)) = after.get(i) {
                let (to, clip, cycle) = project.source_ids((track, p)).ok_or(MISSING)?;
                let at = p.at;
                if (clip, cycle) != (item.clip, item.cycle)
                    || p != (Placement {
                        at,
                        clip: p.clip,
                        rolls: if remove.is_empty() {
                            p.rolls
                        } else {
                            old.rolls
                        },
                        ..old
                    })
                {
                    return Err(MISSING);
                }
                if to != item.track && (remove.is_empty() || intervals.is_some()) {
                    return Err(ACROSS);
                }
            }
            let Some(intervals) = intervals else { continue };
            if !remove.is_empty() {
                let to = old.at.plus(old.length).map_err(|_| RANGE)?;
                intervals.push(Replacement {
                    from: old.at,
                    to,
                    shift: None,
                });
            }
            if let Some((_, p)) = after.get(i) {
                let shift = p.at.minus(old.at).map_err(|_| RANGE)?;
                let to = p.at.plus(p.length).map_err(|_| RANGE)?;
                intervals.push(Replacement {
                    from: p.at,
                    to,
                    shift: Some(shift),
                });
            }
        }
        Ok(changes)
    }

    fn write(
        &self,
        project: &Project,
        changes: &Spans,
    ) -> Result<(Vec<Write>, Beside), &'static str> {
        let mut budget = Expansion::default();
        let mut fields = project.beside.clone();
        let wanted: HashSet<_> = self.lanes.iter().map(|lane| lane.target.control).collect();
        let found: HashMap<_, _> = project
            .controls
            .iter()
            .enumerate()
            .filter(|(_, c)| wanted.contains(&c.id))
            .map(|(i, c)| (c.id, (i, c)))
            .collect();
        if found.len() != self.lanes.len() {
            return Err(MISSING);
        }
        fields.clear_points(&wanted);
        let same_fields = project.beside == self.fields;
        let mut writes = Vec::with_capacity(self.lanes.len());
        for lane in &self.lanes {
            let &(index, c) = found.get(&lane.target.control).ok_or(MISSING)?;
            let target = Target::of(project, c)?;
            if target != lane.target {
                return Err(MISSING);
            }
            let spans = changes.get(&target.track).ok_or(MISSING)?;
            budget.spend(c.steps.len()).map_err(|_| LIMIT)?;
            let initial = c.setting().is_none().then_some(0.0);
            // A paste in place keeps its original ramp, unless the
            // clipboard now holds a different version of this lane.
            let source = if same_fields && c.steps == lane.steps {
                &c.steps
            } else {
                &lane.steps
            };
            let points = splice_from(&c.steps, source, initial, spans, &mut budget)?;
            fields
                .carry_points(
                    c.id,
                    (&project.beside, &c.steps),
                    (&self.fields, &lane.steps),
                    &points,
                    &mut budget,
                )
                .map_err(|_| LIMIT)?;
            let after = points.into_iter().map(|p| p.step).collect();
            writes.push(Write {
                index,
                target,
                before: c.steps.clone(),
                after,
            });
        }
        Ok((writes, fields))
    }
}
