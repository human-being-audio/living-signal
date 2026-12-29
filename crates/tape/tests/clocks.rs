//! Clocks that are wrong, and what can be known from looking at them.

use tape::{Curve, Moment};

/// A clock that is so many parts in a million too fast, and gets faster by so many every
/// minute. Reading it goes wrong by up to so much of a frame.
struct Card {
    rate: f64,
    fast: f64,
    faster: f64,
    unsteady: f64,
}

impl Card {
    /// Its frame after so many seconds.
    fn frame(&self, seconds: f64) -> f64 {
        let more = self.fast * seconds + self.faster * seconds * seconds / 120.0;
        (seconds + more / 1e6) * self.rate
    }

    /// Looked at ten times a second, from a few minutes after the computer began to count.
    #[expect(clippy::cast_possible_truncation, reason = "it is a few minutes")]
    fn moments(&self, seconds: u32) -> Vec<Moment> {
        let mut dice = 1_u64;
        let moment = |tick: u32| {
            dice = dice
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let error = f64::from((dice >> 32) as u32) / f64::from(u32::MAX);
            let seconds = f64::from(tick) / 10.0;
            let whole = self.frame(seconds).floor();
            let since =
                (self.frame(seconds) - whole + (error - 0.5) * 2.0 * self.unsteady) / self.rate;
            Moment {
                frame: whole as i64,
                nanos: ((300.0 + seconds - since) * 1e9) as i64,
            }
        };
        (0..seconds * 10).map(moment).collect()
    }

    /// The most that a curve is wrong by in the seconds from 0 on, in frames.
    fn worst(&self, curve: &Curve, seconds: u32) -> f64 {
        let apart = |tick: u32| {
            let seconds = f64::from(tick) / 7.0;
            (curve.at((300.0 + seconds) * 1e9) - self.frame(seconds)).abs()
        };
        (0..seconds * 7).map(apart).fold(0.0, f64::max)
    }
}

const STEADY: Card = Card {
    rate: 48_000.0,
    fast: 0.0,
    faster: 0.0,
    unsteady: 0.3,
};

#[test]
fn a_clock_that_is_wrong_is_followed_to_a_part_of_a_frame() {
    for fast in [-180.0, -20.0, 0.0, 0.5, 90.0] {
        let card = Card { fast, ..STEADY };
        let curve = Curve::frames(&card.moments(200), 48_000).unwrap();
        let worst = card.worst(&curve, 200);
        assert!(worst < 0.1, "{fast} in a million: {worst} frames off");
    }
}

#[test]
fn one_that_gets_warm_is_followed_too() {
    // After an hour it has gained 20 parts in a million, and is 1,728 frames ahead.
    let card = Card {
        fast: 30.0,
        faster: 20.0 / 60.0,
        ..STEADY
    };
    let curve = Curve::frames(&card.moments(3_600), 48_000).unwrap();
    let worst = card.worst(&curve, 3_600);
    assert!(worst < 0.1, "{worst} frames off");
}

#[test]
fn a_short_look_says_when_but_not_how_fast() {
    let card = Card {
        fast: 100.0,
        ..STEADY
    };
    let moments = card.moments(2);
    let curve = Curve::frames(&moments, 48_000).unwrap();
    let steady = curve.at(400e9) - curve.at(300e9);
    assert!((steady - 4_800_000.0).abs() < 1e-3, "{steady}");
    assert!(card.worst(&curve, 2) < 6.0);
    // Even one moment is something to go by, and none is nothing.
    let one = Curve::frames(&moments[..1], 48_000).unwrap();
    let second = one.at(301e9) - one.at(300e9);
    assert!((second - 48_000.0).abs() < 1e-6);
    assert_eq!(Curve::frames(&[], 48_000), None);
}

#[test]
fn there_and_back_is_the_same_place() {
    let card = Card {
        fast: -75.0,
        ..STEADY
    };
    let moments = card.moments(120);
    let there = Curve::frames(&moments, 48_000).unwrap();
    let back = Curve::nanos(&moments, 48_000).unwrap();
    for second in 0..130 {
        let nanos = (298.0 + f64::from(second)) * 1e9;
        let apart = (back.at(there.at(nanos)) - nanos).abs();
        assert!(apart < 100.0, "{apart} ns at second {second}");
    }
}
