//! Moments between frames. They count 2^64ths of a frame, which is so fine that
//! rounding one down is never heard, seen or added up to anything.

/// One frame.
pub(crate) const FRAME: i128 = 1 << 64;

/// The bits that say how far into its frame a moment is.
pub(crate) const PART: i128 = FRAME - 1;

/// No song goes on for longer, so that the sum of two moments always fits.
pub(crate) const REACH: i128 = FRAME << 62;

pub(crate) fn on_frame(frame: i64) -> i128 {
    i128::from(frame) << 64
}

/// The first whole frame at or after a moment.
pub(crate) fn first_frame(moment: i128) -> Option<i64> {
    let frame = i64::try_from(moment >> 64).ok()?;
    frame.checked_add(i64::from(moment & PART != 0))
}

/// `top / bottom` in 2^64ths, rounded down, by long division. `None` if it does
/// not fit.
pub(crate) fn fixed(top: i128, bottom: i128) -> Option<i128> {
    const STEP: i128 = 1 << 16;
    let mut whole = top.checked_div_euclid(bottom)?;
    let mut rest = top.checked_rem_euclid(bottom)?;
    for _ in 0..4 {
        rest = rest.checked_mul(STEP)?;
        whole = whole.checked_mul(STEP)?;
        whole = whole.checked_add(rest.checked_div(bottom)?)?;
        rest = rest.checked_rem(bottom)?;
    }
    Some(whole)
}

/// The last moment up to `longest` that is still `before` something. That has
/// to hold at 0, and never again once it has stopped.
pub(crate) fn last_before(longest: i128, before: impl Fn(i128) -> bool) -> i128 {
    let (mut last, mut after) = (0, longest.saturating_add(1));
    while let Some(middle) = halfway(last, after) {
        if before(middle) {
            last = middle;
        } else {
            after = middle;
        }
    }
    last
}

/// A whole number between two others, if there is one.
fn halfway(low: i128, high: i128) -> Option<i128> {
    let half = high.checked_sub(low)?.checked_div(2)?;
    (half > 0).then(|| low.checked_add(half)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_division_agrees_with_multiplying_back() {
        for (top, bottom) in [(1, 3), (-1, 3), (22, 7), (-22, 7), (0, 5), (1 << 40, 3)] {
            let whole = fixed(top, bottom).unwrap();
            let left = top * FRAME - whole * bottom;
            assert!((0..bottom).contains(&left), "{top} / {bottom}");
        }
        assert_eq!(fixed(1, 0), None);
        assert_eq!(fixed(1 << 64, 1), None);
        assert_eq!(fixed(1 << 120, 1 << 126), None);
    }
}
