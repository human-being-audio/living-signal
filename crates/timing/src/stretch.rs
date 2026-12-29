use crate::{
    OutOfRange, ProjectFrame, Quarters,
    climb::{climbed, share},
    moment::{FRAME, PART, REACH, first_frame, fixed, last_before, on_frame},
    tempo::common_divisor,
};

/// How many steps of speed there are to one quarter note a minute. Whole steps
/// cover every thousandth, and a half, a third, a quarter, a sixth, a seventh, an
/// eighth and a ninth of each.
pub(crate) const SPEEDS: i64 = 1_008_000;

/// The longest a ramp can last. Its numbers fit up to here.
const LONGEST: i128 = FRAME << 33;

/// A run of frames with one tempo, or with one that changes by the same amount
/// on every frame. It answers for itself, without the map it is from.
///
/// Its beats are counted in grains. One grain is what the smallest step of speed
/// covers in one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stretch {
    /// Where in the song it begins, exactly.
    pub(crate) beat: Quarters,
    /// When it gets there, which can be between two frames.
    pub(crate) moment: i128,
    /// When the next one begins.
    until: Option<i128>,
    /// Grains a frame where its ramp begins.
    pub(crate) speed: i64,
    /// Half of what the speed gains on every frame, in 2^64ths of a grain.
    bend: i128,
    /// How much of its ramp was spent when it began.
    spent: i128,
    /// Grains in a quarter note.
    quarter: i64,
}

/// Exactly how many grains lie between two beats: `whole + rest / per`.
struct Apart {
    whole: i128,
    rest: i128,
    per: i128,
}

impl Apart {
    /// Whole grains, and 2^64ths rounded down.
    fn exactly(&self) -> Option<(i128, i128)> {
        Some((self.whole, fixed(self.rest, self.per)?))
    }

    fn rounded_up(&self) -> Option<i128> {
        self.whole.checked_add(i128::from(self.rest > 0))
    }

    /// How long they take at `speed / count` grains a frame, rounded down.
    fn time(&self, count: i128, speed: i128) -> Option<i128> {
        let whole = self.whole.checked_mul(count)?;
        let left = whole.checked_rem_euclid(speed)?.checked_mul(self.per)?;
        let left = left.checked_add(self.rest.checked_mul(count)?)?;
        let part = fixed(left, speed.checked_mul(self.per)?)?;
        let frames = whole.checked_div_euclid(speed)?;
        frames.checked_mul(FRAME)?.checked_add(part)
    }
}

impl Stretch {
    pub(crate) const fn steady(quarter: i64, beat: Quarters, moment: i128, speed: i64) -> Self {
        Self {
            beat,
            moment,
            until: None,
            speed,
            bend: 0,
            spent: 0,
            quarter,
        }
    }

    /// Whether the speed is the same all along.
    #[must_use]
    pub const fn is_steady(self) -> bool {
        self.bend == 0
    }

    /// Whether another one is the same, apart from when it ends if it is steady.
    pub(crate) fn begins_like(&self, other: &Self) -> bool {
        let until = if self.is_steady() {
            self.until
        } else {
            other.until
        };
        *self == Self { until, ..*other }
    }

    /// A steady one at the speed and from the beat of a frame, for a song that does
    /// not roll.
    pub(crate) fn resting_at(self, frame: ProjectFrame) -> Option<Self> {
        let beat = self.quarters_at(frame).ok()?;
        let speed = i64::try_from(self.steps_at(frame)?).ok()?;
        Some(Self::steady(self.quarter, beat, 0, speed))
    }

    /// The same beginning, from where it changes evenly over time until it goes
    /// at `speed` on `beat`. `None` if that takes too long.
    pub(crate) fn toward(self, beat: Quarters, speed: i64) -> Option<Self> {
        let apart = self.apart(beat)?;
        let (from, to) = (i128::from(self.speed), i128::from(speed));
        let lasts = apart.time(2, from.checked_add(to)?)?;
        if lasts > LONGEST {
            return None;
        }
        // Nothing can be told of what is over in less than a grain.
        let bend = if apart.whole == 0 {
            0
        } else {
            // The square of the speed grows evenly with the beat. Rounding it up
            // never makes the song late, so a beat on a whole frame stays there.
            let gained = from.checked_mul(from)?.checked_sub(to.checked_mul(to)?)?;
            let grains = apart
                .whole
                .checked_mul(apart.per)?
                .checked_add(apart.rest)?;
            fixed(gained.checked_mul(apart.per)?, grains.checked_mul(4)?)?.checked_neg()?
        };
        let until = self.moment.checked_add(lasts);
        Some(Self {
            until,
            bend,
            ..self
        })
    }

    /// The same, a little earlier or later.
    pub(crate) fn moved(self, by: i128) -> Option<Self> {
        let within = |moment: i128| {
            let moment = moment.checked_add(by)?;
            (-REACH..=REACH).contains(&moment).then_some(moment)
        };
        let until = match self.until {
            Some(until) => Some(within(until)?),
            None => None,
        };
        let moment = within(self.moment)?;
        Some(Self {
            moment,
            until,
            ..self
        })
    }

    /// The rest of it from one of its beats on, as if the song came there at this
    /// moment. A steady one does not know how long that lasts.
    pub(crate) fn from(self, beat: Quarters, moment: i128) -> Option<Self> {
        let begun = Self {
            beat,
            moment,
            until: None,
            ..self
        };
        if self.is_steady() {
            return Some(begun);
        }
        let there = self.apart(beat)?.exactly()?;
        let comes = if there > (0, 0) {
            last_before(self.lasts()?, |since| self.climb(since) < there).checked_add(1)?
        } else {
            0
        };
        Some(Self {
            until: Some(moment.checked_add(self.lasts()?.checked_sub(comes)?)?),
            spent: self.spent.checked_add(comes)?,
            ..begun
        })
    }

    /// The same steady tempo, as if it had come to its beat this much music
    /// earlier in the song.
    pub(crate) fn earlier(self, music: Quarters) -> Option<Self> {
        let beat = self.beat.minus(music).ok()?;
        Some(Self { beat, ..self })
    }

    /// The same until another stretch follows, and how much later than its own
    /// moment that one then begins.
    pub(crate) fn up_to(self, next: Option<&Self>) -> Option<(Self, i128)> {
        let Some(next) = next else {
            return Some((self.lasting(None), 0));
        };
        let until = if self.is_steady() {
            self.reaches(next.beat)?
        } else {
            self.until?
        };
        let later = until.checked_sub(next.moment)?;
        Some((self.lasting(Some(until)), later))
    }

    pub(crate) const fn lasting(self, until: Option<i128>) -> Self {
        Self { until, ..self }
    }

    /// When the song comes to a beat of this stretch, rounded down.
    pub(crate) fn reaches(self, beat: Quarters) -> Option<i128> {
        let apart = self.apart(beat)?;
        let since = if self.is_steady() {
            apart.time(1, self.speed.into())?
        } else {
            let there = apart.exactly()?;
            last_before(self.lasts()?, |since| self.climb(since) <= there)
        };
        self.moment.checked_add(since)
    }

    fn lasts(self) -> Option<i128> {
        self.until?.checked_sub(self.moment)
    }

    #[must_use]
    pub fn sample_rate(self) -> u32 {
        // It is what a quarter note was made from.
        let rate = self.quarter.checked_div(SPEEDS.saturating_mul(60));
        rate.and_then(|rate| u32::try_from(rate).ok())
            .unwrap_or_default()
    }

    /// The first frame of it. The stretch that a song begins with also answers for
    /// the frames before that.
    ///
    /// # Panics
    /// Never: no moment is out of reach.
    #[must_use]
    pub fn first(self) -> ProjectFrame {
        let first = first_frame(self.moment);
        ProjectFrame::new(first.expect("moments stay in reach"))
    }

    /// The first frame after it, or `None` if it goes on for good.
    ///
    /// # Panics
    /// Never: no moment is out of reach.
    #[must_use]
    pub fn end(self) -> Option<ProjectFrame> {
        let end = self.until.map(first_frame);
        end.map(|end| ProjectFrame::new(end.expect("moments stay in reach")))
    }

    /// The same, with its frames counted from another one.
    ///
    /// # Errors
    /// It is too far away from there.
    pub fn counted_from(self, frame: ProjectFrame) -> Result<Self, OutOfRange> {
        let by = on_frame(frame.get()).checked_neg();
        by.and_then(|by| self.moved(by)).ok_or(OutOfRange)
    }

    /// The beat of a frame, rounded down to a grain from the stretch's own first
    /// beat.
    ///
    /// # Errors
    /// The tempo changes along the stretch and the frame is not in it, or the
    /// beat does not fit.
    pub fn quarters_at(self, frame: ProjectFrame) -> Result<Quarters, OutOfRange> {
        let beat = || {
            let (grains, _) = self.climb(self.since(frame)?);
            let ((top, bottom), quarter) = (self.beat.ratio(), i128::from(self.quarter));
            let top = top.checked_mul(quarter)?;
            let top = top.checked_add(grains.checked_mul(bottom)?)?;
            Some(Quarters::reduced(top, bottom.checked_mul(quarter)?))
        };
        beat().ok_or(OutOfRange)
    }

    /// Distance from a beat in fixed quarters, and the first two
    /// coefficients of the clock in fixed grains. Keep the fraction
    /// below a grain that `quarters_at` deliberately discards.
    pub(crate) fn motion(self, at: ProjectFrame, from: Quarters) -> Option<(i128, i128, i128)> {
        let since = self.since(at)?;
        let (whole, part) = self.climb(since);
        let quarter = i128::from(self.quarter);
        let fraction = whole
            .rem_euclid(quarter)
            .checked_mul(FRAME)?
            .checked_add(part)?;
        let played = whole
            .div_euclid(quarter)
            .checked_mul(FRAME)?
            .checked_add(fraction.checked_div(quarter)?)?;
        let (top, bottom) = self.beat.minus(from).ok()?.ratio();
        let position = fixed(top, bottom)?.checked_add(played)?;
        let passed = self.spent.checked_add(since)?;
        let gain = self.bend.checked_mul(2)?;
        let speed = i128::from(self.speed)
            .checked_mul(FRAME)?
            .checked_add(gain.checked_mul(passed >> 64)?)?
            .checked_add(share(gain, passed & PART))?;
        Some((position, speed, self.bend))
    }

    pub(crate) const fn grains(self) -> i64 {
        self.quarter
    }

    /// The first frame whose beat is this one or later. If the stretch is over
    /// before that, the first frame after it.
    ///
    /// # Errors
    /// That frame does not fit.
    pub fn frame_at(self, position: Quarters) -> Result<ProjectFrame, OutOfRange> {
        let frame = || {
            let grains = self.apart(position)?.rounded_up()?;
            let first = first_frame(self.moment)?;
            let part = on_frame(first).checked_sub(self.moment)?;
            let end = match self.until {
                Some(until) => first_frame(until)?,
                None => i64::MAX,
            };
            let frames = if self.is_steady() {
                let missing = grains.checked_sub(self.climb(part).0)?;
                // Rounding the negated value down rounds the value itself up.
                let up = missing.checked_neg()?.checked_div_euclid(self.speed.into());
                i64::try_from(up?.checked_neg()?).ok()?
            } else if grains <= 0 {
                0
            } else {
                let frames = end.checked_sub(first)?;
                let short = |frame: i64| {
                    let since = on_frame(frame).checked_add(part);
                    since.is_some_and(|since| self.climb(since).0 < grains)
                };
                first_that_is_not(frames, short)
            };
            Some(first.checked_add(frames)?.min(end))
        };
        frame().map(ProjectFrame::new).ok_or(OutOfRange)
    }

    /// Quarter notes per minute on a frame, to the nearest step of speed.
    ///
    /// # Errors
    /// The tempo changes along the stretch and the frame is not in it.
    pub fn speed_at(self, frame: ProjectFrame) -> Result<Quarters, OutOfRange> {
        let speed = self.steps_at(frame).ok_or(OutOfRange)?;
        Ok(Quarters::reduced(speed, SPEEDS.into()))
    }

    /// The same in steps, which are grains a frame.
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "within a ramp, twice its bend times its frames is a speed"
    )]
    fn steps_at(self, frame: ProjectFrame) -> Option<i128> {
        let since = self.since(frame)?;
        let gained = if self.is_steady() {
            0
        } else {
            let (gain, since) = (2 * self.bend, self.spent + since);
            (gain * (since >> 64) + share(gain, since & PART) + FRAME / 2) >> 64
        };
        Some(i128::from(self.speed) + gained)
    }

    /// How many frames some music would take if the speed of this frame stayed as
    /// it is, rounded up to a whole one.
    ///
    /// # Errors
    /// As for [`Stretch::speed_at`], or it does not fit.
    pub fn frames_for(self, music: Quarters, frame: ProjectFrame) -> Result<i64, OutOfRange> {
        let frames = || {
            let (top, bottom) = music.ratio();
            let grains = top.checked_mul(self.quarter.into())?;
            let per = bottom.checked_mul(self.steps_at(frame)?)?;
            // Rounding the negated value down rounds the value itself up.
            let up = grains.checked_neg()?.checked_div_euclid(per)?;
            i64::try_from(up.checked_neg()?).ok()
        };
        frames().ok_or(OutOfRange)
    }

    /// How many quarter notes per minute are gained on every frame. It is for
    /// plugins that want to know, and nothing is worked out from it.
    #[must_use]
    #[expect(clippy::cast_precision_loss, reason = "a plugin takes no more")]
    pub fn speed_change(self) -> f64 {
        self.bend as f64 / FRAME as f64 * 2.0 / SPEEDS as f64
    }

    /// How long it has gone on by a frame that it can answer for.
    fn since(self, frame: ProjectFrame) -> Option<i128> {
        let since = on_frame(frame.get()).checked_sub(self.moment)?;
        let known = self.is_steady() || (0..self.lasts()?).contains(&since);
        known.then_some(since)
    }

    /// How many grains it gets in some time: whole ones, and 2^64ths rounded
    /// down.
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "both are places in one ramp, and the second is not the later one"
    )]
    fn climb(self, since: i128) -> (i128, i128) {
        if self.spent == 0 {
            return climbed(self.speed, self.bend, since);
        }
        let (whole, rest) = climbed(self.speed, self.bend, self.spent + since);
        let (before, less) = climbed(self.speed, self.bend, self.spent);
        let rest = rest - less;
        (whole - before + (rest >> 64), rest & PART)
    }

    /// How far a beat is from where it begins.
    fn apart(self, beat: Quarters) -> Option<Apart> {
        let ((from, below), (to, under)) = (self.beat.ratio(), beat.ratio());
        let quarter = i128::from(self.quarter);
        let apart = |shared: i128| {
            let (below, under) = (below.checked_div(shared)?, under.checked_div(shared)?);
            let to = to.checked_mul(below)?;
            let beats = to.checked_sub(from.checked_mul(under)?)?;
            let per = below.checked_mul(under)?.checked_mul(shared)?;
            let grains = beats.checked_rem_euclid(per)?.checked_mul(quarter)?;
            let whole = beats.checked_div_euclid(per)?.checked_mul(quarter)?;
            Some(Apart {
                whole: whole.checked_add(grains.checked_div(per)?)?,
                rest: grains.checked_rem(per)?,
                per,
            })
        };
        // Most fractions are short enough to do without what they share.
        apart(1).or_else(|| {
            let shared = common_divisor(below.unsigned_abs(), under.unsigned_abs());
            apart(i128::try_from(shared).ok()?)
        })
    }
}

/// The first number below `end` that is not `short`, or `end` if all are.
fn first_that_is_not(end: i64, short: impl Fn(i64) -> bool) -> i64 {
    let (mut from, mut to) = (0, end);
    while from < to {
        let middle = i64::midpoint(from, to);
        if short(middle) {
            from = middle.saturating_add(1);
        } else {
            to = middle;
        }
    }
    from
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rest_of_a_ramp_goes_on_as_the_whole_did() {
        let quarter = SPEEDS * 60 * 44_100;
        let [beat, end] = [(16, 11), (4, 1)].map(|(top, bottom)| Quarters::reduced(top, bottom));
        for (from, to) in [(60, 240), (999, 1)] {
            let ramp = Stretch::steady(quarter, Quarters::ZERO, 0, from * SPEEDS);
            let ramp = ramp.toward(end, to * SPEEDS).unwrap();
            let moment = 77 * FRAME + 5;
            assert_eq!(ramp.from(Quarters::ZERO, 0), Some(ramp), "all of it");
            let rest = ramp.from(beat, moment).unwrap();
            assert_eq!((rest.beat, rest.moment), (beat, moment));
            assert_eq!(rest.spent + rest.lasts().unwrap(), ramp.lasts().unwrap());
            // It begins at the first moment that is on the beat or after it.
            let there = ramp.apart(beat).unwrap().exactly().unwrap();
            assert!(ramp.climb(rest.spent) >= there && ramp.climb(rest.spent - 1) < there);
            let whole = |(grains, rest): (i128, i128)| (grains << 64) + rest;
            for part in 0..=10_000 {
                let since = rest.lasts().unwrap() / 10_000 * part;
                let gained = whole(ramp.climb(rest.spent + since)) - whole(ramp.climb(rest.spent));
                let climbed = rest.climb(since);
                assert_eq!(whole(climbed), gained, "after {since}");
                assert!((0..FRAME).contains(&climbed.1), "after {since}");
            }
        }
    }
}
