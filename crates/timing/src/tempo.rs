use std::cmp::Ordering;

use crate::{OutOfRange, ProjectFrame};

/// An exact musical position or length in quarter notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quarters {
    // Always in lowest terms with a positive denominator, so equality is exact.
    numerator: i128,
    denominator: i128,
}

impl Quarters {
    pub const ZERO: Self = Self {
        numerator: 0,
        denominator: 1,
    };

    /// A whole number of quarter notes.
    #[must_use]
    pub const fn whole(count: u32) -> Self {
        Self {
            numerator: count as i128,
            denominator: 1,
        }
    }

    /// `None` when the denominator is zero.
    #[must_use]
    pub fn new(numerator: i64, denominator: u32) -> Option<Self> {
        (denominator > 0).then(|| Self::reduced(numerator.into(), denominator.into()))
    }

    /// The same position from the two numbers that [`Quarters::ratio`] gives.
    /// `None` unless the second is positive.
    #[must_use]
    pub fn from_ratio(numerator: i128, denominator: i128) -> Option<Self> {
        let sensible = denominator > 0 && numerator != i128::MIN;
        sensible.then(|| Self::reduced(numerator, denominator))
    }

    /// The exact fraction, in lowest terms.
    #[must_use]
    pub const fn ratio(self) -> (i128, i128) {
        (self.numerator, self.denominator)
    }

    /// The position within its quarter note, from 0 up to but excluding 1.
    #[must_use]
    pub fn phase(self) -> Self {
        Self {
            numerator: divided(self.numerator, self.denominator).1,
            ..self
        }
    }

    pub(crate) fn reduced(numerator: i128, denominator: i128) -> Self {
        let divisor = common_divisor(denominator.unsigned_abs(), numerator.unsigned_abs());
        if divisor == 1 {
            return Self {
                numerator,
                denominator,
            };
        }
        let divisor = i128::try_from(divisor).expect("it divides a positive i128");
        // Nothing is left over, so rounding down is no rounding.
        Self {
            numerator: divided(numerator, divisor).0,
            denominator: divided(denominator, divisor).0,
        }
    }

    /// # Errors
    /// The sum does not fit.
    pub fn plus(self, other: Self) -> Result<Self, OutOfRange> {
        let sum = || {
            let ours = self.numerator.checked_mul(other.denominator)?;
            let theirs = other.numerator.checked_mul(self.denominator)?;
            let denominator = self.denominator.checked_mul(other.denominator)?;
            Some(Self::reduced(ours.checked_add(theirs)?, denominator))
        };
        sum().ok_or(OutOfRange)
    }

    /// # Errors
    /// The difference does not fit.
    pub fn minus(self, other: Self) -> Result<Self, OutOfRange> {
        let numerator = other.numerator.checked_neg().ok_or(OutOfRange)?;
        self.plus(Self { numerator, ..other })
    }

    /// # Errors
    /// The product does not fit.
    pub fn times(self, count: i64) -> Result<Self, OutOfRange> {
        let numerator = self.numerator.checked_mul(count.into()).ok_or(OutOfRange)?;
        Ok(Self::reduced(numerator, self.denominator))
    }

    /// How many whole `step`s lie before this position.
    ///
    /// # Errors
    /// The step is not positive, or the count does not fit.
    pub fn whole_steps(self, step: Self) -> Result<i64, OutOfRange> {
        if step.numerator <= 0 {
            return Err(OutOfRange);
        }
        let ours = self
            .numerator
            .checked_mul(step.denominator)
            .ok_or(OutOfRange)?;
        let per = self
            .denominator
            .checked_mul(step.numerator)
            .ok_or(OutOfRange)?;
        i64::try_from(divided(ours, per).0).map_err(|_| OutOfRange)
    }
}

/// The greatest number that divides both. The first is not 0.
///
/// The processor divides 64 bits in a few cycles. 128 take a hundred or more, and
/// this is asked several times for each device in each block.
#[expect(clippy::arithmetic_side_effects, reason = "it never divides by 0")]
pub(crate) fn common_divisor(mut divisor: u128, mut rest: u128) -> u128 {
    while rest > 0 {
        if let (Ok(mut small), Ok(mut left)) = (u64::try_from(divisor), u64::try_from(rest)) {
            while left > 0 {
                (small, left) = (left, small % left);
            }
            return small.into();
        }
        (divisor, rest) = (rest, divisor % rest);
    }
    divisor
}

/// How often a positive number goes into another, rounded down, and what is left.
fn divided(number: i128, by: i128) -> (i128, i128) {
    match (i64::try_from(number), i64::try_from(by)) {
        (Ok(number), Ok(by)) if by > 0 => {
            (number.div_euclid(by).into(), number.rem_euclid(by).into())
        }
        _ => (number.div_euclid(by), number.rem_euclid(by)),
    }
}

impl Default for Quarters {
    fn default() -> Self {
        Self::ZERO
    }
}

impl Ord for Quarters {
    /// Compare by continued fractions if cross-multiplying would overflow.
    fn cmp(&self, other: &Self) -> Ordering {
        let ours = self.numerator.checked_mul(other.denominator);
        let theirs = other.numerator.checked_mul(self.denominator);
        if let (Some(ours), Some(theirs)) = (ours, theirs) {
            return ours.cmp(&theirs);
        }
        let (mut a, mut b) = (*self, *other);
        loop {
            let whole = |x: Self| divided(x.numerator, x.denominator).0;
            let (rest_a, rest_b) = (a.phase().numerator, b.phase().numerator);
            let order = whole(a).cmp(&whole(b));
            if order.is_ne() || rest_a == 0 || rest_b == 0 {
                return order.then((rest_a != 0).cmp(&(rest_b != 0)));
            }
            // x < y exactly when 1/y < 1/x.
            (a, b) = (
                Self {
                    numerator: b.denominator,
                    denominator: rest_b,
                },
                Self {
                    numerator: a.denominator,
                    denominator: rest_a,
                },
            );
        }
    }
}

impl PartialOrd for Quarters {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A constant tempo at one sample rate, held as an exact ratio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tempo {
    sample_rate: u32,
    quarters_per_frame: Quarters,
}

impl Tempo {
    /// The speed is `beats / minutes` quarter notes per minute. `None` when the
    /// rate or the speed is zero.
    #[must_use]
    pub fn new(sample_rate: u32, beats: u32, minutes: u32) -> Option<Self> {
        let frames = i128::from(sample_rate)
            .checked_mul(60)?
            .checked_mul(minutes.into())?;
        (frames > 0 && beats > 0).then(|| Self {
            sample_rate,
            quarters_per_frame: Quarters::reduced(beats.into(), frames),
        })
    }

    /// The same, from an exact number of quarter notes per minute. `None` when
    /// it is not positive, or finer than any tempo needs to be.
    #[must_use]
    pub fn at_speed(sample_rate: u32, speed: Quarters) -> Option<Self> {
        let (beats, minutes) = speed.ratio();
        Self::new(
            sample_rate,
            u32::try_from(beats).ok()?,
            u32::try_from(minutes).ok()?,
        )
    }

    /// Quarter notes per minute.
    #[must_use]
    pub fn speed(self) -> Quarters {
        let minute = i64::from(self.sample_rate).saturating_mul(60);
        self.quarters_per_frame.times(minute).unwrap_or_default()
    }

    #[must_use]
    pub const fn sample_rate(self) -> u32 {
        self.sample_rate
    }

    /// How much music one frame holds.
    pub(crate) const fn frame_length(self) -> Quarters {
        self.quarters_per_frame
    }

    /// The exact musical position of a frame.
    #[must_use]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "a u32 times an i64 fits in an i128"
    )]
    pub fn quarters_at(self, frame: ProjectFrame) -> Quarters {
        let Quarters {
            numerator,
            denominator,
        } = self.quarters_per_frame;
        Quarters::reduced(numerator * i128::from(frame.get()), denominator)
    }

    /// The first frame at or after a musical position.
    ///
    /// # Errors
    /// That frame does not fit.
    pub fn frame_at(self, position: Quarters) -> Result<ProjectFrame, OutOfRange> {
        let speed = self.quarters_per_frame;
        let frames = position
            .numerator
            .checked_mul(speed.denominator)
            .ok_or(OutOfRange)?;
        let per = position
            .denominator
            .checked_mul(speed.numerator)
            .ok_or(OutOfRange)?;
        // Rounding the negated value down rounds the value itself up.
        let up = frames
            .checked_neg()
            .and_then(|f| divided(f, per).0.checked_neg());
        let frame = i64::try_from(up.ok_or(OutOfRange)?).map_err(|_| OutOfRange)?;
        Ok(ProjectFrame::new(frame))
    }
}
