use timing::{Curve, Loop, Occurrence, ProjectFrame, Quarters, TempoMap, TempoPoint};

pub(crate) fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

pub(crate) const fn at(frame: i64) -> ProjectFrame {
    ProjectFrame::new(frame)
}

pub(crate) const fn on(frame: i64) -> Occurrence {
    Occurrence::new(frame)
}

pub(crate) const fn hold(at: Quarters, speed: Quarters) -> TempoPoint {
    let curve = Curve::Hold;
    TempoPoint { at, speed, curve }
}

pub(crate) const fn ramp(at: Quarters, speed: Quarters) -> TempoPoint {
    let curve = Curve::Ramp;
    TempoPoint { at, speed, curve }
}

pub(crate) fn map(rate: u32, points: &[TempoPoint]) -> TempoMap {
    TempoMap::new(rate, points.to_vec()).expect("valid in these tests")
}

pub(crate) fn cycle(start: Quarters, end: Quarters) -> Loop {
    Loop::new(start, end).expect("valid in these tests")
}

/// When a beat is played, in frames, worked out with floating point. It is good to
/// a few thousandths of a frame, and only ever checks.
#[expect(clippy::cast_precision_loss, reason = "it is only a check")]
pub(crate) fn roughly(rate: u32, points: &[TempoPoint], beat: Quarters) -> f64 {
    let number = |beat: Quarters| beat.ratio().0 as f64 / beat.ratio().1 as f64;
    let since = |to: Quarters, from: Quarters| number(to.minus(from).expect("a short song"));
    let mut minutes = 0.0;
    for (index, point) in points.iter().enumerate() {
        if point.at > beat {
            break;
        }
        let (next, from) = (points.get(index + 1), number(point.speed));
        let end = next.map_or(beat, |next| next.at.min(beat));
        let beats = since(end, point.at);
        minutes += match next {
            Some(next) if point.curve == Curve::Ramp && next.at > point.at => {
                // The square of the speed grows evenly with the beat.
                let to = number(next.speed);
                let gained = to * to - from * from;
                let share = beats / since(next.at, point.at);
                let then = gained.mul_add(share, from * from).sqrt();
                2.0 * beats / (from + then)
            }
            _ => beats / from,
        };
    }
    minutes * 60.0 * f64::from(rate)
}

/// Numbers that look random and are the same every time.
pub(crate) struct Dice(pub(crate) u64);

impl Dice {
    pub(crate) fn below(&mut self, end: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(end)).expect("below a small number")
    }

    pub(crate) fn below_long(&mut self, end: i64) -> i64 {
        let long = (i128::from(self.below(1 << 31)) << 31) + i128::from(self.below(1 << 31));
        i64::try_from(long % i128::from(end)).expect("below a long number")
    }

    /// From 1 to 999, to a thousandth.
    pub(crate) fn speed(&mut self) -> Quarters {
        q(i64::from(1_000 + self.below(998_001)), 1_000)
    }

    /// Points up to `apart` twelfths of a beat from each other. Some are at the
    /// same beat or less than a frame apart, and some ramps hardly change.
    pub(crate) fn points(&mut self, count: u32, apart: u32) -> Vec<TempoPoint> {
        let (mut beat, mut speed) = (Quarters::ZERO, self.speed());
        let mut points = vec![];
        for _ in 0..count {
            let curve = [Curve::Hold, Curve::Ramp][self.below(2) as usize];
            points.push(TempoPoint {
                at: beat,
                speed,
                curve,
            });
            let step = match self.below(8) {
                0 => Quarters::ZERO,
                1 => q(i64::from(1 + self.below(9)), 49_152),
                _ => q(i64::from(1 + self.below(apart)), 12),
            };
            beat = beat.plus(step).expect("a short song");
            speed = match self.below(6) {
                0 => speed,
                1 => speed.plus(q(1, 1_000)).expect("a small number"),
                _ => self.speed(),
            };
            speed = speed.min(q(999, 1));
        }
        points
    }
}
