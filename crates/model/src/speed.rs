//! A physical reading has a different clock from the arrangement.
//! Both directions measure time from the first sample we hear.

use std::cmp::Ordering;
use timing::Quarters;

/// Playback speed relative to the original recording, in lowest terms.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Speed(u32, u32);

impl Speed {
    pub const NORMAL: Self = Self(1, 1);

    /// Half through double speed, inclusive. Neither term can be zero.
    #[must_use]
    pub fn new(p: u32, q: u32) -> Option<Self> {
        if p == 0 || q == 0 || p > q.saturating_mul(2) || q > p.saturating_mul(2) {
            return None;
        }
        let (n, d) = Quarters::new(i64::from(p), q)?.ratio();
        Some(Self(u32::try_from(n).ok()?, u32::try_from(d).ok()?))
    }

    #[must_use]
    pub const fn ratio(self) -> (u32, u32) {
        (self.0, self.1)
    }
}

impl Default for Speed {
    fn default() -> Self {
        Self::NORMAL
    }
}

impl Ord for Speed {
    fn cmp(&self, other: &Self) -> Ordering {
        let product = |a, b| u64::from(a).saturating_mul(u64::from(b));
        product(self.0, other.1).cmp(&product(self.1, other.0))
    }
}

impl PartialOrd for Speed {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// An interval of physical samples. The exclusive end, both rates
/// and the speed are all part of the playback identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct OriginalFrames {
    pub first: u64,
    pub end: u64,
    pub rate: u32,
    pub output: u32,
    pub speed: Speed,
}

impl OriginalFrames {
    fn step(self) -> Option<(u128, u128)> {
        if self.rate == 0 || self.output == 0 || self.first >= self.end {
            return None;
        }
        let (p, q) = self.speed.ratio();
        let product = |a, b| u128::from(a).saturating_mul(u128::from(b));
        Some((product(self.rate, p), product(self.output, q)))
    }

    /// One output for each position strictly before the length.
    #[must_use]
    pub fn duration(self) -> Option<i64> {
        let (n, d) = self.step()?;
        let width = self.end.checked_sub(self.first)?;
        let span = u128::from(width).checked_mul(d)?;
        i64::try_from(span.div_ceil(n)).ok()
    }

    /// The original frame reached in whole steps in listening order.
    /// The audio reader also uses the fraction between this and the
    /// next frame. The last fraction can extend into silence.
    #[must_use]
    pub fn whole_at(self, age: i64, reverse: bool) -> Option<u64> {
        let (n, d) = self.step()?;
        let at = u128::try_from(age).ok()?.checked_mul(n)?.checked_div(d)?;
        let absolute = self.first.checked_add(u64::try_from(at).ok()?)?;
        self.orient(absolute, reverse)
    }

    /// The closest age for a marker on an original sample. Halfway
    /// goes to the later frame. Stay within the reading at its end.
    #[must_use]
    pub fn nearest_age(self, frame: u64, reverse: bool) -> Option<i64> {
        let (n, d) = self.step()?;
        let delta = self.orient(frame, reverse)?.checked_sub(self.first)?;
        let time = u128::from(delta)
            .checked_mul(d)?
            .checked_add(n >> 1)?
            .checked_div(n)?;
        Some(
            i64::try_from(time)
                .ok()?
                .min(self.duration()?.checked_sub(1)?),
        )
    }

    /// The original samples whose nearest output lies in this interval.
    /// An empty result is possible between two samples. A transient and
    /// the overview of the same music must agree at every crop.
    #[must_use]
    pub fn samples_at(
        self,
        ages: std::ops::Range<i64>,
        reverse: bool,
    ) -> Option<std::ops::Range<u64>> {
        let (n, d) = self.step()?;
        let duration = self.duration()?;
        if ages.start < 0 || ages.start > ages.end || ages.end > duration {
            return None;
        }
        let width = self.end.checked_sub(self.first)?;
        // Invert floor((distance * d + floor(n/2)) / n).
        // The final output also owns any markers beyond its centre.
        let boundary = |age: i64| {
            if age == duration {
                return Some(width);
            }
            let ticks = u128::try_from(age).ok()?.checked_mul(n)?;
            let distance = ticks.saturating_sub(n >> 1).div_ceil(d);
            u64::try_from(distance).ok().map(|k| k.min(width))
        };
        let a = boundary(ages.start)?;
        let b = boundary(ages.end)?;
        if reverse {
            Some(self.end.checked_sub(b)?..self.end.checked_sub(a)?)
        } else {
            Some(self.first.checked_add(a)?..self.first.checked_add(b)?)
        }
    }

    /// When a part of the original is heard: the first age at which [`Self::whole_at`] is in
    /// it, and the first after that at which it isn't. The part is cut off at the ends of
    /// this one. Two that follow each other in the original do so here too.
    #[must_use]
    pub fn ages_of(self, [from, to]: [u64; 2], reverse: bool) -> Option<[i64; 2]> {
        let (n, d) = self.step()?;
        let width = self.end.checked_sub(self.first)?;
        let along = |at: u64| at.saturating_sub(self.first).min(width);
        let age = |distance: u64| {
            let ticks = u128::from(distance).checked_mul(d)?;
            i64::try_from(ticks.div_ceil(n)).ok()
        };
        let part = if reverse {
            [
                width.checked_sub(along(to))?,
                width.checked_sub(along(from))?,
            ]
        } else {
            [along(from), along(to)]
        };
        Some([age(part[0])?, age(part[1])?])
    }

    fn orient(self, at: u64, reverse: bool) -> Option<u64> {
        if !(self.first..self.end).contains(&at) {
            return None;
        }
        if reverse {
            self.end
                .checked_sub(1)?
                .checked_sub(at.checked_sub(self.first)?)
        } else {
            Some(at)
        }
    }
}
