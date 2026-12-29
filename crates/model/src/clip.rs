#[cfg(test)]
mod around;
mod held;

use std::{
    collections::BTreeMap,
    error::Error,
    fmt,
    num::{NonZeroU16, NonZeroU32},
    sync::Arc,
};

use timing::{OutOfRange, Quarters};
use touch::{KEYS, Tuning, Velocity};

use crate::SoundWindow;

/// A clip's place in its song.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClipId(u32);

impl ClipId {
    #[must_use]
    pub const fn new(clip: u32) -> Self {
        Self(clip)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chance {
    /// Notes with the same number on a turn share a draw.
    pub number: NonZeroU32,
    /// Extra turns written into the clip by Crop.
    pub turn: u32,
    pub thousandths: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    /// Counted from the start of the clip.
    pub at: Quarters,
    pub length: Quarters,
    /// One of [`KEYS`].
    pub key: u8,
    pub velocity: Velocity,
    /// How fast its key is let go.
    pub release: Velocity,
    pub tuning: Tuning,
    /// The order of the two gestures among others on the same frame.
    /// Without one, releases come first and then keys go up in pitch.
    pub press_order: Option<NonZeroU16>,
    pub release_order: Option<NonZeroU16>,
}

/// It has no length yet, and says nothing about how it is played.
impl Default for Note {
    fn default() -> Self {
        Self {
            at: Quarters::ZERO,
            length: Quarters::ZERO,
            key: 0,
            velocity: Velocity::USUAL,
            release: Velocity::NONE,
            tuning: Tuning::NONE,
            press_order: None,
            release_order: None,
        }
    }
}

impl Note {
    fn end(&self) -> Option<Quarters> {
        self.at.plus(self.length).ok()
    }
}

/// The interval of a shared recording clock, in musical order.
/// Reversing exchanges which end comes first. Both remain beats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Follow {
    pub id: u64,
    pub map: timing::BeatMap,
    /// From the envelope origin to the musical origin. Capture can
    /// keep the two separately when a loop spans a change of tempo.
    pub fade_offset: Quarters,
    pub phase: Option<crate::Phase>,
    pub from: Quarters,
    pub to: Quarters,
}

/// The outgoing reading in a crossfade. Its age counts from an
/// earlier origin, even after the part before the join has been cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crossfade {
    pub follow: Option<Arc<Follow>>,
    pub sound: u64,
    pub from: i64,
    pub window: Option<SoundWindow>,
    pub before: Quarters,
}

/// A piece of a sound in a clip. It is heard until the next one begins or the clip is
/// over. Its reading can run at its own speed or follow the beat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cut {
    /// What tells the sound from all others.
    pub sound: u64,
    /// First file frame at the playback rate. Zero for a prepared window,
    /// which has its own file bounds and takes its age from the offset.
    pub from: i64,
    /// Prepared bounds, direction and fades. A window starts at age zero.
    pub window: Option<Arc<SoundWindow>>,
    /// Present exactly when the window reads a beat map.
    pub follow: Option<Arc<Follow>>,
    /// An incoming window's fade in also fades out this other reading.
    pub crossfade: Option<Arc<Crossfade>>,
    /// Where in the clip that is.
    pub at: Quarters,
    /// It isn't heard for longer than this.
    pub length: Option<Quarters>,
    /// How many quarters ago the envelope began. A mapped sound's
    /// musical origin is later by its signed fade offset.
    pub offset: Quarters,
}

impl Cut {
    /// The prepared value, without retaining the clip. Ordinary cuts have
    /// no window storage and copies of an edited cut share their bounds.
    #[must_use]
    pub fn window(&self) -> Option<SoundWindow> {
        self.window.as_deref().copied()
    }
}

/// A file position and any extra fields that have to travel with it.
/// Only the project knows what the fields mean.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileSource {
    pub frame: u64,
    pub fields: Option<Arc<str>>,
    /// Original window fields, kept unchanged when a take selects part of a cut.
    pub window: Option<Arc<str>>,
    /// Original bounds and fields of the outgoing reading.
    pub crossfade: Option<Arc<str>>,
}

/// Extra fields on notes, keyed by pitch and exact start. There is no
/// entry for a note that has none.
pub type NoteFields = BTreeMap<(u8, Quarters), Arc<str>>;

/// Notes and pieces of sound, which repeat every `length` quarter notes.
#[derive(Clone, Debug, Eq)]
pub struct Clip {
    /// Its lasting id in the project, if it came from one.
    origin: Option<u64>,
    length: Quarters,
    /// Every copy shares them, because they never change.
    notes: Arc<[Note]>,
    /// The length of its longest note.
    longest: Quarters,
    /// The keys still down at intervals in a dense clip.
    held: Option<Arc<held::Held>>,
    /// A bit per key, for looking up releases during an edit.
    pub(crate) pitches: u128,
    /// Capture has to remember the actual notes of each turn.
    chances: Option<Arc<[Option<Chance>]>>,
    pub(crate) last_draw: u32,
    /// In time order.
    cuts: Arc<[Cut]>,
    /// Which frames of the original files these pieces begin on, in the same
    /// order. As with the clip's origin, only capture needs to know.
    file_sources: Option<Arc<[Option<FileSource>]>>,
    note_fields: Option<Arc<NoteFields>>,
}

/// The project gives a recorded clip an id when it keeps it. It still plays
/// exactly what was captured.
impl PartialEq for Clip {
    fn eq(&self, other: &Self) -> bool {
        self.length == other.length
            && self.longest == other.longest
            && self.same_chances(other)
            && self.notes == other.notes
            && self.cuts == other.cuts
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipError {
    TooShort,
    /// The note is empty or leaves the clip.
    NoteOutside {
        note: usize,
    },
    /// A chance is missing its note or is outside the range.
    BadChance {
        note: usize,
    },
    /// The note is on a key that nothing has.
    NoKey {
        key: u8,
    },
    /// Two notes hold the same key at once.
    NotesOverlap {
        key: u8,
    },
    /// A piece of a sound is empty, or begins before its clip or its sound does.
    BadCut {
        cut: usize,
    },
}

impl fmt::Display for ClipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => f.write_str("the clip is too short"),
            Self::NoteOutside { note } => write!(f, "note {note} does not fit in the clip"),
            Self::BadChance { note } => write!(f, "cannot set chance on note {note}"),
            Self::NoKey { key } => write!(f, "there is no key {key}"),
            Self::NotesOverlap { key } => write!(f, "two notes hold key {key} at once"),
            Self::BadCut { cut } => write!(f, "sound {cut} cannot be played there"),
        }
    }
}

impl Error for ClipError {}

impl Clip {
    /// Every repeat is work, so a clip lasts at least a 256th note.
    #[must_use]
    pub fn long_enough(length: Quarters) -> bool {
        Quarters::new(1, 64).is_some_and(|shortest| length >= shortest)
    }

    /// # Errors
    /// The clip is too short, or a note could not be played as written.
    pub fn new(length: Quarters, mut notes: Vec<Note>) -> Result<Self, ClipError> {
        if !Self::long_enough(length) {
            return Err(ClipError::TooShort);
        }
        let mut pitches = 0;
        for (index, note) in notes.iter().enumerate() {
            let fits = note.at >= Quarters::ZERO
                && note.length > Quarters::ZERO
                && note.end().is_some_and(|end| end <= length);
            if !fits {
                return Err(ClipError::NoteOutside { note: index });
            }
            if note.key >= KEYS {
                return Err(ClipError::NoKey { key: note.key });
            }
            pitches |= 1_u128 << note.key;
        }
        // Equal starts on one key overlap, so no valid pair can tie.
        notes.sort_unstable_by_key(|note| (note.at, note.key));
        // This puts each key's notes in time order too. Still report the
        // lowest overlapping key, whichever overlap happened first.
        let mut previous = [None; KEYS as usize];
        let overlaps = notes.iter().filter_map(|note| {
            let last = previous[usize::from(note.key)].replace(note);
            (last.and_then(Note::end) > Some(note.at)).then_some(note.key)
        });
        if let Some(key) = overlaps.min() {
            return Err(ClipError::NotesOverlap { key });
        }
        let longest = notes
            .iter()
            .map(|note| note.length)
            .max()
            .unwrap_or_default();
        let held = held::Held::prepare(&notes, longest, pitches);
        Ok(Self {
            origin: None,
            length,
            notes: notes.into(),
            longest,
            held,
            pitches,
            chances: None,
            last_draw: 0,
            cuts: [].into(),
            file_sources: None,
            note_fields: None,
        })
    }

    /// Tell a take which project clip it played. This goes with every copy,
    /// while a new clip played by hand has no origin yet.
    #[must_use]
    pub const fn with_origin(mut self, id: u64) -> Self {
        self.origin = Some(id);
        self
    }

    #[must_use]
    pub const fn origin(&self) -> Option<u64> {
        self.origin
    }

    /// The same notes with these pieces of sound. They can be past the end of the clip,
    /// and then nobody hears them.
    ///
    /// # Errors
    /// One of them could not be played as written.
    pub fn with_cuts(self, mut cuts: Vec<Cut>) -> Result<Self, ClipError> {
        Self::check_cuts(cuts.iter())?;
        cuts.sort_by_key(|cut| cut.at);
        Ok(Self {
            cuts: cuts.into(),
            file_sources: None,
            ..self
        })
    }

    /// Keep each piece with the frame of its file that it came from. A new
    /// recording has no such frame yet.
    ///
    /// # Errors
    /// As for [`Self::with_cuts`].
    pub fn with_file_cuts(self, pieces: Vec<(Cut, Option<u64>)>) -> Result<Self, ClipError> {
        let sources = pieces.into_iter().map(|(cut, frame)| {
            (
                cut,
                frame.map(|frame| FileSource {
                    frame,
                    fields: None,
                    window: None,
                    crossfade: None,
                }),
            )
        });
        self.with_sources(sources.collect())
    }

    /// Sort each piece with its source and fields, even when several
    /// different file frames round to the same frame on playback.
    ///
    /// # Errors
    /// As for [`Self::with_cuts`].
    pub fn with_sources(
        self,
        mut pieces: Vec<(Cut, Option<FileSource>)>,
    ) -> Result<Self, ClipError> {
        Self::check_cuts(pieces.iter().map(|(cut, _)| cut))?;
        pieces.sort_by_key(|(cut, _)| cut.at);
        let (cuts, sources): (Vec<_>, Vec<_>) = pieces.into_iter().unzip();
        let file_sources = sources.iter().any(Option::is_some).then(|| sources.into());
        Ok(Self {
            cuts: cuts.into(),
            file_sources,
            ..self
        })
    }

    fn check_cuts<'a>(mut cuts: impl Iterator<Item = &'a Cut>) -> Result<(), ClipError> {
        let is_bad = |cut: &Cut| {
            let is_empty = cut
                .length
                .is_some_and(|length| length <= Quarters::ZERO || cut.at.plus(length).is_err());
            let is_before = cut.at < Quarters::ZERO || cut.offset < Quarters::ZERO;
            let bad_join = cut.crossfade.as_ref().is_some_and(|old| {
                cut.window.is_none()
                    || old.from < 0
                    || old.before < Quarters::ZERO
                    || cut.offset.plus(old.before).is_err()
            });
            is_empty || is_before || cut.from < 0 || bad_join
        };
        if let Some(cut) = cuts.position(is_bad) {
            return Err(ClipError::BadCut { cut });
        }
        Ok(())
    }

    /// Same pieces in the same order, with some cut starts corrected for
    /// this pass. The original project clip must remain unchanged.
    pub(crate) fn with_captured_cuts(&self, cuts: Vec<Cut>) -> Result<Self, OutOfRange> {
        Self::check_cuts(cuts.iter()).map_err(|_| OutOfRange)?;
        Ok(Self {
            cuts: cuts.into(),
            origin: None,
            ..self.clone()
        })
    }

    /// The realised turn stands on its own. Cuts and their file
    /// positions stay paired. Only the surviving notes can ask for
    /// their extra fields.
    pub(crate) fn with_captured_notes(&self, notes: Vec<Note>) -> Result<Self, OutOfRange> {
        Ok(Self {
            cuts: self.cuts.clone(),
            file_sources: self.file_sources.clone(),
            note_fields: self.note_fields.clone(),
            ..Self::new(self.length, notes).map_err(|_| OutOfRange)?
        })
    }

    /// Add probabilities to the identified notes. A key has at most
    /// one attack at a beat. Only clips with chance need this table.
    ///
    /// # Errors
    /// An attack is missing, repeated, or has chance above 100%.
    pub fn with_chances(
        mut self,
        draws: impl IntoIterator<Item = ((Quarters, u8), Chance)>,
    ) -> Result<Self, ClipError> {
        let mut entries = None;
        for (note, (key, chance)) in draws.into_iter().enumerate() {
            let index = self
                .notes
                .binary_search_by_key(&key, |n| (n.at, n.key))
                .map_err(|_| ClipError::BadChance { note })?;
            let table = entries.get_or_insert_with(|| vec![None; self.notes.len()]);
            if chance.thousandths > 1000 || table[index].replace(chance).is_some() {
                return Err(ClipError::BadChance { note });
            }
        }
        if entries.is_some() || self.chances.is_some() {
            let active = entries
                .iter()
                .flatten()
                .flatten()
                .filter(|draw| draw.thousandths < 1000);
            self.last_draw = active
                .clone()
                .map(|draw| draw.turn)
                .max()
                .unwrap_or_default();
            self.chances = if active.count() == 0 {
                None
            } else {
                entries.map(Into::into)
            };
            self.pitches = self
                .notes
                .iter()
                .enumerate()
                .filter(|&(i, _)| self.possible(i))
                .fold(0, |bits, (_, note)| bits | (1_u128 << note.key));
        }
        Ok(self)
    }

    /// The draw of a note by its position in [`Self::notes`].
    #[must_use]
    pub fn chance(&self, index: usize) -> Option<Chance> {
        self.chances.as_ref()?.get(index).copied().flatten()
    }

    pub(crate) fn possible(&self, index: usize) -> bool {
        self.chance(index)
            .is_none_or(|chance| chance.thousandths != 0)
    }

    /// Does Capture have to preserve the draw on each turn?
    #[must_use]
    pub const fn has_chance(&self) -> bool {
        self.chances.is_some()
    }

    fn same_chances(&self, other: &Self) -> bool {
        match (&self.chances, &other.chances) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            (None, None) => true,
            _ => false,
        }
    }

    pub(crate) fn same_notes(&self, other: &Self) -> bool {
        self.length == other.length
            && self.same_chances(other)
            && (Arc::ptr_eq(&self.notes, &other.notes) || self.notes == other.notes)
    }

    pub(crate) fn launch(&self, id: ClipId, at: Quarters) -> timing::Rolls {
        if self.has_chance() {
            timing::Rolls::launch(self.origin.unwrap_or_else(|| id.get().into()), at)
        } else {
            timing::Rolls::default()
        }
    }

    /// The first frame of this piece at the file's own rate, if known.
    #[must_use]
    pub fn file_frame(&self, index: usize) -> Option<u64> {
        Some(self.file_source(index)?.frame)
    }

    /// What the project needs to save the piece again.
    #[must_use]
    pub fn file_source(&self, index: usize) -> Option<&FileSource> {
        self.file_sources.as_ref()?.get(index)?.as_ref()
    }

    #[must_use]
    pub fn with_note_fields(mut self, fields: NoteFields) -> Self {
        self.note_fields = (!fields.is_empty()).then(|| Arc::new(fields));
        self
    }

    #[must_use]
    pub fn note_fields(&self, note: &Note) -> Option<&Arc<str>> {
        self.note_fields.as_ref()?.get(&(note.key, note.at))
    }

    /// In time order.
    #[must_use]
    pub fn cuts(&self) -> &[Cut] {
        &self.cuts
    }

    pub(crate) fn shared_cuts(&self) -> Arc<[Cut]> {
        Arc::clone(&self.cuts)
    }

    /// Indices of the cuts that could be heard between two moments.
    pub(crate) fn cuts_around(&self, from: Quarters, to: Quarters) -> std::ops::Range<usize> {
        let begun = |by: Quarters| self.cuts.partition_point(|cut| cut.at <= by);
        begun(from).saturating_sub(1)..begun(to)
    }

    #[must_use]
    pub const fn length(&self) -> Quarters {
        self.length
    }

    /// In time order.
    #[must_use]
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// Notes whose ends or starts can matter, in their original order.
    #[cfg(test)]
    pub(crate) fn notes_around(
        &self,
        from: Quarters,
        to: Quarters,
    ) -> Result<impl Iterator<Item = &Note>, OutOfRange> {
        Ok(self.indices(from, to)?.map(|i| &self.notes[i]))
    }

    pub(crate) fn indices(
        &self,
        from: Quarters,
        to: Quarters,
    ) -> Result<impl Iterator<Item = usize>, OutOfRange> {
        let earliest = crate::cycle::subtract(from, self.longest)?;
        let last = self.notes.partition_point(|note| note.at <= to);
        let notes = &self.notes[..last];
        let (earlier, partial, starts) = if let Some(held) = &self.held {
            // Every start exactly on the boundary is in the second part.
            // Every earlier group therefore ends strictly before it.
            let split = notes.partition_point(|note| note.at < from);
            let (indices, base) = held.before(split);
            (indices, base..split, split..last)
        } else {
            let first = notes.partition_point(|note| note.at < earliest);
            (&[][..], 0..0, first..last)
        };
        let prior = earlier.iter().copied().chain(partial);
        let sounding = prior.filter(move |&i| notes[i].end().is_some_and(|end| end >= from));
        Ok(sounding.chain(starts))
    }
}
