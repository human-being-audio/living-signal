//! Two readings at a fixed pitch under a moving beat. See
//! docs/timing.md, “Keeping the pitch”. No sample, page or allocation
//! belongs to the calculation of an output position.

mod guide;

pub(super) use guide::Guide;
pub use guide::{Attack, Period};

use super::Motion;

/// The two ends are inclusive physical sample indexes. The first is
/// higher for a reversed recording. All lengths count original frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grain {
    pub first: u32,
    pub last: u32,
    pub lag: u32,
    pub guard: u32,
    /// Signed natural step in units of 2⁻⁵² of an original frame.
    pub step: i64,
    /// Output frames since the attack at the start of the motion.
    /// The attack can be later than the start of the motion.
    pub age: i64,
}

/// Original positions and signed step in 2⁻⁵⁹ frames, as for a motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overlap {
    pub left: i128,
    pub right: i128,
    pub step: i128,
    /// Share of the second grain. Zero needs just the first.
    pub mix: f64,
}

const ONE: i128 = 1 << 52;

impl Grain {
    /// Pairs can look either side of the ordinary position.
    pub const REACH: usize = 2 * 4_096 + 1_024;

    /// The signed step on the original. An exact octave does not
    /// accumulate the rounding of intermediate semitones.
    #[must_use]
    pub fn step(rate: u32, output: u32, cents: i16, reverse: bool) -> Option<i64> {
        if !(1..=1 << 20).contains(&rate) || output == 0 || cents.unsigned_abs() > 1200 {
            return None;
        }
        let (above, below) = ratio(cents);
        let top = above.checked_mul(u128::from(rate))?.checked_mul(1 << 52)?;
        let bottom = below.checked_mul(output.into())?;
        let rounded = top.checked_add(bottom >> 1)?.checked_div(bottom)?;
        let n = i64::try_from(rounded).ok()?;
        (1..=8 << 52)
            .contains(&n)
            .then_some(if reverse { n.checked_neg()? } else { n })
    }

    /// Both clocks advance identically. Do not crossfade the end of
    /// an aligned recording with an earlier period.
    #[must_use]
    pub fn aligned(self, motion: Motion) -> bool {
        // A solitary frame still has to stop after one output sample,
        // even when one source frame lasts longer than that.
        if self.first == self.last || motion.bend != 0 || motion.step != self.step {
            return false;
        }
        let start = i128::from(self.first) << 52;
        i128::from(self.age)
            .checked_mul(self.step.into())
            .and_then(|v| start.checked_add(v))
            == Some(i128::from(motion.place) << 28)
    }

    /// Where to read for one output frame. Never integrate from the
    /// preceding sample. A missing position means silence.
    #[must_use]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "age times step is below 2^120, positions below 2^85, and lag is checked positive"
    )]
    pub fn at(self, motion: Motion, elapsed: u32) -> Option<Overlap> {
        let step = i128::from(self.step);
        let sign = step.signum();
        let age = i128::from(self.age) + i128::from(elapsed);
        let first = i128::from(self.first);
        let size = 1 + (i128::from(self.last) - first) * sign;
        if age < 0 || step == 0 || step.abs() > 8 * ONE || size <= 0 {
            return None;
        }
        let start = first << 52;
        let at = |d| (start + sign * d) << 7;
        if size == 1 {
            return (age == 0).then_some(Overlap {
                left: at(0),
                right: at(0),
                step: step << 7,
                mix: 0.0,
            });
        }
        let lag = i128::from(self.lag);
        let guard = i128::from(self.guard);
        if !(1..=4096).contains(&lag) || guard > lag || guard > 1024 || 2 * lag + guard > size {
            return None;
        }
        let x = sign * ((motion.at(elapsed).0 >> 7) - start);
        let n = age * step.abs();
        let prefix = guard * ONE;
        let width = lag * ONE;
        let z = x
            .max(n.min(prefix + width))
            .min(n + 2 * (x - prefix).max(0))
            .min((size - lag) * ONE);
        // Divide only the integer part of the distance. Keep the
        // fractional bits even for backwards motion and a long age.
        let distance = z - n;
        let offset = (((distance >> 52).rem_euclid(lag)) << 52) | (distance & (ONE - 1));
        let left = z - offset;
        let right = if offset == 0 { left } else { left + width };
        let mix = share(offset, width);
        Some(Overlap {
            left: at(left),
            right: at(right),
            step: step << 7,
            mix,
        })
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "only the final mixing gain is rounded to double precision"
)]
fn share(distance: i128, width: i128) -> f64 {
    let w = distance as f64 / width as f64;
    w * w * (3.0 - 2.0 * w)
}

/// 2^(2^i / 1200) rounded to the nearest 2⁻⁵⁴. Multiplying
/// selected powers fixes every pitch independently of the platform.
#[expect(
    clippy::arithmetic_side_effects,
    reason = "eleven products below 2^111, each reduced to 55 bits"
)]
fn ratio(cents: i16) -> (u128, u128) {
    const POWERS: [u128; 11] = [
        18_024_807_039_907_660,
        18_035_221_584_272_995,
        18_056_068_728_723_813,
        18_097_835_337_926_747,
        18_181_658_618_594_007,
        18_350_471_704_569_811,
        18_692_814_617_316_936,
        19_396_779_644_541_435,
        20_885_241_346_296_599,
        24_213_592_580_594_023,
        32_546_080_589_390_564,
    ];
    let one = 1_u128 << 54;
    let steps = cents.unsigned_abs();
    let mut value = one;
    if steps == 1200 {
        value *= 2;
    } else {
        for (k, power) in POWERS.into_iter().enumerate() {
            if steps & (1 << k) != 0 {
                value = (value * power + (one >> 1)) >> 54;
            }
        }
    }
    if cents < 0 {
        (one, value)
    } else {
        (value, one)
    }
}
