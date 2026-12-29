use crate::{HistoryError, Lap, Loop, Occurrence, OutOfRange, Quarters, Repeat, TempoMap};

/// The way that a song is played: how fast, which part repeats, and from when.
/// Beats and frames count what has been played since the song's own start, so they
/// keep going up while it loops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    legs: Vec<Leg>,
}

/// A stretch over which the same part repeats, at the same tempos.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Leg {
    /// `None` for the first, which has always been under way.
    begins: Option<(Occurrence, Quarters)>,
    /// What was asked for.
    asked: Option<Loop>,
    /// The same, unless the song is already behind it and never comes back.
    repeat: Option<Repeat>,
    tempo: TempoMap,
    /// The pass that is under way where the leg begins.
    lap: Lap,
}

/// One time through the loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pass {
    /// `None` for the first, which begins with the song.
    pub from: Option<Quarters>,
    /// `None` if the song never comes back from it.
    pub to: Option<Quarters>,
    /// How much music has been repeated by then. A beat that is played less this
    /// is its place in the song.
    pub repeated: Quarters,
}

impl Leg {
    fn number(&self) -> Result<i64, OutOfRange> {
        i64::try_from(self.lap.number()).map_err(|_| OutOfRange)
    }

    fn looping(&self) -> Option<Loop> {
        self.repeat.map(|repeat| repeat.looping())
    }

    /// How often the song has come back since the leg began, by a beat of it.
    fn passes_by(&self, beat: Quarters) -> Result<i64, OutOfRange> {
        let Some(looping) = self.looping() else {
            return Ok(0);
        };
        let ends = looping.end().plus(self.lap.repeated())?;
        if beat < ends {
            return Ok(0);
        }
        let more = beat.minus(ends)?.whole_steps(looping.length()?)?;
        more.checked_add(1).ok_or(OutOfRange)
    }

    /// The pass that is played on a frame of it.
    fn lap_on(&self, occurrence: Occurrence) -> Result<Lap, OutOfRange> {
        match &self.repeat {
            Some(repeat) => self.lap.under_way(&self.tempo, repeat, occurrence),
            None => Ok(self.lap),
        }
    }
}

impl Route {
    /// The first pass runs from the start of the song to the end of the loop.
    ///
    /// # Errors
    /// The loop is shorter than a frame, or does not fit.
    pub fn new(tempo: TempoMap, looping: Option<Loop>) -> Result<Self, OutOfRange> {
        Self::starting(Occurrence::new(0), Quarters::ZERO, tempo, looping)
    }

    /// The same for a song that is at the beat `from` on the frame `started`.
    ///
    /// # Errors
    /// As for [`Route::new`].
    pub fn starting(
        started: Occurrence,
        from: Quarters,
        tempo: TempoMap,
        looping: Option<Loop>,
    ) -> Result<Self, OutOfRange> {
        let reached = looping.filter(|looping| from < looping.end());
        let first = Leg {
            begins: None,
            asked: looping,
            repeat: reached.map(|looping| tempo.repeat(looping)).transpose()?,
            lap: Lap::start(&tempo, started, from)?,
            tempo,
        };
        Ok(Self { legs: vec![first] })
    }

    /// A song that never comes back to anything.
    ///
    /// # Panics
    /// Never: a map is only made if the song can be played through.
    #[must_use]
    pub fn straight(tempo: TempoMap) -> Self {
        Self::new(tempo, None).expect("a map keeps to beats that fit")
    }

    /// The same from the start, with this part repeating.
    ///
    /// # Errors
    /// The loop is shorter than a frame, or does not fit.
    pub fn in_loop(&self, looping: Loop) -> Result<Self, OutOfRange> {
        Self::new(self.first_tempo().clone(), Some(looping))
    }

    /// Repeat another part from a frame on, or none. If the song is behind that
    /// part by then, it plays on to its end. A loop that ends on this very frame
    /// comes back once more. It replaces changes for this frame or later.
    ///
    /// # Errors
    /// It does not fit, or the loop is shorter than a frame. Nothing changes.
    pub fn change(&mut self, from: Occurrence, looping: Option<Loop>) -> Result<(), OutOfRange> {
        let tempo = self.tempo().clone();
        self.turn(from, tempo, looping).map_err(|_| OutOfRange)
    }

    /// Go by other tempos from a frame on. They have to be the same as before up to
    /// there, and if a ramp is under way, up to its end. It replaces changes for
    /// this frame or later.
    ///
    /// # Errors
    /// They are not, so it would change what has been played. Or it does not fit.
    /// Nothing changes.
    pub fn change_tempo(&mut self, from: Occurrence, tempo: TempoMap) -> Result<(), HistoryError> {
        self.turn(from, tempo, self.looping())
    }

    /// Both at once.
    ///
    /// # Errors
    /// As for [`Route::change_tempo`], or the loop is shorter than a frame. Nothing
    /// changes.
    pub fn turn(
        &mut self,
        from: Occurrence,
        tempo: TempoMap,
        asked: Option<Loop>,
    ) -> Result<(), HistoryError> {
        let before = |leg: &&Leg| leg.begins.is_none_or(|(before, _)| before < from);
        let kept = self.legs.iter().filter(before).count();
        let last = &self.legs[kept.checked_sub(1).ok_or(OutOfRange)?];
        let mut lap = last.lap_on(from)?;
        if !tempo.is_shared_with(&last.tempo) {
            let same = tempo.is_same_until(&last.tempo, &lap, from);
            let carried = same.then(|| lap.carried(&last.tempo, &tempo, from));
            lap = carried.flatten().ok_or(HistoryError::Late)?;
        }
        let place = lap.place_at(&tempo, from)?;
        let reached = asked.filter(|looping| place < looping.end());
        let leg = Leg {
            begins: Some((from, place.plus(lap.repeated())?)),
            asked,
            repeat: reached.map(|looping| tempo.repeat(looping)).transpose()?,
            tempo,
            lap,
        };
        self.legs.truncate(kept);
        self.legs.push(leg);
        Ok(())
    }

    /// The tempos after every change so far.
    ///
    /// # Panics
    /// Never: there is always a first leg.
    #[must_use]
    pub fn tempo(&self) -> &TempoMap {
        &self.legs.last().expect("there is always a first leg").tempo
    }

    /// The tempos that it started with.
    #[must_use]
    pub fn first_tempo(&self) -> &TempoMap {
        &self.legs[0].tempo
    }

    /// What repeats after every change so far.
    #[must_use]
    pub fn looping(&self) -> Option<Loop> {
        self.legs.last().and_then(|leg| leg.asked)
    }

    /// What repeated at first.
    #[must_use]
    pub fn first(&self) -> Option<Loop> {
        self.legs.first().and_then(|leg| leg.asked)
    }

    /// What repeats after every change since, in order.
    pub fn changes(&self) -> impl Iterator<Item = (Occurrence, Option<Loop>)> {
        self.turns().map(|(from, asked, _)| (from, asked))
    }

    /// The same with the tempos.
    pub fn turns(&self) -> impl Iterator<Item = (Occurrence, Option<Loop>, &TempoMap)> {
        let turned = |leg: &Leg| leg.begins.map(|(from, _)| from);
        let legs = self.legs.iter();
        legs.filter_map(move |leg| Some((turned(leg)?, leg.asked, &leg.tempo)))
    }

    /// Whether the song has never been asked to repeat anything.
    #[must_use]
    pub fn is_straight(&self) -> bool {
        self.legs.iter().all(|leg| leg.repeat.is_none())
    }

    /// The beat that is played on a frame, rounded down to a grain. It goes up with
    /// every frame.
    ///
    /// # Errors
    /// It does not fit.
    pub fn quarters_at(&self, occurrence: Occurrence) -> Result<Quarters, OutOfRange> {
        let leg = self.leg_on(occurrence)?;
        let lap = leg.lap_on(occurrence)?;
        let place = lap.place_at(&leg.tempo, occurrence)?;
        if lap.number() == 0 {
            return Ok(place);
        }
        place.plus(lap.repeated())
    }

    /// Quarter notes per minute on a frame, to the nearest step of speed.
    ///
    /// # Errors
    /// It does not fit.
    pub fn speed_at(&self, occurrence: Occurrence) -> Result<Quarters, OutOfRange> {
        let leg = self.leg_on(occurrence)?;
        let stretch = leg.lap_on(occurrence)?.stretch_at(&leg.tempo, occurrence)?;
        stretch.speed_at(crate::ProjectFrame::new(occurrence.get()))
    }

    /// The first frame at or after a beat that is played.
    ///
    /// # Errors
    /// It does not fit.
    pub fn frame_at(&self, beat: Quarters) -> Result<Occurrence, OutOfRange> {
        let leg = self.leg_by(beat)?;
        let passes = leg.passes_by(beat)?;
        let lap = match &leg.repeat {
            Some(repeat) if passes > 0 => {
                let passes = u64::try_from(passes).map_err(|_| OutOfRange)?;
                leg.lap.ahead(&leg.tempo, repeat, passes)?
            }
            _ => leg.lap,
        };
        if lap.number() == 0 {
            return lap.frame_at(&leg.tempo, beat);
        }
        lap.frame_at(&leg.tempo, beat.minus(lap.repeated())?)
    }

    /// The frame on which something began that is under way at the beat `now`, if it
    /// began on the beat `base` of the same part of the song. If the song has come back
    /// to a place in the middle of it, it is as far along there as it would be if it had
    /// been played from its start, so nothing of it may have been heard on that frame.
    ///
    /// # Errors
    /// It does not fit.
    pub fn began(&self, base: Quarters, now: Quarters) -> Result<Occurrence, OutOfRange> {
        let Pass { from, repeated, .. } = self.pass(self.pass_at(now)?)?;
        let Some(from) = from.filter(|&from| base < from) else {
            return self.frame_at(base);
        };
        let tempo = &self.leg_by(from)?.tempo;
        let frame = |beat: Quarters| tempo.frame_at(beat.minus(repeated)?);
        let along = frame(from)?.get().checked_sub(frame(base)?.get());
        let began = self
            .frame_at(from)?
            .get()
            .checked_sub(along.ok_or(OutOfRange)?);
        began.map(Occurrence::new).ok_or(OutOfRange)
    }

    /// The number of the pass that a beat is played in.
    ///
    /// # Errors
    /// It does not fit.
    pub fn pass_at(&self, beat: Quarters) -> Result<i64, OutOfRange> {
        let leg = self.leg_by(beat)?;
        let passes = leg.passes_by(beat)?;
        leg.number()?.checked_add(passes).ok_or(OutOfRange)
    }

    /// Earlier visits to the place played at this unrolled beat. Count
    /// each completed return only inside the part it brought back.
    ///
    /// # Errors
    /// The beat, place or number of visits does not fit.
    pub fn visits(&self, beat: Quarters) -> Result<i64, OutOfRange> {
        let mut pass = self.pass_at(beat)?;
        if pass == 0 {
            return Ok(0);
        }
        let place = beat.minus(self.pass(pass)?.repeated)?;
        let mut visits = 0_i64;
        for leg in self.legs.iter().rev() {
            let start = leg.number()?;
            if start >= pass {
                continue;
            }
            let region = leg.looping().ok_or(OutOfRange)?;
            if region.start() <= place && place < region.end() {
                let added = pass.checked_sub(start).ok_or(OutOfRange)?;
                visits = visits.checked_add(added).ok_or(OutOfRange)?;
            }
            pass = start;
            if pass == 0 {
                break;
            }
        }
        Ok(visits)
    }

    /// The clock for a recording. The next return can precede the end
    /// of a tempo stretch. The launch keeps counting through both.
    pub(crate) fn clock(
        &self,
        at: Occurrence,
    ) -> Result<(crate::Stretch, Quarters, Option<Occurrence>), OutOfRange> {
        // A long performance can have many changes behind it. Find
        // the current and next legs together, once per piece.
        let begun = self
            .legs
            .partition_point(|leg| leg.begins.is_none_or(|(from, _)| from <= at));
        let leg = &self.legs[begun.checked_sub(1).ok_or(OutOfRange)?];
        let lap = leg.lap_on(at)?;
        let stretch = lap.stretch_at(&leg.tempo, at)?;
        let back = leg
            .repeat
            .as_ref()
            .map(|repeat| lap.frame_at(&leg.tempo, repeat.looping().end()))
            .transpose()?;
        let next = self
            .legs
            .get(begun)
            .and_then(|leg| leg.begins)
            .map(|(from, _)| from);
        Ok((stretch, lap.repeated(), back.into_iter().chain(next).min()))
    }

    fn leg_on(&self, occurrence: Occurrence) -> Result<&Leg, OutOfRange> {
        let begun = |leg: &&Leg| leg.begins.is_none_or(|(from, _)| from <= occurrence);
        self.legs.iter().rev().find(begun).ok_or(OutOfRange)
    }

    fn leg_by(&self, beat: Quarters) -> Result<&Leg, OutOfRange> {
        let begun = |leg: &&Leg| leg.begins.is_none_or(|(_, at)| at <= beat);
        self.legs.iter().rev().find(begun).ok_or(OutOfRange)
    }

    /// When a pass begins and ends.
    ///
    /// # Errors
    /// It does not fit, or the song never gets there.
    pub fn pass(&self, number: i64) -> Result<Pass, OutOfRange> {
        self.pass_with_tempo(number).map(|(pass, _)| pass)
    }

    /// One pass and the tempos it played. An edit within a pass must agree
    /// with what has already played in it, so its last map covers the whole
    /// pass. An edit on a later pass has no such obligation.
    ///
    /// # Errors
    /// It does not fit, or the song never gets there.
    pub fn pass_with_tempo(&self, number: i64) -> Result<(Pass, &TempoMap), OutOfRange> {
        let (mut from, mut repeated) = (None, Quarters::ZERO);
        let leg_before = |last: i64| {
            let by_then = |leg: &&Leg| leg.number().is_ok_and(|begun| begun <= last);
            self.legs.iter().rev().find(by_then).ok_or(OutOfRange)
        };
        if number > 0 {
            // It begins in the last leg that began in a pass before it.
            let leg = leg_before(number.checked_sub(1).ok_or(OutOfRange)?)?;
            let more = number.checked_sub(leg.number()?);
            let (looping, more) = leg.looping().zip(more).ok_or(OutOfRange)?;
            let length = looping.length()?;
            repeated = leg.lap.repeated().plus(length.times(more)?)?;
            // The start of the loop, as often as it has come back to it.
            from = Some(looping.start().plus(repeated)?);
        }
        // It ends in the last leg that began before it was over.
        let last = leg_before(number)?;
        let to = last.looping().map(|looping| looping.end().plus(repeated));
        let pass = Pass {
            from,
            to: to.transpose()?,
            repeated,
        };
        Ok((pass, &last.tempo))
    }

    /// Where in the song a beat is that is played.
    ///
    /// # Errors
    /// It does not fit.
    pub fn place(&self, beat: Quarters) -> Result<Quarters, OutOfRange> {
        beat.minus(self.pass(self.pass_at(beat)?)?.repeated)
    }
}
