use crate::{
    Loop, Occurrence, OutOfRange, ProjectFrame, Quarters, Stretch, TempoMap,
    moment::{FRAME, on_frame},
};

/// The part of a song that repeats, worked out for its tempos. It is made ahead,
/// so that going around costs little.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repeat {
    looping: Loop,
    length: Quarters,
    /// How long a pass lasts.
    time: i128,
    /// The tempo at the start of the loop, as if the song were there at moment 0.
    back: Stretch,
    /// Which of the map's stretches comes after that one.
    after: usize,
    /// The one that is being played just before the end, and when it is over.
    last: usize,
    ends: i128,
    /// The song goes on at the steady tempo it had, so that nothing changes there.
    seamless: bool,
}

impl Repeat {
    pub(crate) fn new(map: &TempoMap, looping: Loop) -> Option<Self> {
        let length = looping.length().ok()?;
        let first = map.last_by(looping.start());
        let last = map.last(|stretch| stretch.beat < looping.end());
        let (into, out) = (map.stretches[first], map.stretches[last]);
        let mut repeat = Self {
            looping,
            length,
            time: 0,
            back: into.from(looping.start(), 0)?,
            after: first.checked_add(1)?,
            last,
            ends: out.reaches(looping.end())?,
            seamless: into.is_steady() && out.is_steady() && into.speed == out.speed,
        };
        repeat.time = if repeat.is_even() {
            repeat.back.reaches(looping.end())?
        } else if repeat.seamless {
            out.earlier(length)?
                .up_to(map.stretches.get(repeat.after))?
                .1
        } else {
            let (_, later) = repeat.back.up_to(map.stretches.get(repeat.after))?;
            repeat.ends.checked_add(later)?
        };
        (repeat.time >= FRAME).then_some(repeat)
    }

    #[must_use]
    pub const fn looping(&self) -> Loop {
        self.looping
    }

    /// The fewest frames a pass can last. One that ends between frames is
    /// sometimes a frame longer.
    #[must_use]
    pub fn shortest_pass(&self) -> u64 {
        u64::try_from(self.time >> 64).unwrap_or(0)
    }

    /// Whether the tempo is the same all the way round.
    const fn is_even(&self) -> bool {
        self.seamless && self.last < self.after
    }
}

/// One pass of a song that loops, and when each beat of it is played. Beats are
/// places in the song, and frames count what has been played.
///
/// It keeps the exact moment at which it began, so what a frame has left over at
/// the end of a pass goes into the next one. While nothing changes, it only
/// takes away the music that was repeated. It is only good for the map that it
/// was made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lap {
    number: u64,
    repeated: Quarters,
    first: Occurrence,
    /// The tempo that it begins with.
    opening: Stretch,
    /// Which of the map's stretches comes next, and how much later than there.
    after: usize,
    later: i128,
}

impl Lap {
    /// The first pass, which is at the beat `from` on the frame `started`.
    ///
    /// # Errors
    /// It does not fit.
    pub fn start(map: &TempoMap, started: Occurrence, from: Quarters) -> Result<Self, OutOfRange> {
        let (index, moment) = (map.last_by(from), on_frame(started.get()));
        // What comes before the song belongs to its first pass too.
        let (index, opening) = if from == Quarters::ZERO {
            (0, map.stretches[0].moved(moment))
        } else {
            (index, map.stretches[index].from(from, moment))
        };
        let lap = || {
            Self::open(
                map,
                opening?,
                index.checked_add(1)?,
                from,
                0,
                Quarters::ZERO,
            )
        };
        lap().ok_or(OutOfRange)
    }

    /// The pass that comes after this one. A loop that has changed holds from the
    /// end of the pass under way, which has to be behind it.
    ///
    /// # Errors
    /// It does not fit.
    pub fn next(&self, map: &TempoMap, repeat: &Repeat) -> Result<Self, OutOfRange> {
        self.after_this(map, repeat).ok_or(OutOfRange)
    }

    /// The pass that comes `count` passes later, however many those are.
    ///
    /// # Errors
    /// It does not fit.
    pub fn ahead(&self, map: &TempoMap, repeat: &Repeat, count: u64) -> Result<Self, OutOfRange> {
        let mut lap = *self;
        // This one and the next can be unlike the rest, which are all the same.
        for _ in 0..count.min(2) {
            lap = lap.next(map, repeat)?;
        }
        match count.saturating_sub(2) {
            0 => Ok(lap),
            more => lap.further(map, repeat, more).ok_or(OutOfRange),
        }
    }

    /// The pass that is being played on a frame, this one or a later one.
    ///
    /// # Errors
    /// It does not fit.
    pub fn under_way(
        &self,
        map: &TempoMap,
        repeat: &Repeat,
        occurrence: Occurrence,
    ) -> Result<Self, OutOfRange> {
        let mut lap = *self;
        for _ in 0..2 {
            let next = lap.next(map, repeat)?;
            if next.first > occurrence {
                return Ok(lap);
            }
            lap = next;
        }
        let since = on_frame(occurrence.get()).checked_sub(on_frame(lap.first.get()));
        let more = since.and_then(|since| since.checked_div(repeat.time));
        let more = u64::try_from(more.ok_or(OutOfRange)?).map_err(|_| OutOfRange)?;
        // One less, because it is rounded. The last steps are looked at.
        lap = lap
            .further(map, repeat, more.saturating_sub(1))
            .ok_or(OutOfRange)?;
        loop {
            let next = lap.next(map, repeat)?;
            if next.first > occurrence {
                return Ok(lap);
            }
            lap = next;
        }
    }

    /// How many times the loop had wrapped by then.
    #[must_use]
    pub const fn number(&self) -> u64 {
        self.number
    }

    /// How much music has been repeated by then. A place in the song and this
    /// together are the beat that is played.
    #[must_use]
    pub const fn repeated(&self) -> Quarters {
        self.repeated
    }

    #[must_use]
    pub const fn first(&self) -> Occurrence {
        self.first
    }

    /// The tempo around a frame of this pass. It ends where the tempo changes,
    /// and does not know where the pass does. It can have begun in the one before.
    ///
    /// # Errors
    /// It does not fit.
    pub fn stretch_at(
        &self,
        map: &TempoMap,
        occurrence: Occurrence,
    ) -> Result<Stretch, OutOfRange> {
        let now = on_frame(occurrence.get()).checked_sub(self.later);
        let now = now.ok_or(OutOfRange)?;
        self.last(map, |stretch| stretch.moment <= now)
            .ok_or(OutOfRange)
    }

    /// Where in the song a frame of this pass is.
    ///
    /// # Errors
    /// It does not fit.
    pub fn place_at(&self, map: &TempoMap, occurrence: Occurrence) -> Result<Quarters, OutOfRange> {
        let frame = ProjectFrame::new(occurrence.get());
        self.stretch_at(map, occurrence)?.quarters_at(frame)
    }

    /// The first frame of this pass at or after a place in the song.
    ///
    /// # Errors
    /// It does not fit.
    pub fn frame_at(&self, map: &TempoMap, place: Quarters) -> Result<Occurrence, OutOfRange> {
        let stretch = self.last(map, |stretch| stretch.beat <= place);
        let frame = stretch.ok_or(OutOfRange)?.frame_at(place)?;
        let frame = Occurrence::new(frame.get());
        Ok(if self.number == 0 {
            frame
        } else {
            frame.max(self.first)
        })
    }

    /// The last stretch of this pass that has begun by some measure.
    fn last(&self, map: &TempoMap, begun: impl Fn(&Stretch) -> bool) -> Option<Stretch> {
        let rest = map.stretches.get(self.after..)?;
        match rest.partition_point(begun).checked_sub(1) {
            Some(last) => rest[last].moved(self.later),
            None => Some(self.opening),
        }
    }

    /// Which of the map's stretches is under way on a frame of this pass.
    pub(crate) fn index_at(&self, map: &TempoMap, occurrence: Occurrence) -> Option<usize> {
        let now = on_frame(occurrence.get()).checked_sub(self.later)?;
        let rest = map.stretches.get(self.after..)?;
        let begun = rest.partition_point(|stretch| stretch.moment <= now);
        self.after.checked_add(begun)?.checked_sub(1)
    }

    /// The same pass by another map, which has to have the stretch that is under way
    /// on a frame in the same place, and no other before the frame. It looks at
    /// nothing else, so that the audio thread can ask for it.
    pub(crate) fn carried(
        &self,
        map: &TempoMap,
        other: &TempoMap,
        occurrence: Occurrence,
    ) -> Option<Self> {
        let index = self.index_at(map, occurrence)?;
        let (ours, theirs) = (map.stretches.get(index)?, other.stretches.get(index)?);
        if !ours.begins_like(theirs) {
            return None;
        }
        let after = other.stretches.get(index.checked_add(1)?);
        let lap = if index >= self.after {
            *self
        } else {
            // It is still in the stretch that it began with, whose end is another one.
            let (opening, later) = self.opening.up_to(after)?;
            Self {
                opening,
                later,
                ..*self
            }
        };
        let comes = after.map(|next| next.moment.checked_add(lap.later));
        let is_later = |comes: Option<i128>| comes >= Some(on_frame(occurrence.get()));
        comes.is_none_or(is_later).then_some(lap)
    }

    fn after_this(&self, map: &TempoMap, repeat: &Repeat) -> Option<Self> {
        let goes_on = repeat.last < self.after;
        let last = if goes_on {
            self.opening
        } else {
            map.stretches.get(repeat.last)?.moved(self.later)?
        };
        let opening = if repeat.seamless {
            last.earlier(repeat.length)?
        } else {
            let ends = if goes_on && last.is_steady() {
                last.reaches(repeat.looping.end())?
            } else {
                repeat.ends.checked_add(self.later)?
            };
            repeat.back.moved(ends)?
        };
        self.with(map, repeat, opening, 1)
    }

    /// The same for many passes at once, all of which are the same length.
    fn further(&self, map: &TempoMap, repeat: &Repeat, count: u64) -> Option<Self> {
        let opening = if repeat.is_even() {
            let repeated = repeat.length.times(i64::try_from(count).ok()?).ok()?;
            self.opening.earlier(repeated)?
        } else {
            self.opening.moved(repeat.time.checked_mul(count.into())?)?
        };
        self.with(map, repeat, opening, count)
    }

    fn with(&self, map: &TempoMap, repeat: &Repeat, opening: Stretch, more: u64) -> Option<Self> {
        let repeated = repeat.length.times(i64::try_from(more).ok()?).ok()?;
        Self::open(
            map,
            opening,
            repeat.after,
            repeat.looping.start(),
            self.number.checked_add(more)?,
            self.repeated.plus(repeated).ok()?,
        )
    }

    fn open(
        map: &TempoMap,
        opening: Stretch,
        after: usize,
        from: Quarters,
        number: u64,
        repeated: Quarters,
    ) -> Option<Self> {
        let (opening, later) = opening.up_to(map.stretches.get(after))?;
        let first = opening.frame_at(from).ok()?;
        Some(Self {
            number,
            repeated,
            first: Occurrence::new(first.get()),
            opening,
            after,
            later,
        })
    }
}
