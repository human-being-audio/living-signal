use std::num::NonZeroU32;

use crate::{OutOfRange, Quarters};

/// The draw at the start of a placement or launch. The turn and
/// the phase together say how far it has played through its clip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rolls {
    pub seed: u64,
    pub turn: i64,
}

impl Rolls {
    /// A launch has no placement. Its beat is on the unrolled clock.
    #[must_use]
    pub fn launch(clip: u64, at: Quarters) -> Self {
        let mut seed = clip;
        let (top, bottom) = at.ratio();
        for n in [top, bottom] {
            let bytes = n.to_le_bytes();
            for &word in bytes.as_chunks::<8>().0 {
                seed = fold(seed, u64::from_le_bytes(word));
            }
        }
        Self { seed, turn: 0 }
    }

    /// The draw after this many whole turns.
    ///
    /// # Errors
    /// The new turn does not fit.
    pub fn after(self, turns: i64) -> Result<Self, OutOfRange> {
        let turn = self.turn.checked_add(turns).ok_or(OutOfRange)?;
        Ok(Self { turn, ..self })
    }

    /// The draw in thousandths from zero to 999 inclusive.
    #[must_use]
    pub fn draw(self, number: NonZeroU32, visits: i64) -> u16 {
        let note = fold(self.seed, number.get().into());
        let turn = fold(note, self.turn.cast_unsigned());
        let roll = fold(turn, visits.cast_unsigned());
        let wide = u128::from(roll) * 1000;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a 64-bit value times 1000 has a high word below 1000"
        )]
        let draw = (wide >> 64) as u16;
        draw
    }
}

// The full operation and the order of its inputs are part of the
// song format. These are the final mixing steps of SplitMix64.
fn fold(seed: u64, word: u64) -> u64 {
    let a = (seed ^ word).wrapping_add(0x9e37_79b9_7f4a_7c15);
    let b = (a ^ (a >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let c = (b ^ (b >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    c ^ (c >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_in_the_contract() {
        let n = NonZeroU32::new(17).unwrap();
        let also =
            |visit| [-1, 0, 1, 2, 3, 4, 5].map(|turn| Rolls { seed: 42, turn }.draw(n, visit));
        assert_eq!(also(0), [154, 368, 455, 14, 331, 773, 493]);
        assert_eq!(also(1), [368, 766, 52, 178, 727, 21, 53]);
        for (seed, draw) in [(2200, 499), (1618, 500)] {
            assert_eq!(Rolls { seed, turn: 0 }.draw(n, 0), draw);
        }
        let high = Rolls {
            seed: u64::MAX,
            turn: i64::MIN,
        };
        assert_eq!(high.draw(NonZeroU32::MAX, i64::MAX), 204);
        assert_eq!(high.after(-1), Err(OutOfRange));
        assert_eq!(
            Rolls {
                turn: i64::MAX,
                ..high
            }
            .after(1),
            Err(OutOfRange)
        );
    }

    #[test]
    fn a_launch_uses_both_halves_of_both_numbers_in_lowest_terms() {
        let n = NonZeroU32::new(17).unwrap();
        for (a, b, seed, expected) in [
            (6, 4, 11_858_390_643_702_293_359, [88, 772, 436]),
            (-3, 2, 15_554_561_828_947_045_221, [358, 302, 479]),
            (
                (1 << 70) + 3,
                (1 << 71) + 1,
                15_894_975_458_108_698_628,
                [502, 49, 968],
            ),
        ] {
            let start = Rolls::launch(42, Quarters::from_ratio(a, b).unwrap());
            assert_eq!(start.seed, seed);
            assert_eq!(
                [0, 1, 2].map(|t| start.after(t).unwrap().draw(n, 0)),
                expected
            );
        }
    }
}
