//! One edit, with two results. Split turns without rewriting their
//! sources. The same boundaries delimit one-shot copies for the pads.

mod attacks;

use std::collections::BTreeMap;

use timing::{OutOfRange, Quarters};

use super::transfer::{Copies, Destination};
use crate::{
    BeatMap, Clip, Edit, Id, List, Pad, PadBank, PadSound, Placement, Project, Sound, TempoPoint,
};
use attacks::Attacks;

type Placed = (usize, Placement);
type Parts = BTreeMap<(usize, usize), Vec<Placement>>;
const RANGE: &str = "Try slicing a shorter selection";

/// The same boundaries, bank and identities for preview, apply and redo.
#[derive(Clone, Debug, PartialEq)]
pub struct SlicePlan {
    selected: Vec<Placed>,
    tracks: Vec<Id>,
    speed: Quarters,
    tempos: Vec<TempoPoint>,
    before: List<Clip>,
    files: List<Sound>,
    maps: List<BeatMap>,
    after: Vec<Placed>,
    clips: List<Clip>,
    bank: PadBank,
}

impl SlicePlan {
    #[must_use]
    pub fn after(&self) -> &[Placed] {
        &self.after
    }

    #[must_use]
    pub const fn bank(&self) -> &PadBank {
        &self.bank
    }
}

impl Project {
    /// Each marker lies strictly inside the selection, in Arrangement
    /// quarters. Cut every crossing placement on that beat, even a note clip.
    ///
    /// # Errors
    /// Stale selection, misplaced markers, no sound or too much to copy.
    pub fn slice(
        &self,
        selected: &[Placed],
        markers: &[Quarters],
        rate: u32,
    ) -> Result<Edit, &'static str> {
        if markers.is_empty() {
            return Err("Add a slice mark first");
        }
        if markers.len() >= PadBank::MOST {
            return Err("Use at most 128 slices");
        }
        let (first, length) = self.selection_span(selected)?;
        let end = first.plus(length).map_err(|_| RANGE)?;
        let mut edges = vec![first];
        edges.extend_from_slice(markers);
        edges.push(end);
        let mut bank = PadBank::default();
        for pair in edges.windows(2) {
            let length = pair[1].minus(pair[0]).map_err(|_| RANGE)?;
            if !model::Clip::long_enough(length) {
                return Err("Leave at least a 256th note between slice marks and both ends");
            }
            bank.pads.push(Pad {
                length,
                ..Pad::default()
            });
        }
        let mut copies = Copies::default();
        let (after, parts) = self
            .divide(selected, markers, &mut copies)
            .map_err(|_| RANGE)?;
        let attacks = Attacks::new(self, rate)?;
        let mut clips = self.clips.clone();
        for ((index, track), line) in parts {
            let pad = &mut bank.pads[index];
            let mut clip = Clip {
                length: pad.length,
                ..Clip::default()
            };
            for turn in self.arrangement(&line) {
                let source = &self.clips[turn.clip.get() as usize];
                copies
                    .write(
                        source,
                        &turn,
                        edges[index],
                        &mut clip,
                        Destination::Launcher,
                    )
                    .map_err(|_| RANGE)?;
            }
            clip.notes.clear();
            attacks.trim(&mut clip, edges[index]).map_err(|_| RANGE)?;
            if !clip.sounds.is_empty() {
                if bank.name.is_empty() {
                    bank.name = super::one_line(&self.clips[line[0].clip as usize].name);
                    if bank.name.is_empty() {
                        bank.name = format!("Slices {}", self.banks.len() + 1);
                    }
                }
                clip.name = super::one_line(&format!("{} {}", bank.name, index + 1));
                pad.sounds.push(PadSound {
                    track: self.tracks[track].id,
                    clip: clip.id,
                    ..PadSound::default()
                });
                clips.push(clip.numbered());
            }
        }
        if clips.len() == self.clips.len() {
            return Err("Select clips with sound to slice");
        }
        Ok(Edit::Slice(Box::new(SlicePlan {
            selected: selected.to_vec(),
            tracks: self.tracks.iter().map(|t| t.id).collect(),
            speed: self.speed,
            tempos: self.tempos.clone(),
            before: self.clips.clone(),
            files: self.sounds.clone(),
            maps: self.maps.clone(),
            after,
            clips,
            bank,
        })))
    }

    fn divide(
        &self,
        selected: &[Placed],
        marks: &[Quarters],
        copies: &mut Copies,
    ) -> Result<(Vec<Placed>, Parts), OutOfRange> {
        let mut after = Vec::new();
        let mut parts = Parts::new();
        for &(track, p) in selected {
            let end = self.through(track, p)?;
            let cycle = self.clips[p.clip as usize].length;
            let first = marks.partition_point(|&mark| mark <= p.at);
            let mut at = p.at;
            let mut index = first;
            while at < end {
                copies.budget.spend(1)?;
                let next = marks.get(index).map_or(end, |&q| q.min(end));
                let start = if index == first {
                    p
                } else {
                    Placement {
                        continues: true,
                        ..self.shifted(p, at.minus(p.at)?, cycle, Id::new())?
                    }
                };
                let piece = Placement {
                    at,
                    length: next.minus(at)?,
                    ..start
                };
                self.through(track, piece)?;
                after.push((track, piece));
                parts.entry((index, track)).or_default().push(piece);
                index += 1;
                at = next;
            }
        }
        Ok((after, parts))
    }

    pub(in crate::edit) fn slice_clips(&mut self, edit: &SlicePlan) {
        if self.speed == edit.speed
            && self.tempos == edit.tempos
            && self.clips.are_still(&edit.before)
            && self.maps == edit.maps
            && self.sounds == edit.files
            && self
                .tracks
                .iter()
                .map(|t| t.id)
                .eq(edit.tracks.iter().copied())
            && self.still_selected(&edit.selected)
            && self.replace_selected(&edit.selected, &edit.after)
        {
            self.clips.clone_from(&edit.clips);
            self.banks.push(edit.bank.clone());
        }
    }
}
