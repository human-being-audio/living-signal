//! Thousands of small songs, against a playhead that is moved a frame at a time
//! in exact fractions and never rounds.

use timing::{Curve, Lap, Loop, Quarters, TempoPoint};

use crate::support::{Dice, at, map, on, q};

/// An exact fraction. `None` as soon as it no longer fits.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Exact(i128, i128);

impl Exact {
    fn of(top: i128, bottom: i128) -> Option<Self> {
        let (mut a, mut b) = (top.abs(), bottom.abs());
        while b > 0 {
            (a, b) = (b, a % b);
        }
        let sign = bottom.signum();
        (a > 0 && sign != 0).then(|| Self(sign * top / a, sign * bottom / a))
    }

    fn quarters(beat: Quarters) -> Self {
        let (top, bottom) = beat.ratio();
        Self(top, bottom)
    }

    fn plus(self, other: Self) -> Option<Self> {
        let ours = self.0.checked_mul(other.1)?;
        let sum = ours.checked_add(other.0.checked_mul(self.1)?)?;
        Self::of(sum, self.1.checked_mul(other.1)?)
    }

    fn minus(self, other: Self) -> Option<Self> {
        self.plus(Self(-other.0, other.1))
    }

    fn times(self, other: Self) -> Option<Self> {
        let (a, b) = (Self::of(self.0, other.1)?, Self::of(other.0, self.1)?);
        Self::of(a.0.checked_mul(b.0)?, a.1.checked_mul(b.1)?)
    }

    fn over(self, other: Self) -> Option<Self> {
        self.times(Self(other.1, other.0))
    }

    fn at_most(self, other: Self) -> Option<bool> {
        Some(self.minus(other)?.0 <= 0)
    }
}

/// Where the song is, how fast it goes in beats a frame, and how fast that
/// changes.
pub(crate) struct Playhead {
    points: Vec<(Exact, Exact, Curve)>,
    looping: Option<(Exact, Exact)>,
    index: usize,
    place: Exact,
    speed: Exact,
    bend: Exact,
    pub(crate) pass: u64,
}

const NONE: Exact = Exact(0, 1);
const WHOLE: Exact = Exact(1, 1);

impl Playhead {
    pub(crate) fn new(rate: u32, points: &[TempoPoint], looping: Option<Loop>) -> Option<Self> {
        let point = |point: &TempoPoint| {
            let speed = Exact::quarters(point.speed);
            let speed = speed.over(Exact(60 * i128::from(rate), 1))?;
            Some((Exact::quarters(point.at), speed, point.curve))
        };
        let mut head = Self {
            points: points.iter().map(point).collect::<Option<_>>()?,
            looping: looping.map(|on| (Exact::quarters(on.start()), Exact::quarters(on.end()))),
            index: 0,
            place: NONE,
            speed: NONE,
            bend: NONE,
            pass: 0,
        };
        head.pass_points()?;
        Some(head)
    }

    /// Take up the tempo of the last point here or before.
    fn pass_points(&mut self) -> Option<()> {
        self.index = 0;
        while let Some(next) = self.points.get(self.index + 1) {
            if !next.0.at_most(self.place)? {
                break;
            }
            self.index += 1;
        }
        let (beat, speed, curve) = self.points[self.index];
        (self.speed, self.bend) = (speed, NONE);
        if let (Curve::Ramp, Some(next)) = (curve, self.points.get(self.index + 1)) {
            // What gets from one speed to the other over this many beats.
            let gained = next.1.times(next.1)?.minus(speed.times(speed)?)?;
            let over = next.0.minus(beat)?.times(Exact(2, 1))?;
            self.bend = gained.over(over)?;
            assert_eq!(self.place.minus(beat)?.0, 0, "a loop starts in a ramp");
        }
        Some(())
    }

    /// Play some part of a frame.
    fn go(&mut self, time: Exact) -> Option<()> {
        let gained = self.bend.times(time)?;
        let mean = self.speed.plus(gained.times(Exact(1, 2))?)?;
        self.place = self.place.plus(mean.times(time)?)?;
        self.speed = self.speed.plus(gained)?;
        Some(())
    }

    pub(crate) fn step(&mut self) -> Option<()> {
        let mut left = WHOLE;
        loop {
            let next = self.points.get(self.index + 1).map(|next| next.0);
            let end = self.looping.map(|on| on.1);
            let wraps = match (next, end) {
                (Some(next), Some(end)) => end.at_most(next)?,
                (_, end) => end.is_some(),
            };
            let Some(edge) = (if wraps { end } else { next }) else {
                break;
            };
            let needs = if self.bend.0 == 0 {
                edge.minus(self.place)?.over(self.speed)?
            } else {
                // Where the ramp itself ends is fine.
                let is_inside = wraps && next.is_none_or(|next| next.at_most(edge) != Some(true));
                assert!(!is_inside, "a loop ends in a ramp");
                let arrives = self.points[self.index + 1].1;
                arrives.minus(self.speed)?.over(self.bend)?
            };
            if !needs.at_most(left)? {
                break;
            }
            left = left.minus(needs)?;
            self.place = if wraps { self.looping?.0 } else { edge };
            self.pass += u64::from(wraps);
            self.pass_points()?;
        }
        self.go(left)
    }

    /// Repeat something else from here on, or nothing.
    pub(crate) fn repeat(&mut self, looping: Option<Loop>) {
        self.looping = looping.map(|on| (Exact::quarters(on.start()), Exact::quarters(on.end())));
    }

    /// Go on in another song that is the same up to here.
    pub(crate) fn go_on_in(&mut self, rate: u32, points: &[TempoPoint]) -> Option<()> {
        self.points = Self::new(rate, points, None)?.points;
        Some(())
    }

    /// Down to a whole grain, counted from the last point.
    pub(crate) fn rounded(&self, rate: u32) -> Option<Quarters> {
        let beat = self.points[self.index].0;
        let grains = Exact(60_480_000 * i128::from(rate), 1);
        let since = self.place.minus(beat)?.times(grains)?;
        let whole = Exact(since.0.div_euclid(since.1), 1);
        let rounded = beat.plus(whole.over(grains)?)?;
        Quarters::from_ratio(rounded.0, rounded.1)
    }
}

/// Few points, so that the exact fractions stay short enough.
pub(crate) fn small(dice: &mut Dice) -> (u32, Vec<TempoPoint>) {
    let rate = [8, 24, 50, 100, 480][dice.below(5) as usize];
    let mut points = vec![];
    let (mut beat, mut speed) = (Quarters::ZERO, q(i64::from(1 + dice.below(999)), 1));
    for _ in 0..=dice.below(4) {
        let curve = [Curve::Hold, Curve::Ramp][dice.below(2) as usize];
        points.push(TempoPoint {
            at: beat,
            speed,
            curve,
        });
        let step = [
            q(i64::from(dice.below(3)), 1_024),
            q(i64::from(dice.below(60)), 12),
            q(i64::from(dice.below(9)), 1),
        ];
        beat = beat
            .plus(step[dice.below(3) as usize])
            .expect("a short song");
        speed = match dice.below(4) {
            0 => q(1, 1)
                .plus(speed)
                .map_or(speed, |speed| speed.min(q(999, 1))),
            _ => q(i64::from(1 + dice.below(999)), 1),
        };
    }
    (rate, points)
}

#[test]
fn every_frame_is_where_a_playhead_gets_to() {
    const FRAMES: i64 = 160;
    let (mut frames, mut whole) = (0, 0);
    for seed in 1..=4_000 {
        let mut dice = Dice(seed);
        let (rate, points) = small(&mut dice);
        let map = map(rate, &points);
        let mut head = Playhead::new(rate, &points, None).expect("nothing has moved");
        let mut walked = vec![];
        for frame in 0..FRAMES {
            let Some(place) = head.rounded(rate) else {
                break;
            };
            assert_eq!(map.quarters_at(at(frame)), place, "seed {seed}, {frame}");
            walked.push(place);
            if head.step().is_none() {
                break;
            }
        }
        frames += walked.len();
        whole += usize::from(walked.len() == 160);
        assert!(walked.is_sorted_by(|a, b| a < b), "seed {seed}");
        let last = *walked.last().expect("the first frame");
        for _ in 0..20 {
            let beat = q(i64::from(dice.below(9_000)), 1 + dice.below(300));
            if beat > last {
                continue;
            }
            // Look through every frame for the first that is not before it.
            let first = walked.iter().position(|place| *place >= beat).unwrap();
            let first = Ok(at(i64::try_from(first).unwrap()));
            assert_eq!(map.frame_at(beat), first, "seed {seed}, {beat:?}");
        }
    }
    assert!(whole > 3_000, "only {whole} whole songs, {frames} frames");
}

#[test]
fn every_frame_of_a_loop_is_where_a_playhead_gets_to() {
    let (mut frames, mut passes) = (0, 0);
    for seed in 1..=4_000 {
        let mut dice = Dice(seed);
        let (rate, points) = small(&mut dice);
        let map = map(rate, &points);
        // Anywhere but inside a ramp, where the exact moment has no fraction.
        let mut outside = || {
            let beat = q(i64::from(dice.below(150)), 12);
            let last = points.partition_point(|point| point.at <= beat) - 1;
            let ramps = points[last].curve == Curve::Ramp && last + 1 < points.len();
            (!ramps || points[last].at == beat).then_some(beat)
        };
        let Some(looping) = outside().zip(outside()).and_then(|(a, b)| Loop::new(a, b)) else {
            continue;
        };
        let Ok(repeat) = map.repeat(looping) else {
            continue;
        };
        let mut head = Playhead::new(rate, &points, Some(looping)).expect("nothing has moved");
        let first = Lap::start(&map, on(0), Quarters::ZERO).unwrap();
        let mut lap = first;
        for frame in 0..160 {
            let Some(place) = head.rounded(rate) else {
                break;
            };
            while lap.number() < head.pass {
                lap = lap.next(&map, &repeat).unwrap();
            }
            assert_eq!(lap.number(), head.pass, "seed {seed}, {frame}");
            assert_eq!(
                lap.place_at(&map, on(frame)),
                Ok(place),
                "seed {seed}, {frame}"
            );
            assert_eq!(first.under_way(&map, &repeat, on(frame)), Ok(lap));
            assert_eq!(lap.frame_at(&map, place), Ok(on(frame)), "seed {seed}");
            frames += 1;
            if head.step().is_none() {
                break;
            }
        }
        passes += head.pass;
    }
    assert!(frames > 100_000 && passes > 5_000, "{frames}, {passes}");
}
