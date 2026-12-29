use std::{error::Error, fmt, sync::Arc};

use crate::{
    Lap, Loop, Occurrence, OutOfRange, ProjectFrame, Quarters, Repeat, Stretch, Tempo,
    moment::{FRAME, REACH, on_frame},
    stretch::SPEEDS,
};

/// The slowest and the fastest that a song can go, in quarter notes per minute.
const SLOWEST: i128 = 1;
const FASTEST: i128 = 1_000;

/// The highest sample rate a map works at.
const HIGHEST_RATE: u32 = 1 << 20;

/// The finest fraction of a beat that a point can be on.
const FINEST: i128 = 1 << 16;

/// What the tempo does from one point to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    Hold,
    /// Change by the same amount on every frame until the next point's speed is
    /// reached there. After the last point there is nothing to reach, so it holds.
    Ramp,
}

/// A place in the song from which on the tempo is another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TempoPoint {
    pub at: Quarters,
    /// Quarter notes per minute.
    pub speed: Quarters,
    pub curve: Curve,
}

/// Why a song could not be played at these tempos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempoError {
    SampleRate,
    /// No point is on beat 0, where the song begins.
    NoStart,
    /// It comes before the point that it follows.
    Order {
        point: usize,
    },
    /// It is slower than 1, faster than 1,000, or no whole number of the steps
    /// that speeds are kept in.
    Speed {
        point: usize,
    },
    /// Its beat is a fraction with more than 65,536 parts.
    TooFine {
        point: usize,
    },
    /// The ramp from it lasts more than 2^33 frames.
    RampTooLong {
        point: usize,
    },
    /// It is more than 2^62 frames into the song.
    TooFar {
        point: usize,
    },
}

impl fmt::Display for TempoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SampleRate => f.write_str("no tempo can be kept at this sample rate"),
            Self::NoStart => f.write_str("the song has no tempo on its first beat"),
            Self::Order { point } => write!(f, "tempo point {point} comes before the last one"),
            Self::Speed { point } => write!(f, "the speed of tempo point {point} cannot be kept"),
            Self::TooFine { point } => write!(f, "the beat of tempo point {point} is too fine"),
            Self::RampTooLong { point } => {
                write!(f, "the ramp from tempo point {point} is too long")
            }
            Self::TooFar { point } => write!(f, "tempo point {point} is too far into the song"),
        }
    }
}

impl Error for TempoError {}

/// Every tempo of a song at one sample rate, and with it when every beat is
/// played. A clone shares it, and neither that nor asking it anything allocates.
///
/// A change of tempo can fall between two frames, and is kept to 2^64ths of one.
/// A frame's own beat is rounded down to a grain, which is less than a millionth
/// of what the frame holds. Each is worked out from the last point before it,
/// never from another frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TempoMap {
    sample_rate: u32,
    points: Arc<[TempoPoint]>,
    /// In time order. The first is steady and also covers what comes before the
    /// song. A point that changes nothing has none of its own.
    pub(crate) stretches: Arc<[Stretch]>,
}

impl TempoMap {
    /// Several points can be on one beat, and then the last of them holds from
    /// there. The one before it can be what a ramp was going to.
    ///
    /// # Errors
    /// What is wrong, and with which point.
    pub fn new(sample_rate: u32, points: Vec<TempoPoint>) -> Result<Self, TempoError> {
        if !(1..=HIGHEST_RATE).contains(&sample_rate) {
            return Err(TempoError::SampleRate);
        }
        let speeds = check(&points)?;
        let stretches = stretches(quarter(sample_rate), &points, &speeds)?;
        Ok(Self {
            sample_rate,
            points: points.into(),
            stretches: stretches.into(),
        })
    }

    /// The same tempo all the time.
    ///
    /// # Errors
    /// The sample rate or the speed is not one that a map can keep.
    pub fn steady(tempo: Tempo) -> Result<Self, TempoError> {
        let point = TempoPoint {
            at: Quarters::ZERO,
            speed: tempo.speed(),
            curve: Curve::Hold,
        };
        Self::new(tempo.sample_rate(), vec![point])
    }

    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The points that it was made from.
    #[must_use]
    pub fn points(&self) -> &[TempoPoint] {
        &self.points
    }

    /// The tempo around a frame. Whoever works through a block can look this up
    /// once and ask it for everything up to its end.
    #[must_use]
    pub fn stretch_at(&self, frame: ProjectFrame) -> Stretch {
        let now = on_frame(frame.get());
        self.stretches[self.last(|stretch| stretch.moment <= now)]
    }

    /// The beat of a frame, rounded down to a grain.
    ///
    /// # Panics
    /// Never: a map is only made if every frame has a beat.
    #[must_use]
    pub fn quarters_at(&self, frame: ProjectFrame) -> Quarters {
        let beat = self.stretch_at(frame).quarters_at(frame);
        beat.expect("a map keeps to beats that fit")
    }

    /// The first frame at or after a musical position.
    ///
    /// # Errors
    /// That frame does not fit, or the position is finer than any needs to be.
    pub fn frame_at(&self, position: Quarters) -> Result<ProjectFrame, OutOfRange> {
        self.stretches[self.last_by(position)].frame_at(position)
    }

    /// Quarter notes per minute on a frame. In a ramp that is to the nearest step
    /// of speed.
    ///
    /// # Panics
    /// Never: the frame is in the stretch that is found for it.
    #[must_use]
    pub fn speed_at(&self, frame: ProjectFrame) -> Quarters {
        let speed = self.stretch_at(frame).speed_at(frame);
        speed.expect("a stretch knows its own frames")
    }

    /// When a place in the song comes if it is played through from its first beat, in
    /// seconds. It is for plugins that want to know, and nothing is worked out from
    /// it.
    #[must_use]
    #[expect(clippy::cast_precision_loss, reason = "a plugin takes no more")]
    pub fn seconds_at(&self, place: Quarters) -> f64 {
        let frames = |moment: i128| moment as f64 / FRAME as f64;
        let seconds = |moment: i128| frames(moment) / f64::from(self.sample_rate);
        let number = |beat: Quarters| beat.ratio().0 as f64 / beat.ratio().1 as f64;
        let stretch = self.stretches[self.last_by(place)];
        let since = match (stretch.is_steady(), place.minus(stretch.beat)) {
            (true, Ok(since)) => number(since) * 60.0 / (stretch.speed as f64 / SPEEDS as f64),
            _ => stretch
                .reaches(place)
                .map_or(0.0, |comes| seconds(comes.saturating_sub(stretch.moment))),
        };
        seconds(stretch.moment) + since
    }

    /// The slowest that any point has it go, in quarter notes per minute.
    ///
    /// # Panics
    /// Never: a map has at least one point.
    #[must_use]
    pub fn slowest(&self) -> Quarters {
        let speeds = self.points.iter().map(|point| point.speed);
        speeds.min().expect("a map has at least one point")
    }

    /// Whether both play the same up to a place in the song and at it, so that one can
    /// take over from the other anywhere before.
    #[must_use]
    pub fn agrees_until(&self, other: &Self, place: Quarters) -> bool {
        let last = self.last_by(place);
        let same = || {
            let (ours, theirs) = (self.stretches.get(..=last)?, other.stretches.get(..=last)?);
            let (our_last, ours) = ours.split_last()?;
            let (their_last, theirs) = theirs.split_last()?;
            Some(ours == theirs && our_last.begins_like(their_last))
        };
        let same = self.sample_rate == other.sample_rate && same() == Some(true);
        same && other.last_by(place) == last
    }

    /// Whether both are clones of one map.
    pub(crate) fn is_shared_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.stretches, &other.stretches)
    }

    /// Whether another map has the same tempos up to a frame, in a pass of its own.
    /// The stretch that is under way there can still end differently.
    pub(crate) fn is_same_until(&self, other: &Self, lap: &Lap, frame: Occurrence) -> bool {
        let same = || {
            let last = lap.index_at(other, frame)?;
            let (ours, theirs) = (self.stretches.get(..=last)?, other.stretches.get(..=last)?);
            let (our_last, ours) = ours.split_last()?;
            let (their_last, theirs) = theirs.split_last()?;
            Some(ours == theirs && our_last.begins_like(their_last))
        };
        self.sample_rate == other.sample_rate && same() == Some(true)
    }

    /// Get ready to repeat a part of the song. It is only good for this map.
    ///
    /// # Errors
    /// A pass would be shorter than a frame, or does not fit.
    pub fn repeat(&self, looping: Loop) -> Result<Repeat, OutOfRange> {
        Repeat::new(self, looping).ok_or(OutOfRange)
    }

    /// The last stretch that begins on a beat or before it.
    pub(crate) fn last_by(&self, beat: Quarters) -> usize {
        self.last(|stretch| stretch.beat <= beat)
    }

    /// The last stretch for which this holds, or the first if it never does.
    pub(crate) fn last(&self, begun: impl Fn(&Stretch) -> bool) -> usize {
        self.stretches.partition_point(begun).saturating_sub(1)
    }
}

/// Grains in a quarter note. A step of speed is a grain a frame.
fn quarter(sample_rate: u32) -> i64 {
    SPEEDS.saturating_mul(60).saturating_mul(sample_rate.into())
}

/// The speed of every point in steps, if all of them make sense.
fn check(points: &[TempoPoint]) -> Result<Vec<i64>, TempoError> {
    if points
        .first()
        .is_none_or(|first| first.at != Quarters::ZERO)
    {
        return Err(TempoError::NoStart);
    }
    let mut before = Quarters::ZERO;
    let speed = |(point, here): (usize, &TempoPoint)| {
        if here.at < before {
            return Err(TempoError::Order { point });
        }
        before = here.at;
        if here.at.ratio().1 > FINEST {
            return Err(TempoError::TooFine { point });
        }
        steps(here.speed).ok_or(TempoError::Speed { point })
    };
    points.iter().enumerate().map(speed).collect()
}

fn steps(speed: Quarters) -> Option<i64> {
    let (beats, minutes) = speed.ratio();
    let steps = beats.checked_mul(SPEEDS.into())?;
    let within = steps >= SLOWEST.checked_mul(SPEEDS.into())?.checked_mul(minutes)?
        && steps <= FASTEST.checked_mul(SPEEDS.into())?.checked_mul(minutes)?;
    let whole = within && steps.checked_rem(minutes)? == 0;
    whole
        .then(|| i64::try_from(steps.checked_div(minutes)?).ok())
        .flatten()
}

fn stretches(
    quarter: i64,
    points: &[TempoPoint],
    speeds: &[i64],
) -> Result<Vec<Stretch>, TempoError> {
    // What comes before the song goes at the speed that it begins with.
    let mut last = Stretch::steady(quarter, Quarters::ZERO, 0, speeds[0]);
    let (mut done, mut moment) = (vec![], 0);
    let ends = points.iter().zip(speeds).skip(1).map(Some).chain([None]);
    for (point, ((here, &speed), next)) in points.iter().zip(speeds).zip(ends).enumerate() {
        if last.beat == here.at {
            // Nothing is played between two points on one beat.
            if let Some(before) = done.pop() {
                last = before;
            }
        }
        let new = Stretch::steady(quarter, here.at, moment, speed);
        let ramp = next.filter(|&(_, &to)| here.curve == Curve::Ramp && to != speed);
        if ramp.is_some() || !last.is_steady() || last.speed != speed {
            done.push(last);
            last = new;
        }
        let Some((there, &to)) = next else {
            break;
        };
        if ramp.is_some() {
            let ramp = last.toward(there.at, to);
            last = ramp.ok_or(TempoError::RampTooLong { point })?;
        }
        let point = point.saturating_add(1);
        let comes = last.reaches(there.at).filter(|&comes| comes < REACH);
        moment = comes.ok_or(TempoError::TooFar { point })?;
    }
    done.push(last);
    let ends = done.iter().skip(1).map(|next| Some(next.moment));
    let ends: Vec<_> = ends.chain([None]).collect();
    let all = done.into_iter().zip(ends);
    Ok(all.map(|(stretch, end)| stretch.lasting(end)).collect())
}
