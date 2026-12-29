//! Every note and every cut has a number in its clip, so that an edit can say which one it
//! means, whatever becomes of its beat, its key or its length.
//!
//! The file has them too, and the highest that a clip has had if that one is gone. If they
//! make no sense there, some get another, and nobody is told: nothing is different that
//! anybody has made. The number for chance is stable across edits. It
//! never names a playing voice. Two strikes of one note can sound at once.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    num::NonZeroU32,
};

use serde::{Deserialize, Deserializer};
use serde_json::Value;
use timing::OutOfRange;

use crate::{Clip, Cut, List, Note, Project};

/// A number as a file has it. One that nobody can count with is none, and costs no note and
/// no sound.
pub(crate) fn read<'de, D: Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
    Value::deserialize(from).map(|number| meant(&number))
}

fn meant(number: &Value) -> u32 {
    let number = number.as_u64().and_then(|number| number.try_into().ok());
    number.unwrap_or_default()
}

/// The number of something that stays in the file as it is.
pub(crate) fn of_kept(part: &Value) -> u32 {
    part.get("number").map_or(0, meant)
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls it like this"
)]
pub(crate) const fn is_none(number: &u32) -> bool {
    *number == 0
}

/// Counts on from the highest number that a clip has had.
pub(crate) struct Count {
    high: u32,
    still_drawn: BTreeSet<u32>,
}

impl Count {
    pub(crate) fn next(&mut self) -> Result<u32, OutOfRange> {
        loop {
            self.high = self.high.checked_add(1).ok_or(OutOfRange)?;
            if !self.still_drawn.contains(&self.high) {
                return Ok(self.high);
            }
        }
    }
}

/// A copy of a group gets one new number, even when its first note was left behind.
#[derive(Default)]
pub(crate) struct NewDraws(HashMap<NonZeroU32, NonZeroU32>);

impl NewDraws {
    pub(crate) fn assign(&mut self, note: &mut Note, number: u32) {
        note.forget_roll();
        self.relabel(note, number);
    }

    /// Renumbering the same music keeps its saved draws.
    pub(crate) fn relabel(&mut self, note: &mut Note, number: u32) {
        note.number = number;
        if let (Some(old), Some(new)) = (note.rolls_as, NonZeroU32::new(number)) {
            note.rolls_as = Some(*self.0.entry(old).or_insert(new));
        }
    }
}

impl Clip {
    /// The same with a number for each note and each cut that has none. If two notes have
    /// one number, the first keeps it. Notes and cuts are two lists, and each has a 1. If
    /// there is no number left for another, both count from 1 again.
    #[must_use]
    pub fn numbered(mut self) -> Self {
        let mut taken = HashSet::new();
        for note in &mut self.notes {
            if !taken.insert(note.number) {
                note.number = 0;
            }
        }
        let leaders: Vec<_> = self.implicit_leaders().collect();
        for index in leaders {
            self.notes[index].rolls_as = NonZeroU32::new(self.notes[index].number);
        }
        taken.clear();
        for cut in &mut self.sounds {
            if !taken.insert(cut.number) {
                cut.number = 0;
            }
        }
        self.keep_highest();
        if self.number_new().is_err() || self.numbers == u32::MAX {
            self.numbers = 0;
            let mut copies = NewDraws::default();
            for (number, note) in (1..).zip(&mut self.notes) {
                note.keep_draw();
                copies.relabel(note, number);
            }
            for (number, cut) in (1..).zip(&mut self.sounds) {
                cut.number = number;
            }
            self.keep_highest();
        }
        self
    }

    pub(crate) fn count(&self) -> Count {
        let still_drawn = self
            .notes
            .iter()
            .filter_map(Note::original_roll)
            .map(|roll| roll.number.get())
            .filter(|&n| n > self.numbers)
            .collect();
        Count {
            high: self.numbers,
            still_drawn,
        }
    }

    /// Give a number to whatever has come in without one.
    pub(crate) fn number_new(&mut self) -> Result<(), OutOfRange> {
        let mut count = self.count();
        for note in self.notes.iter_mut().filter(|note| note.number == 0) {
            note.number = count.next()?;
        }
        let mut count = self.count();
        for cut in self.sounds.iter_mut().filter(|cut| cut.number == 0) {
            cut.number = count.next()?;
        }
        self.keep_highest();
        Ok(())
    }

    /// Remember which numbers have been used, even if what has them goes.
    pub(crate) fn keep_highest(&mut self) {
        self.numbers = self.all_numbers().fold(self.numbers, u32::max);
    }

    /// The highest number that it has had, if nothing in it has that one any more.
    pub(crate) fn highest_gone(&self) -> u32 {
        let is_gone = self.all_numbers().all(|number| number < self.numbers);
        if is_gone { self.numbers } else { 0 }
    }

    fn all_numbers(&self) -> impl Iterator<Item = u32> {
        let notes = self.notes.iter().map(|note| note.number);
        let rolls = self
            .notes
            .iter()
            .filter_map(|n| n.rolls_as.map(NonZeroU32::get));
        notes
            .chain(self.sounds.iter().map(|cut| cut.number))
            .chain(rolls)
    }

    /// Whether these are the same notes and cuts, and not only some that play the same.
    pub(crate) fn is_still(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
            || self == other
                && self.numbers == other.numbers
                && self.all_numbers().eq(other.all_numbers())
    }

    /// A file can say 18 rolls as 17 without saying that 17 shares
    /// its roll. The editor shows the group on both, including after
    /// copying the pair in either order.
    fn implicit_leaders(&self) -> impl Iterator<Item = usize> {
        let referenced: HashSet<_> = self
            .notes
            .iter()
            .filter_map(|n| n.rolls_as.map(NonZeroU32::get))
            .collect();
        self.notes.iter().enumerate().filter_map(move |(i, n)| {
            (!referenced.is_empty() && n.rolls_as.is_none() && referenced.contains(&n.number))
                .then_some(i)
        })
    }

    /// Whether it needs no [`Self::numbered`].
    fn is_numbered(&self) -> bool {
        self.numbers < u32::MAX
            && self.all_numbers().all(|number| number <= self.numbers)
            && are_apart(self.notes.iter().map(|note| note.number))
            && are_apart(self.sounds.iter().map(|cut| cut.number))
            && self.implicit_leaders().next().is_none()
    }
}

/// Each has one, and no other has the same.
fn are_apart(numbers: impl Iterator<Item = u32>) -> bool {
    let mut all: Vec<_> = numbers.collect();
    all.sort_unstable();
    std::iter::once(0).chain(all).is_sorted_by(|a, b| a < b)
}

impl List<Clip> {
    /// The same for all the clips of a song.
    pub(crate) fn are_still(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().zip(other).all(|(a, b)| a.is_still(b))
    }
}

impl Project {
    /// Number whatever was put together without an edit. Clips that need nothing stay
    /// shared with other versions of the song.
    pub(crate) fn number_all(&mut self) {
        for at in 0..self.clips.len() {
            if !self.clips[at].is_numbered() {
                let clip = std::mem::take(&mut self.clips[at]);
                self.clips[at] = clip.numbered();
            }
        }
        self.connect_rolls();
    }
}

/// Whoever adds a field has to say here whether it can be heard or seen.
impl PartialEq for Note {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            number: _,
            chance,
            rolls_as,
            at,
            length,
            key,
            velocity,
            release,
            tuning,
            press_order,
            release_order,
            extra,
        } = self;
        (*chance, *rolls_as) == (other.chance, other.rolls_as)
            && (*chance == 1000 || self.draw_number() == other.draw_number())
            && (at, length, key, velocity)
                == (&other.at, &other.length, &other.key, &other.velocity)
            && (release, tuning) == (&other.release, &other.tuning)
            && (press_order, release_order) == (&other.press_order, &other.release_order)
            && extra == &other.extra
    }
}

impl Eq for Note {}

impl PartialEq for Cut {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            number: _,
            reading,
            at,
            length,
            offset,
            crossfade,
            unknown,
        } = self;
        reading == &other.reading
            && (at, length, offset) == (&other.at, &other.length, &other.offset)
            && crossfade == &other.crossfade
            && unknown == &other.unknown
    }
}

impl PartialEq for Clip {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            id,
            name,
            length,
            notes,
            sounds,
            numbers: _,
            unknown,
        } = self;
        (id, name, length) == (&other.id, &other.name, &other.length)
            && (notes, sounds, unknown) == (&other.notes, &other.sounds, &other.unknown)
    }
}
