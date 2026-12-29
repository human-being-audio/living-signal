//! One cycle of what the selected placements play. Keep everything in beats
//! except the first frame of each sound, which stays in the file's own units.

use std::{collections::BTreeMap, num::NonZeroU32};

use timing::{OutOfRange, Quarters};

use super::RANGE;
use crate::{Clip, Cut, List, Note, Project, edit::expansion::Expansion, number::NewDraws};

type Turn = (u32, Quarters, Quarters, Quarters);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::edit::clips) enum Destination {
    Crop,
    Launcher,
    Crossfade,
}

#[derive(Default)]
pub(in crate::edit::clips) struct Copies {
    known: BTreeMap<Vec<Turn>, u32>,
    pub(in crate::edit::clips) budget: Expansion,
}

impl Copies {
    pub(in crate::edit::clips) fn clip(
        &mut self,
        project: &Project,
        line: &[model::Placement],
        first: Quarters,
        length: Quarters,
        clips: &mut List<Clip>,
        destination: Destination,
    ) -> Result<u32, &'static str> {
        let source = |p: &model::Placement| &project.clips[p.clip.get() as usize];
        if let [p] = line
            && p.at == first
            && p.length == length
            && p.offset == Quarters::ZERO
            && source(p).length == length
        {
            return Ok(p.clip.get());
        }
        let recipe = line
            .iter()
            .map(|p| (p.clip.get(), p.at, p.length, p.offset));
        let recipe: Vec<_> = recipe.collect();
        if let Some(&index) = self.known.get(&recipe) {
            return Ok(index);
        }
        let index = u32::try_from(clips.len()).map_err(|_| RANGE)?;
        let mut copy = Clip {
            name: format!("Clip {}", clips.len() + 1),
            length,
            ..Clip::default()
        };
        for p in line {
            self.write(source(p), p, first, &mut copy, destination)
                .map_err(|_| RANGE)?;
        }
        copy.notes.sort_by_key(|n| (n.at, n.key));
        if !copy.plays() {
            return Err("Select clips that can play together");
        }
        self.known.insert(recipe, index);
        // The numbers of several clips mean nothing in another one.
        let mut draws = NewDraws::default();
        for (number, note) in (1..).zip(&mut copy.notes) {
            draws.relabel(note, number);
        }
        for (number, cut) in (1..).zip(&mut copy.sounds) {
            cut.number = number;
        }
        clips.push(copy.numbered());
        Ok(index)
    }

    /// Write exactly one joined turn. Unlike a Launcher transfer each
    /// cropped run gets its own source, even for two identical recipes.
    pub(in crate::edit::clips) fn cropped(
        &mut self,
        source: &Clip,
        turn: &model::Placement,
    ) -> Result<Clip, &'static str> {
        if !model::Clip::long_enough(turn.length) {
            return Err("Select at least a 256th note in each clip");
        }
        self.budget
            .spend(1 + source.name.len().div_ceil(64))
            .map_err(|_| RANGE)?;
        self.budget.fields(&source.unknown).map_err(|_| RANGE)?;
        let mut copy = Clip {
            length: turn.length,
            name: source.name.clone(),
            unknown: source.unknown.clone(),
            ..Clip::default()
        };
        self.write(source, turn, turn.at, &mut copy, Destination::Crop)
            .map_err(|_| RANGE)?;
        copy.notes.sort_by_key(|n| (n.at, n.key));
        let mut numbered = copy.numbered();
        regroup(&mut numbered, turn.offset, source.length).map_err(|_| RANGE)?;
        numbered.plays().then_some(numbered).ok_or(RANGE)
    }

    pub(in crate::edit::clips) fn write(
        &mut self,
        source: &Clip,
        placed: &model::Placement,
        first: Quarters,
        copy: &mut Clip,
        destination: Destination,
    ) -> Result<(), OutOfRange> {
        let start = placed.at.minus(first)?;
        let end = start.plus(placed.length)?;
        let mut base = start.minus(placed.offset)?;
        let cost = source
            .notes
            .len()
            .saturating_add(source.sounds.len())
            .saturating_add(1);
        let repeats = end.minus(base)?.whole_steps(source.length)?;
        self.budget.check(repeats, cost)?;
        let mut cuts: Vec<_> = source.sounds.iter().collect();
        cuts.sort_by_key(|cut| cut.at);
        let mut turn = 0;
        while base < end {
            let mut draws = NewDraws::default();
            self.budget.spend(cost)?;
            for note in &source.notes {
                let begins = base.plus(note.at)?;
                let on = begins.max(start);
                let off = begins.plus(note.length)?.min(end);
                if on < off {
                    self.budget.note_fields(note)?;
                    let mut next = Note {
                        at: on,
                        length: off.minus(on)?,
                        ..note.clone()
                    };
                    let number = u32::try_from(copy.notes.len() + 1).map_err(|_| OutOfRange)?;
                    match destination {
                        Destination::Launcher => draws.assign(&mut next, number),
                        Destination::Crossfade => {
                            keep_roll(&mut next, turn)?;
                            draws.relabel(&mut next, number);
                        }
                        Destination::Crop if turn > 0 => keep_roll(&mut next, turn)?,
                        Destination::Crop => {}
                    }
                    copy.notes.push(next);
                }
            }
            for (i, &cut) in cuts.iter().enumerate() {
                if cut.at >= source.length {
                    break;
                }
                let mut until = source.length;
                if let Some(next) = cuts.get(i + 1) {
                    until = until.min(next.at);
                }
                if let Some(length) = cut.length {
                    until = until.min(cut.at.plus(length)?);
                }
                let begins = base.plus(cut.at)?;
                let on = begins.max(start);
                let off = base.plus(until)?.min(end);
                if on < off {
                    self.budget.cut(cut)?;
                    let offset = cut.offset.plus(on.minus(begins)?)?;
                    copy.sounds.push(Cut {
                        at: on,
                        length: Some(off.minus(on)?),
                        offset,
                        ..cut.clone()
                    });
                }
            }
            base = base.plus(source.length)?;
            turn += 1;
        }
        Ok(())
    }
}

/// A later copy acquires a new note number. Remember the draw first.
fn keep_roll(note: &mut Note, turn: u32) -> Result<(), OutOfRange> {
    note.keep_draw();
    if let Some(origin) = note.extra.as_mut().and_then(|more| more.from_roll.as_mut()) {
        origin.turn = origin.turn.checked_add(turn).ok_or(OutOfRange)?;
    }
    Ok(())
}

/// The editor must also keep each repetition's group separate. Bind it
/// to the first member that survived the crop, within that repetition.
fn regroup(clip: &mut Clip, offset: Quarters, cycle: Quarters) -> Result<(), OutOfRange> {
    let mut groups = BTreeMap::new();
    for n in &mut clip.notes {
        if let Some(group) = n.rolls_as {
            let turn = n.at.plus(offset)?.whole_steps(cycle)?;
            if turn > 0 {
                n.rolls_as = *groups
                    .entry((turn, group))
                    .or_insert_with(|| NonZeroU32::new(n.number));
            }
        }
    }
    Ok(())
}
