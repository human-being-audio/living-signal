//! The clock of a pitched reading. Distances and gains by hand.

use timing::{Anchor, BeatMap, Grain, Motion, Period, Quarters as Q};

const STEP: i64 = 1 << 52;
const UNIT: i128 = 1 << 59;

fn basic() -> Grain {
    Grain {
        first: 0,
        last: 23_999,
        lag: 640,
        guard: 192,
        step: STEP,
        age: 0,
    }
}

fn place(frame: i64) -> Motion {
    Motion {
        place: frame << 24,
        step: 0,
        bend: 0,
    }
}

#[test]
fn a_beat_at_174_preserves_a_period_and_the_space_between_two_microphones() {
    let grain = basic();
    let heads = grain.at(place(4_640), 0).unwrap();
    let later = Grain { age: 3200, ..grain }.at(place(4_640), 0).unwrap();
    assert_eq!(later.left, 4_480 * UNIT);
    assert_eq!(later.right, 5_120 * UNIT);
    assert_eq!(later.mix.to_bits(), (5.0_f64 / 32.0).to_bits());
    assert_eq!(heads.left, 4_480 * UNIT);
    for n in 0..=7 {
        // At the next hit the unrounded position is already
        // 0.4 frames into the second interval.
        let mut at = place(24_000);
        at.place += (8 + 29 * n) * (1 << 24) / 20;
        let head = Grain {
            first: 24_000,
            last: 47_999,
            age: n,
            ..grain
        }
        .at(at, 0)
        .unwrap();
        assert_eq!(head.left, i128::from(24_000 + n) * UNIT);
        assert_eq!(head.left, head.right);
    }
}

#[test]
fn the_step_is_independent_of_the_song_tempo() {
    assert_eq!(Grain::step(48_000, 48_000, 0, false), Some(STEP));
    assert_eq!(Grain::step(96_000, 48_000, 1200, true), Some(-4 * STEP));
    assert_eq!(Grain::step(44_100, 44_100, -1200, false), Some(STEP / 2));
    assert_eq!(Grain::step(192_000, 48_000, 1200, false), Some(8 * STEP));
    assert_eq!(Grain::step(192_001, 48_000, 1200, false), None);
    assert_eq!(Grain::step(48_000, 48_000, -1201, true), None);
    assert_eq!(Grain::step(48_000, 0, 0, true), None);
    let mut last = 0;
    for cents in -1200..=1200 {
        let now = Grain::step(48_000, 48_000, cents, false).unwrap();
        assert!(now > last);
        last = now;
    }
}

#[test]
fn no_shift_can_leave_the_interval_or_repeat_the_attack() {
    // Exhaust all legal shifts in the first 24 lengths at whole
    // and half-frame positions, including a clock far into a hold.
    let mut count = 0;
    for size in 2..=24_u32 {
        for lag in 1..=size / 2 {
            let guard = lag.min(size / 4);
            if 2 * lag + guard > size {
                continue;
            }
            for backwards in [false, true] {
                let sign = if backwards { -1_i64 } else { 1 };
                let start = if backwards { 100 + size - 1 } else { 100 };
                let last = if backwards { 100 } else { 100 + size - 1 };
                for age in [0, 1, 2, 5, 7, 13, 24, 120, 1_i64 << 50] {
                    let grain = Grain {
                        first: start,
                        last,
                        step: sign * STEP / 2,
                        age,
                        lag,
                        guard,
                    };
                    for half in 0..2 * size {
                        let mut p = place(start.into());
                        p.place += (sign * i64::from(half)) << 23;
                        let heads = grain.at(p, 0).unwrap();
                        assert!((0.0..=1.0).contains(&heads.mix));
                        for y in [heads.left, heads.right] {
                            let distance = (y - i128::from(start) * UNIT) * i128::from(sign);
                            assert!((0..i128::from(size) * UNIT).contains(&distance));
                            if distance < i128::from(guard) * UNIT {
                                assert_eq!(distance, i128::from(age) * UNIT / 2);
                            }
                        }
                        count += 1;
                    }
                }
            }
        }
    }
    assert_eq!(count, 65_664);
}

#[test]
fn attack_boundaries_run_in_listening_order_and_have_to_fit() {
    let point = |beat, frame| Anchor {
        beat: Q::whole(beat),
        frame,
    };
    let map = BeatMap::new(48_000, vec![point(0, 0), point(4, 96_000)]).unwrap();
    let one = Period { at: 0, lag: 640 };
    let two = Period {
        at: 24_000,
        lag: 512,
    };
    let both = [one, two];
    for bad in [
        vec![],
        vec![two],
        vec![one, one],
        vec![one, Period { at: 100, lag: 1 }],
        vec![one, Period { at: 96_000, lag: 1 }],
        vec![Period { at: 0, lag: 0 }],
        vec![Period { at: 0, lag: 4097 }],
    ] {
        assert!(map.clone().with_periods(96_000, 0, &bad, &both).is_none());
        assert!(map.clone().with_periods(96_000, 0, &both, &bad).is_none());
    }
    let map = map.with_periods(96_000, 0, &both, &both).unwrap();
    let (at, next) = map.attack(Q::ZERO, false).unwrap();
    assert_eq!((at.first, at.last, next), (0, 23_999, Some(Q::whole(1))));
    let (at, next) = map.attack(Q::whole(3), true).unwrap();
    assert_eq!((at.first, at.last, next), (71_999, 0, None));
    assert_eq!(at.beat, Q::whole(3));
}

#[test]
fn the_last_attack_and_sample_that_fit_can_be_addressed_in_either_direction() {
    let map = BeatMap::new(
        48_000,
        vec![
            Anchor {
                beat: Q::ZERO,
                frame: 0,
            },
            Anchor {
                beat: Q::whole(131_072),
                frame: 4_294_967_296,
            },
        ],
    )
    .unwrap();
    let mut many: Vec<_> = (0..65_535).map(|at| Period { at, lag: 0 }).collect();
    many.push(Period {
        at: 65_535,
        lag: 4096,
    });
    let big = map
        .clone()
        .with_periods(4_294_967_296, 0, &many, &many)
        .unwrap();
    let (first, _) = big.attack(Q::whole(131_072), true).unwrap();
    assert_eq!((first.first, first.last), (u32::MAX, u32::MAX));
    let (last, next) = big.attack(Q::whole(131_072), false).unwrap();
    assert_eq!((last.first, last.last, next), (65_535, u32::MAX, None));
    assert!(big.has_attack(65_535, false));
    assert!(big.has_attack(u32::MAX - 65_535, true));
    many.push(Period {
        at: u32::MAX,
        lag: 0,
    });
    assert!(
        map.clone()
            .with_periods(4_294_967_296, 0, &many, &many[..65_536])
            .is_none()
    );
    assert!(
        map.with_periods(4_294_967_296, 0, &many[..65_536], &many)
            .is_none()
    );
}
