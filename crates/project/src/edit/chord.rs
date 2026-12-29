//! Edit a selection in clip time. Two placements of one clip hear one edit.

mod chance;
mod clipboard;
mod groove;
mod quantize;

pub use clipboard::NoteClipboard;
pub use groove::Groove;
pub use quantize::Swing;

use std::{collections::HashMap, hash::Hash};

use timing::{OutOfRange, Quarters};
use touch::{KEYS, Tuning, Velocity};

use super::{again, expansion::Expansion};
use crate::{Clip, Cut, Edit, Id, List, Note, Project};

/// One note on a particular source, whichever placements play it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hit {
    pub clip: Id,
    pub note: Note,
}

/// One gesture on all the selected notes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Chord {
    Move {
        by: Quarters,
        keys: i64,
    },
    Stretch {
        by: Quarters,
        minimum: Quarters,
    },
    /// A signed change in the original 16-bit units.
    Harder(i32),
    Velocity(Velocity),
    /// Shift the selection together in 2^-25 semitones. A gesture can span
    /// the full distance between the two signed 32-bit limits.
    TuneBy(i64),
    /// Set every selected note to this tuning.
    Tuning(Tuning),
    /// Shift release velocities together in 16-bit units, down to zero.
    ReleaseBy(i32),
    /// Set every selected release velocity, including zero.
    Release(Velocity),
    /// Move the chances together, by tenths of a percent.
    ChanceBy(i32),
    /// Set all chances, from zero to one thousand thousandths.
    Chance(u16),
    /// Share a draw in each selected source without changing its chances.
    RollTogether,
    /// Give each note its own draw again.
    RollSeparately,
    /// Pull note starts towards the nearest grid line by this percentage.
    Quantize {
        step: Quarters,
        strength: u8,
        swing: Swing,
    },
    Delete,
    Duplicate {
        step: Quarters,
    },
}

/// A complete change to the affected clips. The originals are shared.
#[derive(Clone, Debug, PartialEq)]
pub struct ChordEdit {
    name: &'static str,
    bar: Option<Quarters>,
    before: List<Clip>,
    written: List<Clip>,
    after: Vec<Hit>,
}

impl ChordEdit {
    pub(super) const fn name(&self) -> &'static str {
        self.name
    }

    /// The new selection, in the original selection order.
    #[must_use]
    pub fn after(&self) -> &[Hit] {
        &self.after
    }
}

const RANGE: &str = "Try a smaller change";
const STALE: &str = "Select the notes again";

impl Project {
    /// Preview a gesture without copying the clips or changing the song.
    ///
    /// # Errors
    /// A source has changed or a result cannot be expressed exactly.
    pub fn preview_chord(&self, before: &[Hit], change: Chord) -> Result<Vec<Hit>, &'static str> {
        Ok(self.selection(before, change)?.after)
    }

    /// Prepare one undoable change to all the sources together.
    ///
    /// # Errors
    /// A source has changed or a result cannot be expressed exactly.
    pub fn chord(&self, before: &[Hit], change: Chord) -> Result<Edit, &'static str> {
        let preview = self.selection(before, change)?;
        let name = match change {
            Chord::RollTogether => "Roll together",
            Chord::RollSeparately => "Roll separately",
            Chord::Delete => "Delete notes",
            Chord::Duplicate { .. } => "Duplicate notes",
            Chord::Quantize { .. } => "Quantize notes",
            _ => "Change notes",
        };
        Ok(self.finish_chord(preview, name))
    }

    fn finish_chord(&self, preview: Selection, name: &'static str) -> Edit {
        let indices: Vec<_> = preview.sources.iter().map(|s| s.index).collect();
        let original = self.clips.only(&indices);
        let mut written = original.clone();
        for (i, source) in preview.sources.into_iter().enumerate() {
            if source.hits.is_empty() {
                continue;
            }
            if preview.in_place {
                // Keep unchanged sources shared, but still check them at commit.
                if source
                    .originals
                    .iter()
                    .all(|&(old, hit)| original[i].notes[old] == preview.after[hit].note)
                {
                    continue;
                }
                let notes = &mut written[i].notes;
                source.leave_groups(notes, &preview.after);
                for (old, hit) in source.originals {
                    let changed = &preview.after[hit].note;
                    notes[old].at = changed.at;
                    notes[old].velocity = changed.velocity;
                    notes[old].tuning = changed.tuning;
                    notes[old].release = changed.release;
                    notes[old].chance = changed.chance;
                    notes[old].rolls_as = changed.rolls_as;
                    if changed.original_roll().is_none() && notes[old].original_roll().is_some() {
                        notes[old].forget_roll();
                    }
                }
            } else {
                source.write(&mut written[i], &preview.after);
            }
        }
        Edit::Chord(ChordEdit {
            name,
            bar: preview.bar,
            before: original,
            written,
            after: preview.after,
        })
    }

    pub(super) fn apply_chord(&mut self, edit: &ChordEdit) {
        if edit
            .bar
            .is_some_and(|bar| bar != self.bar_at(Quarters::ZERO))
        {
            return;
        }
        let places: HashMap<_, _> = self
            .clips
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id, i))
            .collect();
        let mut targets = Vec::with_capacity(edit.before.len());
        for original in &edit.before {
            let Some(&index) = places.get(&original.id) else {
                return;
            };
            if !self.clips[index].is_still(original) {
                return;
            }
            targets.push(index);
        }
        self.clips.share_into(&targets, &edit.written);
    }
}

struct Selection {
    in_place: bool,
    sources: Vec<Source>,
    bar: Option<Quarters>,
    after: Vec<Hit>,
}

/// Indices into two different orders. The hits stay in selection order and
/// the originals are found in one walk of this source.
struct Source {
    index: usize,
    hits: Vec<usize>,
    // Each original note index paired with its index in the selection.
    originals: Vec<(usize, usize)>,
    last: Quarters,
    length: Quarters,
    sounds: Option<Vec<Cut>>,
    // Only the old notes that move out of the way. None removes a note.
    changes: Vec<(usize, Option<Quarters>)>,
}

impl Selection {
    fn in_place(mut sources: Vec<Source>, before: &[Hit], after: Vec<Hit>) -> Self {
        if after == before {
            sources.clear();
        }
        Self {
            sources,
            after,
            bar: None,
            in_place: true,
        }
    }
}

impl Project {
    fn selection(&self, before: &[Hit], change: Chord) -> Result<Selection, &'static str> {
        let sources = self.note_sources(before)?;
        let after = match change {
            Chord::Quantize {
                step,
                strength,
                swing,
            } => quantize::align(self, &sources, before, step, strength, swing)?,
            Chord::RollTogether | Chord::RollSeparately => {
                let mut selected = before.to_vec();
                for source in &sources {
                    source.group(&mut selected, change == Chord::RollTogether);
                }
                selected
            }
            Chord::Chance(_)
            | Chord::ChanceBy(_)
            | Chord::Harder(_)
            | Chord::Velocity(_)
            | Chord::TuneBy(_)
            | Chord::Tuning(_)
            | Chord::ReleaseBy(_)
            | Chord::Release(_) => change
                .limited(&sources, before)
                .and_then(|shift| shift.changed(before))
                .map_err(|_| RANGE)?,
            _ => {
                return self
                    .project_notes(sources, before, change)
                    .map_err(|_| RANGE);
            }
        };
        Ok(Selection::in_place(sources, before, after))
    }

    fn note_sources(&self, before: &[Hit]) -> Result<Vec<Source>, &'static str> {
        if before.is_empty() {
            return Err("Select notes first");
        }
        let mut pending = HashMap::<Id, Vec<usize>>::new();
        for (i, hit) in before.iter().enumerate() {
            pending.entry(hit.clip).or_default().push(i);
        }
        let mut sources = Vec::with_capacity(pending.len());
        for (index, clip) in self.clips.iter().enumerate() {
            if let Some(hits) = pending.remove(&clip.id) {
                let found = Source::find(index, clip, hits, before, |note| note.number);
                sources.push(found.ok_or(STALE)?);
            }
        }
        if !pending.is_empty() {
            return Err(STALE);
        }
        Ok(sources)
    }

    fn project_notes(
        &self,
        mut sources: Vec<Source>,
        before: &[Hit],
        change: Chord,
    ) -> Result<Selection, OutOfRange> {
        let mut bar = None;
        let copy = matches!(change, Chord::Duplicate { .. });
        let shift = match change {
            Chord::Duplicate { step } => {
                let size = self.bar_at(Quarters::ZERO);
                bar = Some(size);
                let by = self.duplicate_by(&mut sources, before, step, size)?;
                Chord::Move { by, keys: 0 }
            }
            other => other.limited(&sources, before)?,
        };
        let mut after = shift.changed(before)?;
        if matches!(change, Chord::Stretch { .. }) {
            for source in &sources {
                source.protect_starts(&mut after)?;
            }
        }
        if copy {
            for source in &sources {
                source.number_new(&self.clips[source.index], &mut after)?;
            }
        }
        if after == before {
            sources.clear();
        }
        for source in &mut sources {
            source.make_room(&self.clips[source.index], &after, copy)?;
        }
        Ok(Selection {
            in_place: false,
            sources,
            bar,
            after,
        })
    }

    fn duplicate_by(
        &self,
        sources: &mut [Source],
        before: &[Hit],
        step: Quarters,
        bar: Quarters,
    ) -> Result<Quarters, OutOfRange> {
        let first = before
            .iter()
            .map(|hit| hit.note.at)
            .min()
            .ok_or(OutOfRange)?;
        let last = sources.iter().map(|s| s.last).max().ok_or(OutOfRange)?;
        let length = sources.iter().map(|s| s.length).max().ok_or(OutOfRange)?;
        let (by, more) = again::spacing(first, last, length, step, bar, |bars| {
            sources.iter().all(|s| {
                let notes = &self.clips[s.index].notes;
                notes.iter().filter(|n| bars.contains(&n.at)).count() == s.hits.len()
            })
        })?;
        let mut budget = Expansion::default();
        for source in sources {
            source.grow(&self.clips[source.index], by, more, &mut budget)?;
        }
        Ok(by)
    }
}

impl Source {
    fn grow(
        &mut self,
        clip: &Clip,
        by: Quarters,
        more: Quarters,
        budget: &mut Expansion,
    ) -> Result<(), OutOfRange> {
        let length = again::extended(clip, self.last, by, more)?;
        if length > self.length {
            self.sounds = Some(again::repeated(clip, length, budget)?);
            self.length = length;
        }
        Ok(())
    }

    /// The notes that say the same of themselves as the hits, if they also are the same.
    fn find<K: Eq + Hash>(
        index: usize,
        clip: &Clip,
        hits: Vec<usize>,
        before: &[Hit],
        by: impl Fn(&Note) -> K,
    ) -> Option<Self> {
        let mut wanted = HashMap::with_capacity(hits.len());
        let mut last = Quarters::ZERO;
        for &i in &hits {
            let note = &before[i].note;
            if wanted.insert(by(note), i).is_some()
                || note.key >= KEYS
                || note.at < Quarters::ZERO
                || note.length <= Quarters::ZERO
            {
                return None;
            }
            last = last.max(note.at.plus(note.length).ok()?);
        }
        let mut originals = Vec::with_capacity(hits.len());
        for (i, n) in clip.notes.iter().enumerate() {
            if let Some(expected) = wanted.remove(&by(n)) {
                if &before[expected].note != n {
                    return None;
                }
                originals.push((i, expected));
            }
        }
        if !wanted.is_empty() || last > clip.length {
            return None;
        }
        Some(Self {
            index,
            hits,
            originals,
            last,
            length: clip.length,
            sounds: None,
            changes: Vec::new(),
        })
    }

    /// The hits are copies. They count on in the order of the selection.
    fn number_new(&self, clip: &Clip, after: &mut [Hit]) -> Result<(), OutOfRange> {
        let mut count = clip.count();
        let mut copies = crate::number::NewDraws::default();
        for &i in &self.hits {
            copies.assign(&mut after[i].note, count.next()?);
        }
        Ok(())
    }

    /// A longer selected note ends at the next selected start, in either
    /// order of selection. Other pitches and sources cannot shorten it.
    fn protect_starts(&self, after: &mut [Hit]) -> Result<(), OutOfRange> {
        let mut ordered = self.hits.clone();
        ordered.sort_unstable_by_key(|&i| (after[i].note.key, after[i].note.at));
        for pair in ordered.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let n = &after[a].note;
            let next = &after[b].note;
            if n.key == next.key && n.at.plus(n.length)? > next.at {
                after[a].note.length = next.at.minus(n.at)?;
            }
        }
        Ok(())
    }

    /// The new notes are disjoint on each key. Only the one at an old
    /// start and the one immediately after it can cover that old note.
    fn make_room(&mut self, clip: &Clip, after: &[Hit], copy: bool) -> Result<(), OutOfRange> {
        if after.is_empty() {
            self.changes
                .extend(self.originals.iter().map(|&(i, _)| (i, None)));
            return Ok(());
        }
        let mut added: Vec<_> = self.hits.iter().map(|&i| &after[i].note).collect();
        for n in &added {
            if n.at.plus(n.length)? > self.length {
                return Err(OutOfRange);
            }
        }
        added.sort_unstable_by_key(|n| (n.key, n.at));
        let mut originals = self.originals.iter().map(|&(i, _)| i).peekable();
        for (i, old) in clip.notes.iter().enumerate() {
            if !copy && originals.next_if_eq(&i).is_some() {
                self.changes.push((i, None));
                continue;
            }
            let here = added.partition_point(|n| (n.key, n.at) <= (old.key, old.at));
            if let Some(prev) = added[..here].last()
                && prev.key == old.key
                && prev.at.plus(prev.length)? > old.at
            {
                self.changes.push((i, None));
            } else if let Some(next) = added.get(here)
                && next.key == old.key
                && old.at.plus(old.length)? > next.at
            {
                let length = next.at.minus(old.at)?;
                old.at.plus(length)?;
                self.changes.push((i, Some(length)));
            }
        }
        Ok(())
    }

    fn write(self, clip: &mut Clip, after: &[Hit]) {
        if let Some(sounds) = self.sounds {
            clip.length = self.length;
            clip.sounds = sounds;
        }
        let mut changes = self.changes.into_iter().peekable();
        let mut indices = 0..;
        clip.notes.retain_mut(|note| {
            let index = indices.next();
            match changes.next_if(|(i, _)| Some(*i) == index) {
                Some((_, None)) => false,
                Some((_, Some(length))) => {
                    note.length = length;
                    true
                }
                None => true,
            }
        });
        if !after.is_empty() {
            clip.notes
                .extend(self.hits.into_iter().map(|i| after[i].note.clone()));
        }
        clip.keep_highest();
    }
}

impl Chord {
    /// Clamp the common delta once, so that no two notes drift apart.
    fn limited(self, sources: &[Source], before: &[Hit]) -> Result<Self, OutOfRange> {
        let notes = || before.iter().map(|hit| &hit.note);
        let speed = |by: i32, get: fn(&Note) -> Velocity, minimum: Velocity| {
            let values = || notes().map(|n| i32::from(get(n).get()));
            let low = values().min().ok_or(OutOfRange)?;
            let high = values().max().ok_or(OutOfRange)?;
            let less = (i32::from(minimum.get()) - low).min(0);
            Ok::<_, OutOfRange>(by.clamp(less, i32::from(Velocity::FULL.get()) - high))
        };
        let room = |mut by: Quarters| -> Result<Quarters, OutOfRange> {
            for source in sources {
                by = by.min(source.length.minus(source.last)?);
            }
            Ok(by)
        };
        Ok(match self {
            Self::Move { by, keys } => {
                let first = notes().map(|n| n.at).min().ok_or(OutOfRange)?;
                let back = Quarters::ZERO.minus(first)?;
                let pitches = || notes().map(|n| i64::from(n.key));
                let low = pitches().min().ok_or(OutOfRange)?;
                let high = pitches().max().ok_or(OutOfRange)?;
                Self::Move {
                    by: room(by)?.max(back),
                    keys: keys.clamp(-low, i64::from(KEYS) - 1 - high),
                }
            }
            Self::Stretch { by, minimum } => {
                if minimum <= Quarters::ZERO {
                    return Err(OutOfRange);
                }
                let short = notes().map(|n| n.length).min().ok_or(OutOfRange)?;
                let back = minimum.min(short).minus(short)?;
                Self::Stretch {
                    by: room(by)?.max(back),
                    minimum,
                }
            }
            Self::Harder(by) => Self::Harder(speed(by, |n| n.velocity, Velocity::SOFTEST)?),
            Self::ReleaseBy(by) => Self::ReleaseBy(speed(by, |n| n.release, Velocity::NONE)?),
            Self::ChanceBy(by) => {
                let values = || notes().map(|n| i32::from(n.chance));
                let low = values().min().ok_or(OutOfRange)?;
                let high = values().max().ok_or(OutOfRange)?;
                Self::ChanceBy(by.clamp(-low, 1000 - high))
            }
            Self::TuneBy(by) => {
                let values = || notes().map(|n| i64::from(n.tuning.get()));
                let low = values().min().ok_or(OutOfRange)?;
                let high = values().max().ok_or(OutOfRange)?;
                Self::TuneBy(by.clamp(i64::from(i32::MIN) - low, i64::from(i32::MAX) - high))
            }
            other => other,
        })
    }

    fn changed(self, before: &[Hit]) -> Result<Vec<Hit>, OutOfRange> {
        if self == Self::Delete {
            return Ok(Vec::new());
        }
        let shifted = |speed: Velocity, by: i32| {
            u16::try_from(i32::from(speed.get()) + by)
                .map(Velocity::new)
                .map_err(|_| OutOfRange)
        };
        let mut after = before.to_vec();
        for hit in &mut after {
            let n = &mut hit.note;
            match self {
                Self::Move { by, keys } => {
                    n.at = n.at.plus(by)?;
                    n.key = u8::try_from(i64::from(n.key) + keys).map_err(|_| OutOfRange)?;
                }
                Self::Stretch { by, .. } => n.length = n.length.plus(by)?,
                Self::Harder(by) => n.velocity = shifted(n.velocity, by)?,
                Self::Velocity(v) => n.velocity = v,
                Self::ReleaseBy(by) => n.release = shifted(n.release, by)?,
                Self::Release(v) => n.release = v,
                Self::ChanceBy(by) => {
                    n.chance = u16::try_from(i32::from(n.chance) + by).map_err(|_| OutOfRange)?;
                }
                Self::Chance(value @ 0..=1000) => n.chance = value,
                Self::TuneBy(by) => {
                    let value = i64::from(n.tuning.get()) + by;
                    n.tuning = Tuning::new(i32::try_from(value).map_err(|_| OutOfRange)?);
                }
                Self::Tuning(tuning) => n.tuning = tuning,
                Self::Chance(_)
                | Self::RollTogether
                | Self::RollSeparately
                | Self::Duplicate { .. }
                | Self::Quantize { .. }
                | Self::Delete => {
                    return Err(OutOfRange);
                }
            }
        }
        Ok(after)
    }
}
