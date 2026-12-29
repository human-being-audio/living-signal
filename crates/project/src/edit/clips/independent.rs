//! A copy of the source for each selected occurrence. Joined pieces of a
//! split share one copy so pressing a key still makes one attack.

mod join;
pub use join::CrossfadePlan;

use std::collections::{BTreeSet, HashMap, HashSet};

use timing::Quarters;

use super::transfer::Copies;

use crate::{
    BeatMap, Clip, Edit, Id, List, Placement, Project, Slot, Track, edit::expansion::Expansion,
};

const STALE: &str = "Select the clips again";
const LIMIT: &str = "Make fewer clips independent at a time";

/// Only the source and its offset can change. Keep the placements and
/// their identities, including every editable split within a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Independent {
    tracks: List<Track>,
    before: List<Clip>,
    clocks: List<BeatMap>,
    maps: List<BeatMap>,
    selected: Vec<(usize, Placement)>,
    clips: List<Clip>,
    changes: Vec<(usize, usize, Placement)>,
    name: &'static str,
    join: Option<Box<join::Context>>,
}

impl Independent {
    pub(in crate::edit) const fn name(&self) -> &'static str {
        self.name
    }
}

fn check_boundary(source: &Clip, p: Placement, budget: &mut Expansion) -> Result<(), &'static str> {
    budget.spend(source.notes.len()).map_err(|_| LIMIT)?;
    if source
        .notes
        .iter()
        .any(|note| note.at < p.offset && note.at.plus(note.length).is_ok_and(|end| end > p.offset))
    {
        return Err("Select both parts of the held note to keep it sounding");
    }
    Ok(())
}

impl Placement {
    fn cropped_to(self, clip: u32, turn: &model::Placement) -> Result<Self, &'static str> {
        let offset = self
            .at
            .minus(turn.at)
            .map_err(|_| "Try a shorter selection")?;
        let rolls = crate::Rolls::kept(turn.rolls).or(self.rolls);
        Ok(Self {
            clip,
            offset,
            rolls,
            ..self
        })
    }
}

impl Project {
    /// How many places refer to each clip, including Launcher slots.
    /// Both parts of a split still let the musician edit the source.
    #[must_use]
    pub fn clip_uses(&self) -> Vec<usize> {
        let mut counts = vec![0; self.clips.len()];
        let placed = self
            .tracks
            .iter()
            .flat_map(|track| track.placements.iter().map(|p| p.clip));
        let slots = self.scenes.iter().flat_map(|row| {
            row.slots.iter().filter_map(|slot| match slot {
                Slot::Clip(index) => Some(*index),
                _ => None,
            })
        });
        let pads = self.pads();
        for index in placed
            .chain(slots)
            .chain(pads.clips().map(model::ClipId::get))
        {
            if let Some(count) = counts.get_mut(index as usize) {
                *count += 1;
            }
        }
        counts
    }

    /// Give each selected run its own source. Its file, beats and
    /// position in the cycle stay the same.
    ///
    /// # Errors
    /// The clips are already independent, the selection changed, a note
    /// would restart, or copying the sources would take too much work.
    pub fn make_independent(&self, selected: &[(usize, Placement)]) -> Result<Edit, &'static str> {
        self.copy_sources(selected, false)
    }

    /// Give each selected run a new cycle containing just what it plays.
    /// Keep its editable splits, the source files and all other occurrences.
    ///
    /// # Errors
    /// A joined run is only partly selected, a new cycle cannot be
    /// represented exactly, the selection is stale or nothing changes.
    pub fn crop(&self, selected: &[(usize, Placement)]) -> Result<Edit, &'static str> {
        self.copy_sources(selected, true)
    }

    fn copy_sources(
        &self,
        selected: &[(usize, Placement)],
        crop: bool,
    ) -> Result<Edit, &'static str> {
        if !self.still_selected(selected) {
            return Err(STALE);
        }
        let chosen: HashSet<_> = selected.iter().map(|(_, p)| p.id).collect();
        let tracks: BTreeSet<_> = selected.iter().map(|(index, _)| *index).collect();
        let uses = self.clip_uses();
        let shared = self.clips_sharing_maps();
        let clocks = self
            .maps
            .iter()
            .map(|m| (m.id, m))
            .collect::<HashMap<_, _>>();
        let mut maps = self.maps.clone();
        let mut clips = self.clips.clone();
        let mut changes = Vec::new();
        let mut budget = Expansion::default();
        let mut copies = Copies::default();
        for track in tracks {
            let placed = &self.tracks[track].placements;
            let order = Placement::in_time(placed);
            let mut replaced = HashMap::new();
            for (run, turn) in self.runs(&order) {
                let index = turn.clip.get() as usize;
                let source = self.clips.get(index).ok_or(STALE)?;
                let take = |p: &Placement| chosen.contains(&p.id);
                for group in run.chunk_by(|a, b| take(a) == take(b)) {
                    if crop && group.len() != run.len() {
                        return Err("Select all the parts of each split clip");
                    }
                    if group[0].id != run[0].id {
                        check_boundary(source, group[0], &mut budget)?;
                    }
                    let whole = turn.offset == Quarters::ZERO && turn.length == source.length;
                    if !take(&group[0]) {
                        continue;
                    }
                    if uses[index] == group.len() {
                        if !crop && shared.contains(&index) {
                            budget.clip(source).map_err(|_| LIMIT)?;
                            copy_clocks(&mut clips[index], &clocks, &mut maps, &mut budget)?;
                        }
                        if !crop || whole {
                            continue;
                        }
                    }
                    let copy = u32::try_from(clips.len()).map_err(|_| LIMIT)?;
                    if crop {
                        clips.push(copies.cropped(source, &turn)?);
                        for p in group {
                            replaced.insert(p.id, p.cropped_to(copy, &turn)?);
                        }
                    } else {
                        budget.clip(source).map_err(|_| LIMIT)?;
                        let mut separate = Clip {
                            id: Id::new(),
                            ..source.clone()
                        };
                        copy_clocks(&mut separate, &clocks, &mut maps, &mut budget)?;
                        clips.push(separate);
                        replaced
                            .extend(group.iter().map(|p| (p.id, Placement { clip: copy, ..*p })));
                    }
                }
            }
            for (i, p) in placed.iter().enumerate() {
                if let Some(&next) = replaced.get(&p.id) {
                    changes.push((track, i, next));
                }
            }
        }
        if changes.is_empty() && maps.len() == self.maps.len() {
            return Err(if crop {
                "The selected clips already fit"
            } else {
                "The selected clips are already independent"
            });
        }
        Ok(Edit::Independent(Independent {
            join: None,
            name: if crop {
                "Crop to selection"
            } else {
                "Make independent"
            },
            tracks: self.tracks.clone(),
            before: self.clips.clone(),
            clocks: self.maps.clone(),
            maps,
            selected: selected.to_vec(),
            clips,
            changes,
        }))
    }

    pub(in crate::edit) fn detach(&mut self, edit: &Independent) {
        if self.tracks == edit.tracks
            && self.clips.are_still(&edit.before)
            && self.maps == edit.clocks
            && self.still_selected(&edit.selected)
            && edit.join.as_ref().is_none_or(|ctx| ctx.current(self))
        {
            self.clips.clone_from(&edit.clips);
            self.maps.clone_from(&edit.maps);
            for &(track, index, next) in &edit.changes {
                self.tracks[track].placements[index] = next;
            }
        }
    }
}

/// Each new source gets one copy of each clock, including the side
/// fading out. Account for the points and extra fields before cloning.
fn copy_clocks(
    clip: &mut Clip,
    originals: &HashMap<Id, &BeatMap>,
    maps: &mut List<BeatMap>,
    budget: &mut Expansion,
) -> Result<(), &'static str> {
    let mut copies = HashMap::new();
    for cut in &mut clip.sounds {
        let other = cut.crossfade.iter_mut().map(|x| &mut x.reading);
        for reading in std::iter::once(&mut cut.reading).chain(other) {
            let Some(id) = reading.map else { continue };
            if let Some(&copy) = copies.get(&id) {
                reading.map = Some(copy);
                continue;
            }
            let map = *originals.get(&id).ok_or(STALE)?;
            budget.spend(map.points.len()).map_err(|_| LIMIT)?;
            if let Some(guide) = &map.stretch {
                budget.spend(guide.forward.len()).map_err(|_| LIMIT)?;
                budget.spend(guide.reverse.len()).map_err(|_| LIMIT)?;
                budget.fields(&guide.unknown).map_err(|_| LIMIT)?;
            }
            budget.fields(&map.unknown).map_err(|_| LIMIT)?;
            for point in &map.points {
                budget.fields(&point.unknown).map_err(|_| LIMIT)?;
            }
            let copy = Id::new();
            maps.push(BeatMap {
                id: copy,
                ..map.clone()
            });
            copies.insert(id, copy);
            reading.map = Some(copy);
        }
    }
    Ok(())
}
