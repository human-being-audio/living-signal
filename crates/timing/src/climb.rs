//! The arithmetic of a ramp. Its products are up to 256 bits wide, and what is
//! kept of them is exact.

use crate::moment::PART;

/// How many grains a song gets in some time from the start of a ramp: whole ones,
/// and 2^64ths rounded down. The bend is half of what the speed gains on every
/// frame, in 2^64ths of a grain, and 0 if it is steady.
///
/// This is `speed * since + bend * since^2`, and exact to the last bit, so that
/// it never goes back however little time is added.
#[expect(
    clippy::arithmetic_side_effects,
    reason = "a speed is below 2^30, a ramp has at most 2^33 frames, and within \
                  it half its bend times its frames is below 2^30 grains"
)]
pub(crate) fn climbed(speed: i64, bend: i128, since: i128) -> (i128, i128) {
    let (speed, frames, part) = (i128::from(speed), since >> 64, since & PART);
    let mut rest = speed * part;
    if bend != 0 {
        // since^2 is frames^2, and twice frames * part, and part^2.
        let square = part.unsigned_abs().pow(2);
        let (high, low) = ((square >> 64).cast_signed(), square & PART.unsigned_abs());
        let crossed = 2 * frames * part + high;
        rest += bend * frames * frames + scaled(bend, crossed, low.cast_signed());
    }
    (speed * frames + (rest >> 64), rest & PART)
}

/// `number * part / 2^64`, rounded down. The part is below 2^64.
#[expect(
    clippy::arithmetic_side_effects,
    reason = "neither product is larger than the number"
)]
pub(crate) fn share(number: i128, part: i128) -> i128 {
    let low = (number & PART).unsigned_abs() * part.unsigned_abs();
    (number >> 64) * part + (low >> 64).cast_signed()
}

/// `bend * (high + low / 2^64) / 2^64`, rounded down once. The low part is below
/// 2^64.
#[expect(
    clippy::arithmetic_side_effects,
    reason = "the caller keeps the result below 2^126, and the parts are smaller"
)]
fn scaled(bend: i128, high: i128, low: i128) -> i128 {
    let (over, under) = (bend >> 64, (bend & PART).unsigned_abs());
    let middle = under * (high & PART).unsigned_abs();
    let least = (middle & PART.unsigned_abs()).cast_signed() + share(bend, low);
    over * high + under.cast_signed() * (high >> 64) + (middle >> 64).cast_signed() + (least >> 64)
}

#[cfg(test)]
#[expect(clippy::arithmetic_side_effects, reason = "a test panics instead")]
mod tests {
    use super::*;
    use crate::moment::FRAME;

    /// Long multiplication, 32 bits at a time, lowest first.
    fn times(a: &[u64], b: &[u64]) -> Vec<u64> {
        let mut product = vec![0; a.len() + b.len()];
        for (i, x) in a.iter().enumerate() {
            let mut carry = 0;
            for (j, y) in b.iter().enumerate() {
                let sum = product[i + j] + x * y + carry;
                product[i + j] = sum & 0xFFFF_FFFF;
                carry = sum >> 32;
            }
            product[i + b.len()] = carry;
        }
        product
    }

    fn digits(number: i128) -> Vec<u64> {
        let number = number.unsigned_abs();
        let digit = |at: u32| u64::try_from(number >> (32 * at) & 0xFFFF_FFFF).unwrap();
        (0..4).map(digit).collect()
    }

    #[test]
    fn a_ramp_climbs_exactly_as_far_as_long_multiplication_says() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut dice = |bits: u32| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            i128::from(state >> (64 - bits))
        };
        for _ in 0..40_000 {
            // From 1 to 1,000 quarter notes a minute, up or down.
            let [from, to] = [0; 2].map(|_| 1_008_000 + dice(30) % 1_006_992_000);
            let gained = (to - from) << 63;
            let (lasts, bend) = if dice(1) == 0 {
                // Up to the longest ramp there is.
                let size = u32::try_from(1 + dice(5)).unwrap();
                let frames = 1 + dice(size) * 2;
                (frames * FRAME, gained / frames)
            } else {
                let shorter = dice(5).min(29);
                (FRAME >> shorter, gained << shorter)
            };
            let part = (dice(32) << 32) + dice(32);
            let somewhere = (lasts >> 64) * part + ((lasts & PART) >> 32) * (part >> 32);
            for since in [0, 1, somewhere, lasts - 1, lasts] {
                let square = times(&digits(since), &digits(since));
                let product = times(&digits(bend), &square);
                let (low, high) = product.split_at(4);
                let whole = high.iter().rev();
                let whole = whole.fold(0, |sum, digit| (sum << 32) + i128::from(*digit));
                let gained = if bend < 0 {
                    -whole - i128::from(low.iter().any(|digit| *digit > 0))
                } else {
                    whole
                };
                let (grains, rest) = climbed(i64::try_from(from).unwrap(), bend, since);
                let what = format!("{from}, {bend}, {since}");
                assert_eq!((grains << 64) + rest, from * since + gained, "{what}");
                assert!((0..FRAME).contains(&rest), "{what}");
            }
        }
    }
}
