use std::ops::Range;

use timing::{Occurrence, OutOfRange, Quarters, Route};
use touch::{Tuning, Velocity};

use crate::{
    Clip, ClipId, Note, Placement,
    cycle::{add, subtract, turns},
    note_order::Gesture,
};

/// More events at a time than any music has. A clip that asks for them is
/// refused instead of being worked on for ever.
pub(crate) const MOST: usize = 1 << 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoteEvent {
    // Declared first, so that a key is released before it is played again. If two
    // play the same key on one frame, the harder is last, and counts.
    Off {
        key: u8,
        velocity: Velocity,
    },
    On {
        key: u8,
        velocity: Velocity,
        tuning: Tuning,
    },
}

impl NoteEvent {
    /// A key is let go, and nobody says how fast.
    #[must_use]
    pub const fn off(key: u8) -> Self {
        let velocity = Velocity::NONE;
        Self::Off { key, velocity }
    }

    /// A key is played the usual way.
    #[must_use]
    pub const fn on(key: u8) -> Self {
        Self::On {
            key,
            velocity: Velocity::USUAL,
            tuning: Tuning::NONE,
        }
    }
}

impl Note {
    /// Its key going down, and up again.
    pub(crate) const fn events(&self) -> (NoteEvent, NoteEvent) {
        let Self {
            key,
            velocity,
            release,
            tuning,
            ..
        } = *self;
        let on = NoteEvent::On {
            key,
            velocity,
            tuning,
        };
        let off = NoteEvent::Off {
            key,
            velocity: release,
        };
        (on, off)
    }
}

/// Some frames, and the beats that a note has to be between to matter on them.
pub(crate) struct Window {
    pub(crate) frames: Range<Occurrence>,
    pub(crate) from: Quarters,
    pub(crate) to: Quarters,
}

impl Window {
    pub(crate) fn new(route: &Route, frames: Range<Occurrence>) -> Result<Self, OutOfRange> {
        // A frame early because beats are rounded up to frames, and another
        // because the shortest note still lasts one.
        let first = frames.start.get().checked_sub(2).ok_or(OutOfRange)?;
        Ok(Self {
            from: route.quarters_at(Occurrence::new(first))?,
            to: route.quarters_at(frames.end)?,
            frames,
        })
    }

    /// Whether a segment can have any note in it. Most of a long track is somewhere
    /// else.
    pub(crate) fn touches(&self, segment: &Segment<'_>) -> bool {
        segment.from <= self.to && segment.to.is_none_or(|end| end > self.from)
    }
}

/// One budget across all legs and pieces in a backward search.
/// A silent candidate costs work even when it supplies no edge.
pub(crate) struct History {
    pub(crate) since: Occurrence,
    pub(crate) keys: u128,
    remaining: usize,
}

impl History {
    pub(crate) fn new(since: Occurrence) -> Self {
        Self {
            since,
            keys: 0,
            remaining: 1 << 20,
        }
    }

    fn step(&mut self) -> Result<(), OutOfRange> {
        self.remaining = self.remaining.checked_sub(1).ok_or(OutOfRange)?;
        Ok(())
    }
}

/// Exact attack membership for a whole turn, after inspection has been
/// charged. Short clips need no allocation for their key.
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Survivors {
    first: u64,
    rest: Box<[u64]>,
}

impl Survivors {
    fn new(notes: usize) -> Self {
        Self {
            first: 0,
            rest: vec![0; notes.saturating_sub(1) / 64].into_boxed_slice(),
        }
    }

    fn insert(&mut self, i: usize) {
        let word = match (i / 64).checked_sub(1) {
            None => &mut self.first,
            Some(n) => &mut self.rest[n],
        };
        *word |= 1 << (i % 64);
    }

    pub(crate) fn contains(&self, i: usize) -> bool {
        let word = match (i / 64).checked_sub(1) {
            None => self.first,
            Some(n) => self.rest[n],
        };
        word & (1 << (i % 64)) != 0
    }
}

/// A clip repeating over part of a track, perhaps with no end yet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Segment<'a> {
    pub(crate) id: ClipId,
    pub(crate) rolls: timing::Rolls,
    pub(crate) clip: &'a Clip,
    pub(crate) from: Quarters,
    pub(crate) to: Option<Quarters>,
    pub(crate) offset: Quarters,
}

impl<'a> Segment<'a> {
    pub(crate) fn of(clip: &'a Clip, placed: &Placement) -> Result<Self, OutOfRange> {
        Ok(Self {
            id: placed.clip,
            rolls: placed.rolls,
            clip,
            from: placed.at,
            to: Some(placed.end().ok_or(OutOfRange)?),
            offset: placed.offset,
        })
    }

    pub(crate) fn sounds(
        &self,
        route: &Route,
        index: usize,
        repeat: i64,
        begins: Quarters,
    ) -> Result<bool, OutOfRange> {
        let Some(chance) = self.clip.chance(index) else {
            return Ok(true);
        };
        if chance.thousandths == 0 || chance.thousandths == 1000 {
            return Ok(chance.thousandths == 1000);
        }
        let visits = route.visits(begins.max(self.from))?;
        let draw = self
            .rolls
            .after(repeat)?
            .after(i64::from(chance.turn))?
            .draw(chance.number, visits);
        Ok(draw < chance.thousandths)
    }

    /// When some note that is under way at a beat starts and ends, if there is
    /// one.
    pub(crate) fn note_across(
        &self,
        beat: Quarters,
        route: &Route,
        remaining: &mut usize,
    ) -> Result<Option<(Quarters, Quarters)>, OutOfRange> {
        if beat <= self.from || self.to.is_some_and(|to| beat >= to) {
            return Ok(None);
        }
        let origin = subtract(self.from, self.offset)?;
        let repeat = turns(subtract(beat, origin)?, self.clip.length())?;
        let base = add(origin, self.clip.length().times(repeat)?)?;
        let into = subtract(beat, base)?;
        for index in self.clip.indices(into, into)? {
            if self.clip.has_chance() {
                *remaining = remaining.checked_sub(1).ok_or(OutOfRange)?;
            }
            let note = &self.clip.notes()[index];
            let ends = note.at.plus(note.length)?;
            if note.at < into && ends > into {
                let begins = add(base, note.at)?;
                if self.sounds(route, index, repeat, begins)? {
                    return Ok(Some((begins, add(base, ends)?)));
                }
            }
        }
        Ok(None)
    }

    /// The part between two moments, if any.
    pub(crate) fn between(
        self,
        from: Option<Quarters>,
        to: Option<Quarters>,
    ) -> Result<Option<Self>, OutOfRange> {
        let begins = from.map_or(self.from, |from| from.max(self.from));
        let ends = match (self.to, to) {
            (Some(own), Some(to)) => Some(own.min(to)),
            (own, to) => own.or(to),
        };
        if ends.is_some_and(|ends| begins >= ends) {
            return Ok(None);
        }
        let into = add(subtract(begins, self.from)?, self.offset)?;
        let offset = Clip::wrap(into, self.clip.length())?;
        let rolls = if self.clip.has_chance() {
            self.rolls.after(turns(into, self.clip.length())?)?
        } else {
            self.rolls
        };
        Ok(Some(Self {
            from: begins,
            to: ends,
            offset,
            rolls,
            ..self
        }))
    }

    /// Which notes of one complete cycle played. Even the first and last
    /// attack can round across a frame boundary. Use playback's test.
    pub(crate) fn survivors(&self, route: &Route) -> Result<Survivors, OutOfRange> {
        let span = self.span(route)?;
        let notes = self.clip.notes().len();
        let mut mask = Survivors::new(notes);
        for i in 0..notes {
            if self.frames(route, span, 0, self.from, i)?.is_some() {
                mask.insert(i);
            }
        }
        Ok(mask)
    }

    /// One turn, cut at its actual ends. Keep the original beat of
    /// a note already under way. The placement keeps its phase.
    pub(crate) fn heard(&self, route: &Route) -> Result<Clip, OutOfRange> {
        let to = self.to.ok_or(OutOfRange)?;
        let frames = route.frame_at(self.from)?..route.frame_at(to)?;
        let window = Window {
            from: self.from,
            to,
            frames,
        };
        let mut notes = vec![];
        self.visit(route, &window, |_, _, note, _| {
            notes.push(*note);
            Ok(())
        })?;
        self.clip.with_captured_notes(notes)
    }

    /// Add what this plays in a window. Notes already under way when the
    /// segment starts come in there, and notes still held when it ends stop.
    pub(crate) fn play(
        &self,
        route: &Route,
        window: &Window,
        events: &mut Vec<Gesture>,
        joining: bool,
    ) -> Result<(), OutOfRange> {
        self.visit(route, window, |on, off, note, _| {
            let (down, up) = note.events();
            if joining && on < window.frames.start && window.frames.start < off {
                // Keep the original time until the chord has been put
                // in order with the hands that were playing it.
                events.push(Gesture::written(on, down, note.press_order));
            }
            for event in [
                Gesture::written(on, down, note.press_order),
                Gesture::written(off, up, note.release_order),
            ] {
                // A release right at the join already cancelled
                // anything held. The new device never heard its start.
                let ended = joining
                    && event.at == window.frames.start
                    && matches!(event.event, NoteEvent::Off { .. });
                if !ended && window.frames.contains(&event.at) {
                    events.push(event);
                }
            }
            if events.len() > MOST {
                Err(OutOfRange)
            } else {
                Ok(())
            }
        })
    }

    /// Add the keys that were pressed before the start of a window and are not
    /// released yet.
    pub(crate) fn held(
        &self,
        route: &Route,
        window: &Window,
        keys: &mut Vec<u8>,
    ) -> Result<(), OutOfRange> {
        let at = window.frames.start;
        self.visit(route, window, |on, off, note, _| {
            if on < at && off >= at {
                keys.push(note.key);
            }
            Ok(())
        })
    }

    /// For certain notes the last release of each key can be in
    /// this repeat or in the previous one. Anything earlier also has
    /// a later copy wholly before the cut. Include the last complete
    /// repeat even if the next one lasts just a fraction of a frame.
    pub(crate) fn last_releases(
        &self,
        route: &Route,
        at: Occurrence,
        ends: &mut [Option<Occurrence>; touch::KEYS as usize],
        search: &mut History,
    ) -> Result<(), OutOfRange> {
        if self.clip.pitches == 0 {
            return Ok(());
        }
        let end = self
            .to
            .map(|to| route.frame_at(to))
            .transpose()?
            .map_or(at, |end| end.min(at));
        if end <= route.frame_at(self.from)? {
            return Ok(());
        }
        if self.clip.has_chance() {
            return self.varying_releases(route, end, ends, search);
        }
        let last = Occurrence::new(end.get().checked_sub(1).ok_or(OutOfRange)?);
        let to = route.quarters_at(last)?;
        let origin = subtract(self.from, self.offset)?;
        let len = self.clip.length();
        let before = turns(subtract(to, origin)?, len)?.saturating_sub(1).max(0);
        let from = add(origin, len.times(before)?)?.max(self.from);
        let window = Window {
            from,
            to,
            frames: last..end,
        };
        self.visit(route, &window, |_, off, note, _| {
            if off <= end {
                let was = &mut ends[usize::from(note.key)];
                *was = Some(was.map_or(off, |old| old.max(off)));
            }
            Ok(())
        })
    }

    /// No copy of an earlier release is assured. A key's notes do
    /// not overlap. Even after rounding and the one-frame minimum
    /// their ends stay in order, so the first release met wins.
    fn varying_releases(
        &self,
        route: &Route,
        end: Occurrence,
        ends: &mut [Option<Occurrence>; touch::KEYS as usize],
        search: &mut History,
    ) -> Result<(), OutOfRange> {
        let mut open = search.keys & self.clip.pitches;
        if open == 0 || end <= search.since {
            return Ok(());
        }
        let len = self.clip.length();
        let origin = subtract(self.from, self.offset)?;
        let repeat = |frame| turns(subtract(route.quarters_at(frame)?, origin)?, len);
        // An attack rounded onto the strike can owe one more frame.
        let before = Occurrence::new(search.since.get().saturating_sub(1));
        let first = if before <= route.frame_at(self.from)? {
            0
        } else {
            repeat(before)?.max(0)
        };
        let last = repeat(Occurrence::new(end.get().checked_sub(1).ok_or(OutOfRange)?))?;
        let span = self.span(route)?;
        for turn in (first..=last).rev() {
            search.step()?;
            let base = add(origin, len.times(turn)?)?;
            for (index, note) in self.clip.notes().iter().enumerate().rev() {
                search.step()?;
                let key = 1_u128 << note.key;
                if open & key == 0 {
                    continue;
                }
                let Some((_, off)) = self.frames(route, span, turn, base, index)? else {
                    continue;
                };
                if off <= end {
                    let was = &mut ends[usize::from(note.key)];
                    *was = Some(was.map_or(off, |old| old.max(off)));
                    open &= !key;
                    if open == 0 {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }

    fn span(&self, route: &Route) -> Result<(Occurrence, Option<Occurrence>), OutOfRange> {
        Ok((
            route.frame_at(self.from)?,
            self.to.map(|to| route.frame_at(to)).transpose()?,
        ))
    }

    /// Playback and reconstruction must clip both edges identically.
    fn frames(
        &self,
        route: &Route,
        (first, last): (Occurrence, Option<Occurrence>),
        repeat: i64,
        base: Quarters,
        index: usize,
    ) -> Result<Option<(Occurrence, Occurrence)>, OutOfRange> {
        let played = &self.clip.notes()[index];
        let begins = add(base, played.at)?;
        let on = route.frame_at(begins)?.max(first);
        let off = route.frame_at(add(begins, played.length)?)?;
        let missed = off <= first || last.is_some_and(|last| on >= last);
        if missed || !self.sounds(route, index, repeat, begins)? {
            return Ok(None);
        }
        let off = off.max(following(on)?);
        let off = last.map_or(off, |last| off.min(last));
        Ok(Some((on, off)))
    }

    /// Every note that starts or ends in a window, and perhaps some just
    /// outside, as the frames on which its key goes down and up.
    pub(crate) fn visit(
        &self,
        route: &Route,
        &Window { from, to, .. }: &Window,
        mut note: impl FnMut(Occurrence, Occurrence, &Note, Quarters) -> Result<(), OutOfRange>,
    ) -> Result<(), OutOfRange> {
        if self.clip.pitches == 0 {
            return Ok(());
        }
        let span = self.span(route)?;
        let origin = subtract(self.from, self.offset)?;
        let repeats = |beat: Quarters| turns(subtract(beat, origin)?, self.clip.length());
        // One earlier, because a note can end just after its own repeat does.
        let before = repeats(from)?.checked_sub(1).ok_or(OutOfRange)?.max(0);
        for repeat in before..=repeats(to)? {
            let base = add(origin, self.clip.length().times(repeat)?)?;
            for index in self
                .clip
                .indices(subtract(from, base)?, subtract(to, base)?)?
            {
                if let Some((on, off)) = self.frames(route, span, repeat, base, index)? {
                    note(on, off, &self.clip.notes()[index], base)?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn following(frame: Occurrence) -> Result<Occurrence, OutOfRange> {
    frame
        .get()
        .checked_add(1)
        .map(Occurrence::new)
        .ok_or(OutOfRange)
}
