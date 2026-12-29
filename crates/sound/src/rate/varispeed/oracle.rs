//! Independent, direct convolution at the exact requested position.
//! No interpolation tables, kernel helpers or positions from the reader.

#![expect(clippy::print_stdout, reason = "report coverage and measured errors")]

use super::{Frame, Plan, Sound, cases::tone};
use std::f64::consts::PI;

fn integral(x: f64) -> f64 {
    (0..64)
        .map(|i| libm::exp(x * libm::cos(PI * (f64::from(i) + 0.5) / 64.0)))
        .sum::<f64>()
        / 64.0
}

pub(super) fn direct(source: &[Frame], position: f64, band: f64) -> [f64; 2] {
    let mut total = 0.0;
    let mut sides = [0.0; 2];
    // Test bands are no wider than 8 and test sources at most 847 frames.
    for at in -522..1370 {
        let offset = (f64::from(at) - position) / band;
        if offset.abs() < 65.0 {
            let kernel = integral(14.0 * (1.0 - offset * offset / 4225.0).sqrt()) - 1.0;
            let angle = 0.93 * PI * offset;
            let w = kernel
                * if angle == 0.0 {
                    1.0
                } else {
                    libm::sin(angle) / angle
                };
            total += w;
            if let Some(s) = usize::try_from(at).ok().and_then(|i| source.get(i)) {
                sides[0] += w * f64::from(s[0]);
                sides[1] += w * f64::from(s[1]);
            }
        }
    }
    sides.map(|s| s / total)
}

#[test]
fn the_sample_oracle_includes_short_and_fractional_reversed_tails() {
    let mut worst = 0.0_f64;
    let mut count = 0_u32;
    // Frequencies of the low-pass kernels are written out by hand.
    for (from, to, p, q, band) in [
        (44_100, 48_000, 1, 2, 1.0),
        (48_000, 44_100, 2, 1, 70.0 / 32.0),
        (44_100, 48_000, 3, 2, 45.0 / 32.0),
        (96_000, 48_000, 1_059_463, 1_000_000, 68.0 / 32.0),
        (48_000, 48_000, 1_000_001, 1_000_000, 33.0 / 32.0),
        (192_000, 48_000, 2, 1, 8.0),
    ] {
        let plan = Plan::new(from, to, (p, q)).unwrap();

        let step = (f64::from(from) * f64::from(p)) / (f64::from(to) * f64::from(q));
        for len in [1_u32, 3, 847] {
            let mut source = tone(0.276_713, len);
            source[0] = [0.75, -0.25];
            source[len as usize / 2] = [-0.5, 0.375];
            let original = Sound::new(from, source.clone());
            let end = (u128::from(len) * u128::from(to) * u128::from(q))
                .div_ceil(u128::from(from) * u128::from(p));
            let end = i32::try_from(end).unwrap();
            for reverse in [false, true] {
                let mut r = plan.prepare(&original, 0..source.len(), reverse).unwrap();
                for k in [
                    -1,
                    0,
                    1,
                    2,
                    3,
                    end / 3,
                    end / 2,
                    end - 3,
                    end - 2,
                    end - 1,
                    end,
                ] {
                    let t = f64::from(k) * step;
                    let position = if reverse { f64::from(len - 1) - t } else { t };
                    let want = if (0..end).contains(&k) {
                        direct(&source, position, band)
                    } else {
                        [0.0; 2]
                    };
                    let mut out = [[0.0; 2]];
                    r.render(i64::from(k), &mut out, crate::Patience::None);
                    for (s, v) in out[0].into_iter().zip(want) {
                        let error = (f64::from(s) - v).abs();
                        assert!(
                            error < 1.5e-6,
                            "error {error} at {position}, step {step}, length {len}"
                        );
                        worst = worst.max(error);
                    }
                    count += 1;
                }
            }
        }
    }
    println!("direct oracle {count} positions, max error {worst:.9e}");
}
