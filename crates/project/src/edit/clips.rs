//! Clips, and the notes in them.

mod automation;
mod bounce;
mod independent;
mod phrase;
mod placing;
mod slicing;
mod transfer;

pub use automation::{ClipLanes, Follow};
pub use bounce::{Bounce, BounceSource};
pub use independent::{CrossfadePlan, Independent};
pub use phrase::{Phrase, Replacement};
pub use slicing::SlicePlan;
pub use transfer::{Arrange, MakeScene};

use std::collections::HashSet;

use timing::{OutOfRange, Quarters};
use touch::KEYS;

use super::{Edit, tracks::into};
use crate::{Clip, Id, Note, Placement, Project, Slot};

/// What new clips are called, before their number.
const CLIP: &str = "Clip ";

/// The longest name, in letters.
const LONGEST: usize = 100;

impl Placement {
    /// A continuation must pick up the exact beat the preceding piece reached.
    /// Both ends must fit separately and together. Otherwise let the song check
    /// the original pieces as usual.
    pub(crate) fn joined_length(
        &self,
        left: &model::Placement,
        cycle: Quarters,
    ) -> Option<Quarters> {
        if left.clip.get() != self.clip
            || left.length <= Quarters::ZERO
            || self.length <= Quarters::ZERO
            || left.end()? != self.at
        {
            return None;
        }
        let phase = left.offset.plus(left.length).ok()?;
        if let Some(rolls) = self.rolls
            && left.rolls.seed != 0
            && left.rolls.after(phase.whole_steps(cycle).ok()?).ok()? != rolls.into()
        {
            return None;
        }
        if into(phase, cycle).ok()? != self.offset {
            return None;
        }
        let end = self.at.plus(self.length).ok()?;
        let length = left.length.plus(self.length).ok()?;
        (left.at.plus(length).ok()? == end).then_some(length)
    }
}

impl Project {
    /// Keep full turns as well as the phase that remains. Going
    /// left can cross turn zero. The seed always comes from before
    /// the cut, even when the right piece gets a new identity.
    fn shifted(
        &self,
        p: Placement,
        by: Quarters,
        cycle: Quarters,
        id: Id,
    ) -> Result<Placement, OutOfRange> {
        let whole = p.offset.plus(by)?;
        let turns = whole.whole_steps(cycle)?;
        let offset = whole.minus(cycle.times(turns)?)?;
        let rolls = if p.rolls.is_some() || self.has_chance(p.clip) {
            let start = p.draws();
            let turn = start.turn.checked_add(turns).ok_or(OutOfRange)?;
            (turn != 0 || start.seed != id || p.continues || self.beside.fields_on_roll(id))
                .then_some(crate::Rolls { turn, ..start })
        } else {
            None
        };
        Ok(Placement {
            id,
            offset,
            rolls,
            ..p
        })
    }

    /// A run of connected pieces in time order, and the performance
    /// the listener hears. Edits that keep held notes use the same joins.
    pub(crate) fn runs<'a>(
        &self,
        mut pieces: &'a [Placement],
    ) -> impl Iterator<Item = (&'a [Placement], model::Placement)> {
        std::iter::from_fn(move || {
            let mut turn = self.play_piece(pieces.first()?);
            let mut count = 1;
            while let Some(piece) = pieces.get(count)
                && piece.continues
                && let Some(clip) = self.clips.get(piece.clip as usize)
                && let Some(length) = piece.joined_length(
                    &model::Placement {
                        rolls: pieces[0].draws().into(),
                        ..turn
                    },
                    clip.length,
                )
            {
                turn.length = length;
                count += 1;
            }
            let (run, rest) = pieces.split_at(count);
            pieces = rest;
            Some((run, turn))
        })
    }

    /// How long the bar is that a place is in.
    pub(super) fn bar_at(&self, place: Quarters) -> Quarters {
        let meters = self.meters().unwrap_or_default();
        meters.meter_at(place).unwrap_or_default().bar()
    }

    /// A first clip must never write over anything, even if the song
    /// changed after the player pressed the button.
    #[must_use]
    pub fn can_begin_clip(&self) -> bool {
        self.tracks.is_empty() && self.scenes.is_empty() && self.clips.is_empty()
    }

    pub(super) fn first_clip(&mut self, at: Option<Quarters>) -> Result<(), &'static str> {
        if !self.can_begin_clip() {
            return Ok(());
        }
        let mut next = self.clone();
        next.make(&Edit::AddTrack)?;
        if let Some(at) = at {
            next.new_clip_at(0, at);
        } else {
            next.make(&Edit::AddScene)?;
            next.new_clip(0, 0);
        }
        if next.clips.is_empty() {
            return Err("There is no room for a clip at Start");
        }
        *self = next;
        Ok(())
    }

    fn empty_clip(&self, length: Quarters) -> Clip {
        let named = |clip: &&Clip| clip.name.starts_with(CLIP);
        let number = self.clips.iter().filter(named).count() + 1;
        Clip {
            name: format!("{CLIP}{number}"),
            length,
            ..Clip::default()
        }
    }

    /// It is as long as the bar that it is in.
    pub(super) fn new_clip_at(&mut self, track: usize, at: Quarters) {
        let Ok(clip) = u32::try_from(self.clips.len()) else {
            return;
        };
        let length = self.bar_at(at);
        self.clips.push(self.empty_clip(length));
        let placed = Placement {
            id: Id::new(),
            clip,
            at,
            length,
            offset: Quarters::ZERO,
            continues: false,
            rolls: None,
        };
        if self.put_clip(track, placed).is_err() {
            self.clips.pop();
        }
    }

    pub(super) fn new_clip(&mut self, track: usize, row: usize) {
        // One in the Launcher can be played in any bar. The first is as good as any.
        let empty = self.empty_clip(self.bar_at(Quarters::ZERO));
        let Ok(clip) = u32::try_from(self.clips.len()) else {
            return;
        };
        let Some(slot) = self
            .slot_mut(track, row)
            .filter(|slot| **slot == Slot::Empty)
        else {
            return;
        };
        *slot = Slot::Clip(clip);
        self.clips.push(empty);
    }

    pub(super) fn replace_notes(&mut self, index: usize, remove: &[u32], add: &[Note]) {
        if index >= self.clips.len() {
            return;
        }
        let mut written = self.clips.only(&[index]);
        let clip = &mut written[0];
        let remove: HashSet<_> = remove.iter().copied().collect();
        let mut free = HashSet::new();
        clip.notes
            .retain(|note| !(remove.contains(&note.number) && free.insert(note.number)));
        let mut add = add.to_vec();
        for note in add.iter_mut().filter(|note| !free.remove(&note.number)) {
            note.number = 0;
        }
        if put_notes(clip, add).is_ok() {
            self.clips.share_into(&[index], &written);
        }
    }

    /// Work out every new end and offset before touching the first one.
    /// Growing a clip leaves all of them alone.
    pub(crate) fn set_length(&mut self, clip: usize, length: Quarters) -> bool {
        let Some(source) = self.clips.get(clip) else {
            return false;
        };
        if !model::Clip::long_enough(length) {
            return false;
        }
        if length < source.length {
            let mut ends = Vec::new();
            for (i, note) in source.notes.iter().enumerate() {
                if note.at >= length {
                    continue;
                }
                let Ok(end) = note.at.plus(note.length) else {
                    return false;
                };
                if end > length {
                    let Ok(shorter) = trimmed(note.at, length) else {
                        return false;
                    };
                    ends.push((i, shorter));
                }
            }
            let mut offsets = Vec::new();
            for (t, track) in self.tracks.iter().enumerate() {
                for (i, placed) in track.placements.iter().enumerate() {
                    if placed.clip as usize == clip && placed.offset >= length {
                        let Ok(at) = model::Clip::wrap(placed.offset, length) else {
                            return false;
                        };
                        offsets.push((t, i, at));
                    }
                }
            }
            let notes = &mut self.clips[clip].notes;
            for (i, shorter) in ends {
                notes[i].length = shorter;
            }
            notes.retain(|note| note.at < length);
            for (t, i, at) in offsets {
                self.tracks[t].placements[i].offset = at;
            }
        }
        self.clips[clip].length = length;
        true
    }
}

/// A name as it can be shown: on one line, and no longer than anyone reads.
pub(crate) fn one_line(name: &str) -> String {
    let words: Vec<_> = name.split_whitespace().collect();
    let name = words.join(" ");
    let shown = name.chars().filter(|letter| !letter.is_control());
    shown.take(LONGEST).collect()
}

/// Check the end the same way a song reader will.
fn trimmed(start: Quarters, end: Quarters) -> Result<Quarters, OutOfRange> {
    let length = end.minus(start)?;
    (start.plus(length)? == end)
        .then_some(length)
        .ok_or(OutOfRange)
}

/// Write into a private copy. An exact trim may be impossible even
/// though each note on its own fits.
pub(super) fn put_notes(clip: &mut Clip, add: Vec<Note>) -> Result<(), OutOfRange> {
    for mut new in add {
        let fits = new.at >= Quarters::ZERO && new.at < clip.length && new.length > Quarters::ZERO;
        if !fits || new.key >= KEYS {
            continue;
        }
        let end = new.at.plus(new.length)?;
        let end = if end > clip.length {
            new.length = trimmed(new.at, clip.length)?;
            clip.length
        } else {
            end
        };
        for old in &mut clip.notes {
            if old.key == new.key && old.at < new.at && old.at.plus(old.length)? > new.at {
                old.length = trimmed(old.at, new.at)?;
            }
        }
        clip.notes
            .retain(|old| old.key != new.key || old.at < new.at || old.at >= end);
        clip.notes.push(new);
    }
    clip.number_new()
}
