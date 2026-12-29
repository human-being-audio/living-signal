//! Which frame was where at which moment, by a clock that we can only read now and then.

/// A frame that was at the edge of the hardware at some moment, in nanoseconds since one
/// that all of them share. That should be a day ago at most, so that nothing is rounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub frame: i64,
    pub nanos: i64,
}

/// A line along many points, which bends as slowly as a clock does. It says what is between
/// them, and goes on straight at either end.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    /// At least one, from left to right.
    knots: Vec<Knot>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Knot {
    x: f64,
    y: f64,
    slope: f64,
}

/// For so many seconds to either side a clock is taken to be steady.
const STEADY: f64 = 10.0;

/// In fewer seconds than this nobody can tell how fast a clock is.
const TOO_SHORT: f64 = 3.0;

const SECOND: f64 = 1e9;

#[expect(clippy::cast_precision_loss, reason = "a day fits exactly")]
const fn exact(number: i64) -> f64 {
    number as f64
}

impl Curve {
    /// Which frame it was at any nanosecond. `None` without a single moment. They have to be
    /// in order.
    #[must_use]
    pub fn frames(moments: &[Moment], rate: u32) -> Option<Self> {
        let points = moments.iter();
        let points = points.map(|moment| (exact(moment.nanos), exact(moment.frame)));
        Self::along(&points.collect::<Vec<_>>(), (SECOND, f64::from(rate)))
    }

    /// The other way round: at which nanosecond any frame was there.
    #[must_use]
    pub fn nanos(moments: &[Moment], rate: u32) -> Option<Self> {
        let points = moments.iter();
        let points = points.map(|moment| (exact(moment.frame), exact(moment.nanos)));
        Self::along(&points.collect::<Vec<_>>(), (f64::from(rate), SECOND))
    }

    /// `second` is how far one goes to the right and up.
    fn along(points: &[(f64, f64)], second: (f64, f64)) -> Option<Self> {
        let (&(first, _), &(last, _)) = (points.first()?, points.last()?);
        let steps = ((last - first) / second.0 / STEADY).floor().max(1.0);
        let step = (last - first) / steps;
        let mut knots = vec![];
        let (mut from, mut number) = (0, 0.0);
        while number <= steps {
            let x = first + step * number;
            let (left, right) = (x - STEADY * second.0, x + STEADY * second.0);
            from += points[from..].partition_point(|point| point.0 < left);
            let to = from + points[from..].partition_point(|point| point.0 <= right);
            knots.push(Knot::beside(x, &points[from..to], second));
            number += 1.0;
        }
        Some(Self { knots })
    }

    #[must_use]
    pub fn at(&self, x: f64) -> f64 {
        let after = self.knots.partition_point(|knot| knot.x <= x);
        match (
            after.checked_sub(1).map(|at| self.knots[at]),
            self.knots.get(after),
        ) {
            (Some(left), Some(right)) => {
                left.y + (right.y - left.y) * ((x - left.x) / (right.x - left.x))
            }
            (Some(knot), None) => knot.y + knot.slope * (x - knot.x),
            (None, Some(knot)) => knot.y + knot.slope * (x - knot.x),
            (None, None) => 0.0,
        }
    }
}

impl Knot {
    /// The straight line that is closest to these points, where it passes `x`.
    fn beside(x: f64, points: &[(f64, f64)], second: (f64, f64)) -> Self {
        #[expect(clippy::cast_precision_loss, reason = "there are a few hundred")]
        let count = points.len() as f64;
        let sum = points.iter().fold((0.0, 0.0), |sum, point| {
            (sum.0 + (point.0 - x), sum.1 + point.1)
        });
        let middle = (sum.0 / count, sum.1 / count);
        let (mut wide, mut high) = (0.0, 0.0);
        for point in points {
            let away = point.0 - x - middle.0;
            wide += away * away;
            high += away * (point.1 - middle.1);
        }
        let span = points[points.len() - 1].0 - points[0].0;
        let slope = if span < TOO_SHORT * second.0 {
            second.1 / second.0
        } else {
            high / wide
        };
        Self {
            x,
            y: middle.1 - slope * middle.0,
            slope,
        }
    }
}
