//! Numbers that stay exact at every sample rate.

use std::{borrow::Cow, cmp::Ordering, fmt};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

/// A fraction in lowest terms that isn't negative: a place in a file, in frames of that,
/// or how long something is heard, in seconds. An edit is made on whole frames of the
/// project, and that can have another rate than the file.
///
/// In a file it is text, like a beat: `"36100"`, or `"147/160"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exact {
    count: u64,
    parts: u64,
}

impl Default for Exact {
    fn default() -> Self {
        Self::ZERO
    }
}

impl Exact {
    pub const ZERO: Self = Self::whole(0);

    #[must_use]
    pub const fn whole(count: u64) -> Self {
        Self { count, parts: 1 }
    }

    /// `None` if there are no parts, or if it takes too large a number to write it.
    #[must_use]
    pub fn new(count: u128, parts: u128) -> Option<Self> {
        let (mut common, mut rest) = (count, parts);
        while rest != 0 {
            (common, rest) = (rest, common % rest);
        }
        let part = |number: u128| u64::try_from(number.checked_div(common)?).ok();
        let (count, parts) = (part(count)?, part(parts)?);
        (parts > 0).then_some(Self { count, parts })
    }

    /// How long so many frames of the project are, in frames of a file or, with one a
    /// second, in seconds.
    pub(crate) fn of_frames(frames: u64, rate: u32, each_second: u32) -> Option<Self> {
        Self::new(u128::from(frames) * u128::from(each_second), rate.into())
    }

    /// The same non-negative fraction expressed as a beat.
    #[must_use]
    pub fn beat(self) -> timing::Quarters {
        timing::Quarters::from_ratio(self.count.into(), self.parts.into()).unwrap_or_default()
    }

    /// Only non-negative beats whose two parts fit in a reading.
    #[must_use]
    pub fn of_beat(beat: timing::Quarters) -> Option<Self> {
        let (top, bottom) = beat.ratio();
        Self::new(top.try_into().ok()?, bottom.try_into().ok()?)
    }

    /// The nearest frame at a rate, and the later one of two. This counts so many a second.
    /// `None` if that is more than a song can count.
    pub(crate) fn frame(self, rate: u32, each_second: u32) -> Option<i64> {
        let parts = u128::from(self.parts) * u128::from(each_second.max(1));
        let frames = u128::from(self.count) * u128::from(rate);
        i64::try_from((frames + parts / 2) / parts).ok()
    }

    pub(crate) fn plus(self, other: Self) -> Option<Self> {
        self.with(other, u128::checked_add)
    }

    /// `None` if the other one is more.
    pub(crate) fn minus(self, other: Self) -> Option<Self> {
        self.with(other, u128::checked_sub)
    }

    fn with(self, other: Self, with: fn(u128, u128) -> Option<u128>) -> Option<Self> {
        let count = |a: u64, b: u64| u128::from(a) * u128::from(b);
        let all = with(
            count(self.count, other.parts),
            count(other.count, self.parts),
        );
        Self::new(all?, count(self.parts, other.parts))
    }

    /// `None` if it is a fraction.
    #[must_use]
    pub const fn as_whole(self) -> Option<u64> {
        if self.parts == 1 {
            Some(self.count)
        } else {
            None
        }
    }

    fn read(text: &str) -> Option<Self> {
        let number = |text: &str| {
            let is_plain = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
            is_plain.then(|| text.parse::<u64>().ok()).flatten()
        };
        let (count, parts) = text.split_once('/').unwrap_or((text, "1"));
        Self::new(number(count)?.into(), number(parts)?.into())
    }
}

impl Ord for Exact {
    fn cmp(&self, other: &Self) -> Ordering {
        let product = |a, b| u128::from(a) * u128::from(b);
        product(self.count, other.parts).cmp(&product(other.count, self.parts))
    }
}

impl PartialOrd for Exact {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Exact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.parts {
            1 => write!(f, "{}", self.count),
            parts => write!(f, "{}/{parts}", self.count),
        }
    }
}

impl Serialize for Exact {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Exact {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = Cow::<str>::deserialize(from)?;
        Self::read(&text).ok_or_else(|| D::Error::custom("a number or a fraction as text"))
    }
}

#[cfg(test)]
mod tests {
    use super::Exact;

    fn exact(count: u64, parts: u64) -> Exact {
        Exact::new(count.into(), parts.into()).expect("it fits")
    }

    #[test]
    fn a_sum_and_a_difference_are_exact_and_in_lowest_terms() {
        let (sixth, tenth) = (exact(1, 6), exact(1, 10));
        assert_eq!(sixth.plus(tenth), Some(exact(4, 15)));
        assert_eq!(sixth.minus(tenth), Some(exact(1, 15)));
        assert_eq!(tenth.minus(tenth), Some(Exact::ZERO));
        assert_eq!(tenth.minus(sixth), None);
    }

    /// On the way there the denominator is 2^80.
    #[test]
    fn what_fits_is_worked_out_even_if_the_way_there_takes_more_room() {
        let least = exact(1, 1 << 40);
        assert_eq!(least.plus(least), Some(exact(1, 1 << 39)));
        assert_eq!(exact(3, 1 << 40).minus(least), Some(exact(1, 1 << 39)));
        // The nearest frame of a place behind 2^40, a third of a frame further.
        let place = exact(3 << 40, 3).plus(exact(1, 3));
        assert_eq!(place, Some(exact((3 << 40) + 1, 3)));
    }

    /// The two are nearly 2 and 4/3, so together nearly 10/3. Over a common denominator of
    /// 3 × 2^125 the sum needs 129 bits. Without the highest of them it is nearly 2/3, and
    /// that would fit: (2^64 − 13) / 3 parts of 2^63.
    #[test]
    fn a_sum_that_does_not_fit_is_none_and_no_other_number() {
        let (two, more) = (exact(u64::MAX, 1 << 63), exact(u64::MAX - 4, 3 << 62));
        assert_eq!(two.plus(more), None);
        assert_eq!(more.plus(two), None);
        assert_eq!(Exact::whole(u64::MAX).plus(Exact::whole(1)), None);
    }
}
