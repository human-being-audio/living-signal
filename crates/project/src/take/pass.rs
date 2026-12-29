//! One pass of a loop by itself. A run can have hundreds, and each is a whole version of
//! the song. So only what a pass changes in the song that it was played on is kept.

mod lanes;
pub use lanes::LanePlan;

use std::collections::{BTreeMap, HashMap, HashSet};

use model::Song;
use serde::{Deserialize, Serialize};
use timing::{OutOfRange, Quarters};

use super::Recorded;
use crate::{Clip, Id, Placement, Project, Sound, Step, beats, edit::expansion::Expansion};

const OTHER: &str = "This pass belongs to another version of the song.";

/// What one pass of a loop would put into the song that its take was played on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pass {
    /// The first one of the run is 0. It stays the same, whatever becomes of the others.
    pub number: u64,
    /// Those that only this pass has.
    clips: Vec<Clip>,
    sounds: Vec<Sound>,
    after: Lines,
    /// What the pass was played over, where that isn't the song any more.
    #[serde(default, skip_serializing_if = "Lines::is_empty")]
    before: Lines,
}

/// The tracks and lanes that differ.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Lines {
    tracks: BTreeMap<Id, Middle<Placed>>,
    controls: BTreeMap<Id, Middle<Step>>,
}

/// What is new in a line. An Arrangement can be much longer than the loop, and what comes
/// before and after that is the same in every pass.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Middle<T> {
    /// How many at the start of the line in the song stay as they are.
    first: usize,
    /// The same at its end.
    last: usize,
    new: Vec<T>,
}

impl<T> Middle<T> {
    fn between<L: PartialEq>(was: &[L], is: &[L], write: impl Fn(&L) -> Option<T>) -> Option<Self> {
        let first = was.iter().zip(is).take_while(|(a, b)| a == b).count();
        let (was, is) = (&was[first..], &is[first..]);
        let ends = was.iter().rev().zip(is.iter().rev());
        let last = ends.take_while(|(a, b)| a == b).count();
        let new = is[..is.len() - last].iter().map(write);
        let new = new.collect::<Option<_>>()?;
        Some(Self { first, last, new })
    }

    fn within<L: Clone>(&self, was: &[L], read: impl Fn(&T) -> Option<L>) -> Option<Vec<L>> {
        let rest = was.get(self.first..)?;
        let last = &rest[rest.len().checked_sub(self.last)?..];
        let new = self.new.iter().map(read).collect::<Option<Vec<_>>>()?;
        Some([&was[..self.first], &new[..], last].concat())
    }
}

/// A clip on a track, by its id. Its place in the list says nothing without the list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Placed {
    id: Id,
    clip: Id,
    #[serde(with = "beats")]
    at: Quarters,
    #[serde(with = "beats")]
    length: Quarters,
    #[serde(with = "beats")]
    offset: Quarters,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    continues: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rolls: Option<crate::Rolls>,
}

impl Pass {
    /// What a pass changes in the version of the song that it was played on.
    ///
    /// # Errors
    /// It can't be written into that version.
    pub fn of(
        number: u64,
        base: &Project,
        pass: &Song,
        recorded: &HashMap<u64, Recorded>,
    ) -> Result<Self, &'static str> {
        let (after, before) = base.pending_take(pass, recorded)?;
        let lines = |other: &Project| Lines::between(base, other).ok_or(OTHER);
        Ok(Self {
            number,
            after: lines(&after)?,
            before: before.as_ref().map(lines).transpose()?.unwrap_or_default(),
            // A take only ever adds some at the end.
            clips: after.clips.iter().skip(base.clips.len()).cloned().collect(),
            sounds: after
                .sounds
                .iter()
                .skip(base.sounds.len())
                .cloned()
                .collect(),
        })
    }

    /// What it takes to keep this: one for each clip, note, cut, sound, placement, step and
    /// value that we don't recognize, and one for every 64 bytes of text. `None` if that is
    /// more than one edit can copy.
    #[must_use]
    pub fn cost(&self) -> Option<usize> {
        let mut budget = Expansion::default();
        self.charge(&mut budget).ok()?;
        Some(budget.spent())
    }

    fn charge(&self, budget: &mut Expansion) -> Result<(), OutOfRange> {
        for clip in &self.clips {
            budget.clip(clip)?;
        }
        for sound in &self.sounds {
            budget.spend(1)?;
            for text in [&sound.name, &sound.file, &sound.hash] {
                budget.spend(text.len().div_ceil(64))?;
            }
            budget.fields(&sound.unknown)?;
            for gap in &sound.lost {
                budget.spend(1)?;
                budget.fields(&gap.unknown)?;
            }
        }
        budget.spend(self.after.len())?;
        budget.spend(self.before.len())
    }

    /// The song that it was played on, and that song with this pass in it.
    ///
    /// # Errors
    /// This is another song.
    pub fn on(&self, base: &Project) -> Result<(Project, Project), &'static str> {
        let mut before = base.clone();
        self.before.write(base, &mut before).ok_or(OTHER)?;
        let mut after = base.clone();
        for clip in &self.clips {
            after.clips.push(clip.clone());
        }
        let known: HashSet<_> = base.sounds.iter().map(|sound| sound.id).collect();
        for sound in &self.sounds {
            if !known.contains(&sound.id) {
                after.sounds.push(sound.clone());
            }
        }
        self.after.write(base, &mut after).ok_or(OTHER)?;
        Ok((before, after))
    }
}

impl Lines {
    fn is_empty(&self) -> bool {
        self.tracks.is_empty() && self.controls.is_empty()
    }

    /// How many placements and steps are new.
    fn len(&self) -> usize {
        let tracks = self.tracks.values().map(|middle| middle.new.len());
        let controls = self.controls.values().map(|middle| middle.new.len());
        tracks.chain(controls).sum()
    }

    /// Both have the same tracks and lanes. `None` if a placement has no clip.
    fn between(base: &Project, other: &Project) -> Option<Self> {
        let placed = |placed: &Placement| {
            let &Placement {
                id,
                clip,
                at,
                length,
                offset,
                continues,
                rolls,
            } = placed;
            let clip = other.clips.get(clip as usize)?.id;
            Some(Placed {
                id,
                clip,
                at,
                length,
                offset,
                continues,
                rolls,
            })
        };
        let mut lines = Self::default();
        for (was, is) in base.tracks.iter().zip(&other.tracks) {
            if was.placements != is.placements {
                let middle = Middle::between(&was.placements, &is.placements, placed)?;
                lines.tracks.insert(is.id, middle);
            }
        }
        for (was, is) in base.controls.iter().zip(&other.controls) {
            if was.steps != is.steps {
                let middle = Middle::between(&was.steps, &is.steps, |step| Some(step.clone()))?;
                lines.controls.insert(is.id, middle);
            }
        }
        Some(lines)
    }

    /// Put them into a copy of the song. `None` if that hasn't everything that they name.
    fn write(&self, base: &Project, copy: &mut Project) -> Option<()> {
        let places = copy.clips.iter().zip(0_u32..);
        let places: HashMap<_, _> = places.map(|(clip, at)| (clip.id, at)).collect();
        for (id, middle) in &self.tracks {
            let mut tracks = copy.tracks.iter_mut();
            let track = tracks.find(|track| track.id == *id)?;
            track.placements = middle.within(&track.placements, |placed| {
                Some(Placement {
                    id: placed.id,
                    clip: *places.get(&placed.clip)?,
                    at: placed.at,
                    length: placed.length,
                    offset: placed.offset,
                    continues: placed.continues,
                    rolls: placed.rolls,
                })
            })?;
        }
        for (id, middle) in &self.controls {
            let mut controls = copy.controls.iter_mut();
            let control = controls.find(|control| control.id == *id)?;
            control.steps = middle.within(&control.steps, |step| Some(step.clone()))?;
        }
        copy.beside.captured(&base.controls, &copy.controls);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Crossfade, Cut, Note, Reading, document::Unknown};

    /// One name of one letter, and 640 letters: 1 + 1 + 10.
    fn field() -> Unknown {
        [("x".to_owned(), "y".repeat(640).into())]
            .into_iter()
            .collect()
    }

    /// Every pass has its own copy of what a newer program has written there.
    #[test]
    fn a_pass_costs_what_it_copies() {
        let reading = Reading {
            backwards: true,
            unknown: field(),
            ..Reading::default()
        };
        let other = Crossfade {
            reading: reading.clone(),
            before: Quarters::ZERO,
            unknown: field(),
        };
        let cut = Cut {
            reading,
            crossfade: Some(Box::new(other)),
            unknown: field(),
            ..Cut::default()
        };
        let note = Note {
            extra: crate::NoteExtra::with_fields(field()),
            ..Note::default()
        };
        let clip = Clip {
            name: "Take 1".into(),
            notes: vec![note, Note::default()],
            sounds: vec![cut],
            unknown: field(),
            ..Clip::default()
        };
        let sound = Sound {
            id: Id::new(),
            name: "n".repeat(65),
            file: "f".into(),
            hash: "0".repeat(64),
            rate: 48_000,
            frames: 1,
            channels: 1,
            lost: vec![],
            recorded: None,
            unknown: field(),
        };
        let placed = Placed {
            id: Id::new(),
            clip: clip.id,
            at: Quarters::ZERO,
            length: Quarters::ZERO,
            offset: Quarters::ZERO,
            continues: false,
            rolls: None,
        };
        let placements = Middle {
            first: 0,
            last: 0,
            new: vec![placed.clone(), placed],
        };
        let after = Lines {
            tracks: [(Id::new(), placements)].into(),
            controls: BTreeMap::new(),
        };
        let steps = Middle {
            first: 0,
            last: 0,
            new: vec![Step::new(Quarters::ZERO, 1.0); 3],
        };
        let before = Lines {
            tracks: BTreeMap::new(),
            controls: [(Id::new(), steps)].into(),
        };
        let mut pass = Pass {
            number: 0,
            clips: vec![],
            sounds: vec![],
            after,
            before,
        };
        // Two placements and three steps.
        assert_eq!(pass.cost(), Some(5));
        pass.sounds.push(sound);
        // The sound, two for its name, one each for the file and the hash, and its field.
        assert_eq!(pass.cost(), Some(5 + 17));
        pass.clips.push(clip);
        // The clip, its name, two notes and a cut are 5. The cut has a window, and a
        // crossfade with another: 3. Then the clip, a note, the cut, the crossfade and both
        // readings have a field.
        assert_eq!(pass.cost(), Some(5 + 17 + 5 + 3 + 6 * 12));
        // More than one edit can copy.
        pass.clips[0].name = "n".repeat(64 * 262_144);
        assert_eq!(pass.cost(), None);
    }
}
