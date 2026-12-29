//! Placement offsets, clip lengths and note positions often share a large
//! denominator. In playback and Capture, try a common unit on overflow.
//! Keep the existing checks on stored ends and joins between placements.

use timing::{OutOfRange, Quarters};

use crate::Clip;

/// For a/b and c/d divide b and d by their common factor g first.
/// Both numerators then count units of 1/(b*d/g).
#[cold]
fn common(a: Quarters, b: Quarters) -> Result<(i128, i128, i128), OutOfRange> {
    let ((first, base), (second, unit)) = (a.ratio(), b.ratio());
    let (right, left) = Quarters::from_ratio(base, unit).ok_or(OutOfRange)?.ratio();
    Ok((
        first.checked_mul(left).ok_or(OutOfRange)?,
        second.checked_mul(right).ok_or(OutOfRange)?,
        base.checked_mul(left).ok_or(OutOfRange)?,
    ))
}

pub(crate) fn add(a: Quarters, b: Quarters) -> Result<Quarters, OutOfRange> {
    a.plus(b).or_else(|_| {
        let (left, right, unit) = common(a, b)?;
        Quarters::from_ratio(left.checked_add(right).ok_or(OutOfRange)?, unit).ok_or(OutOfRange)
    })
}

pub(crate) fn subtract(a: Quarters, b: Quarters) -> Result<Quarters, OutOfRange> {
    a.minus(b).or_else(|_| {
        let (left, right, unit) = common(a, b)?;
        Quarters::from_ratio(left.checked_sub(right).ok_or(OutOfRange)?, unit).ok_or(OutOfRange)
    })
}

pub(crate) fn turns(at: Quarters, length: Quarters) -> Result<i64, OutOfRange> {
    at.whole_steps(length).or_else(|_| {
        let (place, per, _) = common(at, length)?;
        let count = place.checked_div_euclid(per).ok_or(OutOfRange)?;
        i64::try_from(count).map_err(|_| OutOfRange)
    })
}

impl Clip {
    /// The same playback phase inside a new cycle.
    ///
    /// # Errors
    /// The length is not positive or the common unit does not fit.
    pub fn wrap(at: Quarters, length: Quarters) -> Result<Quarters, OutOfRange> {
        if length <= Quarters::ZERO {
            return Err(OutOfRange);
        }
        if at >= Quarters::ZERO && at < length {
            return Ok(at);
        }
        let (place, per, unit) = common(at, length)?;
        let rest = place.checked_rem_euclid(per).ok_or(OutOfRange)?;
        Quarters::from_ratio(rest, unit).ok_or(OutOfRange)
    }
}
