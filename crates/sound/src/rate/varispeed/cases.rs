#![expect(clippy::print_stdout, reason = "report coverage and measured errors")]

use super::{Frame, Patience, Plan, Refused, Sound};
use std::f64::consts::TAU;

#[expect(
    clippy::cast_possible_truncation,
    reason = "test signal as ordinary PCM"
)]
pub(super) fn tone(turns: f64, frames: u32) -> Vec<Frame> {
    (0..frames)
        .map(|i| {
            let t = TAU * turns * f64::from(i);
            [libm::sin(t) as f32, libm::cos(t) as f32]
        })
        .collect()
}

fn bits(frame: Frame) -> [u32; 2] {
    frame.map(f32::to_bits)
}

#[test]
fn a_physical_step_of_one_is_a_copy_even_in_reverse() {
    let src = [[1.0, -0.0], [0.5, -0.5], [0.25, 0.0]];
    let mut dst = [[99.0; 2]; 5];
    read((96_000, 48_000, 1, 2), &src, -1, true, &mut dst);
    assert_eq!(
        dst.map(bits),
        [[0.0; 2], src[2], src[1], src[0], [0.0; 2]].map(bits)
    );
}

#[test]
fn just_above_the_folding_frequency() {
    let src = tone(12_012.0 / 48_000.0, 4096);
    let mut dst = [[99.0; 2]; 1024];
    read((48_000, 48_000, 2, 1), &src, 512, false, &mut dst);
    let mean_square = dst
        .iter()
        .flatten()
        .map(|&s| f64::from(s) * f64::from(s))
        .sum::<f64>()
        / 1024.0;
    assert!(
        mean_square < 1e-12,
        "{} dB",
        10.0 * libm::log10(mean_square)
    );
}

fn read(
    (from, output, p, q): (u32, u32, u32, u32),
    samples: &[Frame],
    age: i64,
    reverse: bool,
    out: &mut [Frame],
) {
    let plan = Plan::new(from, output, (p, q)).unwrap();
    plan.prepare(
        &Sound::new(from, samples.to_vec()),
        0..samples.len(),
        reverse,
    )
    .unwrap()
    .render(age, out, Patience::None);
}

#[test]
fn no_other_way_to_play_an_unchanged_recording() {
    for rate in [44_100, 48_000, 96_000, 192_000] {
        assert_eq!(
            Plan::new(rate, 48_000, (17, 17)).unwrap_err(),
            Refused::Unchanged
        );
    }
}

#[test]
fn no_bad_rates_steps_ranges_or_levels() {
    for (from, to) in [
        (0, 48_000),
        (48_000, 0),
        (3_999, 4_000),
        (4_000, 4_097),
        (16_385, 256),
    ] {
        assert_eq!(Plan::new(from, to, (3, 2)).unwrap_err(), Refused::Rate);
    }
    for speed in [(0, 1), (0, 0), (1, 0), (1, 3), (201, 100), (u32::MAX, 1)] {
        assert_eq!(
            Plan::new(48_000, 48_000, speed).unwrap_err(),
            Refused::Speed
        );
    }
    assert_eq!(
        Plan::new(1_032_000, 8_000, (2, 1)).unwrap_err(),
        Refused::Cost
    );
    let p = Plan::new(48_000, 48_000, (3, 2)).unwrap();
    let a = Sound::new(48_000, vec![[0.25, 0.5]; 16]);
    for range in [
        0..0,
        0..17,
        16..17,
        8..usize::MAX,
        std::ops::Range {
            start: usize::MAX,
            end: 1,
        },
    ] {
        assert_eq!(p.prepare(&a, range, true).unwrap_err(), Refused::Bounds);
    }
    let other = Plan::new(44_100, 48_000, (3, 2)).unwrap();
    assert_eq!(other.prepare(&a, 0..16, false).unwrap_err(), Refused::Rate);
}

#[test]
fn even_the_largest_admitted_inputs_give_finite_outputs() {
    for (from, to, p, q) in [
        (44_100, 48_000, 1, 2),
        (48_000, 48_000, 1_059_463, 1_000_000),
        (96_000, 48_000, 3, 2),
        (1_024_000, 8_000, 2, 1),
    ] {
        let max = f32::MAX / 16.0;
        let pcm: Vec<_> = (0..65_536)
            .map(|i| [max, if i % 3 == 1 { max } else { -max }])
            .collect();
        let mut out = [[0.0; 2]; 256];
        read((from, to, p, q), &pcm, 0, true, &mut out);
        assert!(out.iter().flatten().all(|x| x.is_finite()));
        assert!(out[96][0] > max / 2.0);
    }
}

#[test]
fn exact_rational_seek_including_ages_above_f64_precision() {
    let mut checked = 0;
    for (from, to) in [
        (4_000, 192_000),
        (44_100, 48_000),
        (48_000, 44_100),
        (48_000, 48_000),
        (96_000, 48_000),
        (192_000, 44_100),
        (1_024_000, 8_000),
        (16_383, 4_096),
        (u32::MAX, u32::MAX),
    ] {
        for (p, q) in [
            (1, 2),
            (3, 2),
            (2, 1),
            (1_059_463, 1_000_000),
            (u32::MAX, u32::MAX - 1),
        ] {
            let plan = Plan::new(from, to, (p, q)).unwrap();
            let n = u128::from(from) * u128::from(p);
            let d = u128::from(to) * u128::from(q);
            for base in [
                0_u64,
                1 << 32,
                (1 << 53) - 17,
                i64::MAX as u64 - 1024,
                u64::MAX - 1024,
            ] {
                for k in base..base + 1024 {
                    let t = u128::from(k) * n;
                    if t / d > u128::from(u64::MAX) {
                        assert!(plan.at(k).is_none());
                    } else {
                        let pos = plan.at(k).unwrap();
                        assert_eq!(u128::from(pos.whole), t / d);
                        assert_eq!(
                            u128::from(pos.remainder) * d,
                            (t % d) * u128::from(plan.denominator)
                        );
                    }
                    checked += 1;
                }
            }
            for len in [1_u64, 2, 3, 7, 12, 31, 1024, 65_537, 230_400_000] {
                let duration = plan.duration(len).unwrap();
                let end = u128::try_from(duration).unwrap();
                let bound = u128::from(len) * d;
                assert!((end - 1) * n < bound && end * n >= bound);
            }
        }
    }
    assert_eq!(checked, 230_400);
}

fn same(left: &[Frame], right: &[Frame]) {
    assert_eq!(left.len(), right.len());
    for (i, (&a, &b)) in left.iter().zip(right).enumerate() {
        assert_eq!(bits(a), bits(b), "at {i}");
    }
}

#[test]
fn split_seek_mirror_and_never_look_outside_the_hard_interval() {
    let length = 8209;
    let source = tone(0.175_79, length);
    let mut mirrored = source.clone();
    mirrored.reverse();
    let mut guarded = vec![[f32::MAX / 16.0; 2]; 41];
    guarded.extend(&source);
    guarded.extend([[f32::MIN / 16.0; 2]; 29]);
    let mut checked = 0;
    let mut bytes = Vec::new();
    for (from, to, p, q) in [
        (44_100, 48_000, 1, 2),
        (44_100, 48_000, 3, 2),
        (48_000, 44_100, 2, 1),
        (48_000, 48_000, 3, 2),
        (96_000, 48_000, 1, 2),
        (96_000, 48_000, 1_059_463, 1_000_000),
        (192_000, 48_000, 2, 1),
        (16_383, 4_096, u32::MAX, u32::MAX - 1),
    ] {
        let plan = Plan::new(from, to, (p, q)).unwrap();

        let end = (u128::from(length) * u128::from(to) * u128::from(q))
            .div_ceil(u128::from(from) * u128::from(p));
        for reverse in [false, true] {
            let mut r = plan
                .prepare(
                    &Sound::new(from, guarded.clone()),
                    41..41 + source.len(),
                    reverse,
                )
                .unwrap();
            let mut reference = plan
                .prepare(
                    &Sound::new(from, mirrored.clone()),
                    0..source.len(),
                    !reverse,
                )
                .unwrap();
            assert_eq!(u128::try_from(r.end).unwrap(), end);
            let padded = usize::try_from(end).unwrap() + 35;
            let mut all = vec![[f32::NAN; 2]; padded];
            r.render(-17, &mut all, Patience::None);
            // For cross-target consistency runs only. The independent
            // expected samples come from the separate direct oracle.
            for sample in all.iter().flatten() {
                bytes.extend(sample.to_le_bytes());
            }
            same(&all[..17], &[[0.0; 2]; 17]);
            same(&all[padded - 18..], &[[0.0; 2]; 18]);
            let mut other = vec![[f32::NAN; 2]; padded];
            reference.render(-17, &mut other, Patience::None);
            same(&all, &other);
            for size in [1, 17, 32, 64, 128, 256, 512, 1024] {
                other.fill([f32::NAN; 2]);
                let mut age = -17;
                for out in other.chunks_mut(size) {
                    r.render(age, out, Patience::None);
                    age += i64::try_from(out.len()).unwrap();
                }
                same(&all, &other);
                checked += all.len();
            }
            for age in [i64::MIN, i64::MAX] {
                let mut dst = [[99.0; 2]; 9];
                r.render(age, &mut dst, Patience::None);
                same(&dst, &[[0.0; 2]; 9]);
            }
        }
    }
    println!(
        "partitioned stereo frames {checked}, SHA-256 {}",
        crate::hash(&bytes)
    );
}

#[test]
fn one_table_for_every_step_in_a_band() {
    use std::collections::BTreeMap;
    let mut known = BTreeMap::new();
    let original = Sound::new(96_000, vec![[0.0; 2]; 20]);
    for i in 0..1000 {
        let step = Plan::new(96_000, 48_000, (500_001 + 1501 * i, 1_000_000)).unwrap();
        let read = step.prepare(&original, 0..20, false).unwrap();
        let bank = read.bank.unwrap();
        if let Some(earlier) = known.insert(step.band.unwrap(), bank) {
            assert!(std::ptr::eq(earlier, bank));
        }
    }
    assert_eq!(known.len(), 64);
}
