//! The expected result is the analytic time and frequency of a unit
//! quadrature pair, or zero after folding. Do not query the filter.
//! Run with `cargo run --release -p sound --example speed_sweep`.
#![expect(clippy::print_stdout, reason = "report coverage and measured errors")]

use sound::{Frame, Patience, Sound, varispeed::Plan};
use std::f64::consts::TAU;

#[expect(
    clippy::cast_possible_truncation,
    reason = "test signal as ordinary PCM"
)]
fn tone(turns: f64, frames: u32) -> Vec<Frame> {
    (0..frames)
        .map(|i| {
            let t = TAU * turns * f64::from(i);
            [libm::sin(t) as f32, libm::cos(t) as f32]
        })
        .collect()
}

#[derive(Default)]
struct Sweep {
    count: u32,
    peak: f64,
    worst: f64,
    at: (f64, f64),
}

impl Sweep {
    fn add(&mut self, step: f64, turns: f64, peak: f64, energy: f64) {
        self.count += 1;
        self.peak = self.peak.max(peak);
        if energy > self.worst {
            self.worst = energy;
            self.at = (step, turns);
        }
    }

    fn check(&self, name: &str) {
        println!(
            "{name} n={} peak={:.9e} worst={:.3} dB at {:?}",
            self.count,
            self.peak,
            10.0 * libm::log10(self.worst),
            self.at
        );
        assert!(self.count > 0);
        assert!(self.worst < 1e-12);
        assert!(self.peak < 1.5e-6);
    }
}

fn error<const FRAMES: usize>(
    plan: Plan,
    rate: u32,
    step: f64,
    turns: f64,
    folded: bool,
    reverse: bool,
) -> (f64, f64) {
    let at = turns / step.max(1.0);
    let frames = f64::from(u32::try_from(FRAMES).expect("small window"));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded test rates"
    )]
    let age = (128.0 / step.min(1.0)).ceil() as u32;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded test lengths"
    )]
    let count = ((f64::from(age * 2) + frames) * step).ceil() as u32;
    let signal = tone(at, count);
    let len = signal.len();
    let src = Sound::new(rate, signal);
    let mut r = plan
        .prepare(&src, 0..len, reverse)
        .expect("admitted signal");
    let mut output = [[0.0; 2]; FRAMES];
    r.render(i64::from(age), &mut output, Patience::None);
    let mut energy = 0.0;
    let mut peak = 0.0_f64;
    for (k, frame) in (age..).zip(output) {
        let t = step * f64::from(k);
        let pos = if reverse { f64::from(count - 1) - t } else { t };
        let phase = TAU * at * pos;
        let goal = if folded {
            [0.0; 2]
        } else {
            [libm::sin(phase), libm::cos(phase)]
        };
        for (v, want) in frame.into_iter().zip(goal) {
            let e = f64::from(v) - want;
            assert!(e.is_finite());
            energy += e * e;
            peak = peak.max(e.abs());
        }
    }
    (peak, energy / frames)
}

fn sweep(rates: &[(u32, u32)], speeds: &[(u32, u32)], dense: bool) {
    let mut pass = Sweep::default();
    let mut folded_band = Sweep::default();
    for &(from, to) in rates {
        for &(p, q) in speeds {
            let step = f64::from(from) * f64::from(p) / (f64::from(to) * f64::from(q));
            let plan = Plan::new(from, to, (p, q)).expect("admitted pair");

            let mut measure = |turns: f64, folded: bool, reverse: bool| {
                if turns > 0.5 * step.max(1.0) {
                    return;
                }
                let (peak, energy) = error::<512>(plan, from, step, turns, folded, reverse);
                let metric = if folded { &mut folded_band } else { &mut pass };
                metric.add(step, turns, peak, energy);
            };
            for reverse in [false, true] {
                for f in [0.0, 0.005, 0.173, 0.37, 0.410, 0.415, 20.0 / 48.0] {
                    measure(f, false, reverse);
                }
                if step > 1.0 {
                    for f in [0.5, 0.5005, 0.501, 0.51, 0.55, 0.6, 0.75, 1.0, step * 0.49] {
                        if f >= 0.5 {
                            measure(f, true, reverse);
                        }
                    }
                }
            }
            if dense && step > 1.0 {
                for i in 0..=400 {
                    measure(0.5 + f64::from(i) / 10_000.0, true, i % 2 == 1);
                    measure(0.375 + f64::from(i) / 10_000.0, false, i % 2 == 0);
                }
            }
        }
    }
    pass.check("pass");
    folded_band.check("stop");
}

fn musical_speeds_and_unusual_rate_pairs() {
    sweep(
        &[
            (4_000, 192_000),
            (8_000, 48_000),
            (11_025, 44_100),
            (22_050, 48_000),
            (32_000, 44_100),
            (44_100, 48_000),
            (48_000, 44_100),
            (48_000, 48_000),
            (48_000, 96_000),
            (88_200, 48_000),
            (96_000, 48_000),
            (176_400, 44_100),
            (192_000, 44_100),
            (352_800, 48_000),
            (384_000, 32_000),
            (384_000, 8_000),
            (384_000, 4_000),
            (1_024_000, 8_000),
        ],
        &[
            (1, 2),
            (1_000_001, 1_000_000),
            (1_059_463, 1_000_000),
            (3, 2),
            (2, 1),
        ],
        false,
    );
}

fn through_the_edge() {
    sweep(
        &[
            (44_100, 48_000),
            (48_000, 48_000),
            (96_000, 48_000),
            (192_000, 44_100),
        ],
        &[
            (1, 2),
            (1_000_001, 1_000_000),
            (1_059_463, 1_000_000),
            (3, 2),
            (2, 1),
        ],
        true,
    );
}

fn every_band() {
    let mut plans = vec![(
        8000,
        Plan::new(8000, 8000, (50_001, 100_000)).expect("below unity"),
    )];
    let mut steps = vec![0.500_01];
    for octave in 0..8 {
        let rate = 8_000_u32 << octave;
        for i in 32..64 {
            let q = 32 * 65_537;
            for p in [i * 65_537 + 1, (i + 1) * 65_537 - 1] {
                plans.push((rate, Plan::new(rate, 8_000, (p, q)).expect("admitted band")));
                steps.push(f64::from(rate) * f64::from(p) / (8000.0 * f64::from(q)));
            }
        }
    }
    let mut pass = Sweep::default();
    let mut stop = Sweep::default();
    for ((rate, plan), step) in plans.into_iter().zip(steps) {
        for (fold, turns, reverse) in [
            (false, 20.0 / 48.0, false),
            (false, 0.415, true),
            (true, 0.5, true),
            (true, 0.50125, false),
        ] {
            if fold && (step <= 1.0 || turns > step / 2.0) {
                continue;
            }
            let (peak, energy) = error::<128>(plan, rate, step, turns, fold, reverse);
            let metric = if fold { &mut stop } else { &mut pass };
            metric.add(step, turns, peak, energy);
        }
    }
    pass.check("all pass");
    stop.check("all stop");
}

fn main() {
    musical_speeds_and_unusual_rate_pairs();
    through_the_edge();
    every_band();
}
