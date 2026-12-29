//! Expected positions are physical indices in the generated stereo frames.

use sound::{Frame, Sound};

const RATES: [u32; 3] = [44_100, 48_000, 96_000];

#[test]
fn impulses_and_opposite_edges_of_a_sustained_hit_are_exact() {
    for rate in RATES {
        let n = rate as usize;
        let mut frames = vec![[0.0; 2]; n];
        frames[0] = [0.5, -0.5];
        frames[2_117] = [0.0, -0.25];
        frames[9_000..15_727].fill([-0.75, 0.75]);
        frames[20_477] = [-0.5, 0.0];
        frames[n - 1] = [0.5; 2];
        let sound = Sound::new(rate, frames);
        assert_eq!(sound.attacks(false), &[0, 2_117, 9_000, 20_477, n - 1]);
        assert_eq!(sound.attacks(true), &[0, 2_117, 15_726, 20_477, n - 1]);
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "samples are single precision"
)]
fn tone(rate: u32, hz: f64) -> Vec<Frame> {
    let phase = std::f64::consts::TAU * hz / f64::from(rate);
    (0..rate)
        .map(|i| {
            let s = (libm::sin(phase * f64::from(i)) * 0.35) as f32;
            [s, -s]
        })
        .collect()
}

#[test]
fn steady_sounds_silence_and_gentle_ramps_have_no_attacks() {
    for rate in RATES {
        let ramp = (0..rate)
            .map(|i| {
                let level = f32::from(u16::try_from(i / 2).unwrap()) / 48_000.0;
                [level, -level]
            })
            .collect();
        for frames in [
            vec![[0.0; 2]; 12_000],
            vec![[-0.5, 0.5]; 12_000],
            ramp,
            tone(rate, 55.0),
            tone(rate, 440.0),
            tone(rate, 7_000.0),
        ] {
            let sound = Sound::new(rate, frames);
            assert_eq!(sound.attacks(false), &[], "{rate} forward");
            assert_eq!(sound.attacks(true), &[], "{rate} reverse");
        }
    }
}

#[test]
fn a_steady_square_or_saw_wave_does_not_mark_each_cycle() {
    for rate in RATES {
        let period = u16::try_from(rate / 40).unwrap();
        let mut frames = vec![];
        for i in (0..period).cycle().take(rate as usize) {
            let saw = f32::from(i) / f32::from(period) - 0.5;
            let square = if i < period / 2 { -0.25 } else { 0.25 };
            frames.push([saw, square]);
        }
        let sound = Sound::new(rate, frames);
        assert_eq!(sound.attacks(false), &[], "{rate} forward");
        assert_eq!(sound.attacks(true), &[], "{rate} reverse");
    }
}

#[test]
fn regular_clicks_and_short_bursts_of_noise_still_count() {
    for rate in RATES {
        let period = rate as usize / 40;
        let starts: Vec<_> = (0..36).map(|i| (i + 1) * period).collect();
        for noise in [false, true] {
            let mut frames = vec![[0.0; 2]; rate as usize];
            let mut state = 21_u32;
            for &start in &starts {
                frames[start] = [0.3, -0.3];
                if noise {
                    for i in 1..96_u16 {
                        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let hit = f32::from(96 - i) * 0.003;
                        let sample = if state >> 31 == 0 { hit } else { -hit };
                        frames[start + usize::from(i)] = [sample, -sample];
                    }
                }
            }
            let sound = Sound::new(rate, frames);
            assert_eq!(sound.attacks(false), &starts, "{rate} noise {noise}");
            if !noise {
                assert_eq!(sound.attacks(true), &starts);
            }
        }
    }
}

#[test]
#[expect(clippy::cast_possible_truncation, reason = "single precision samples")]
fn a_hit_can_cancel_the_tone_at_the_edge() {
    for rate in RATES {
        for phase in [0.23, 0.41, 0.68, 0.73] {
            let mut frames: Vec<_> = (0..rate)
                .map(|i| {
                    let turn = f64::from(i) * 440.0 / f64::from(rate) + phase;
                    let s = (libm::sin(turn * std::f64::consts::TAU) * 0.25) as f32;
                    [s, -s]
                })
                .collect();
            let hits = [
                4_100, 8_317, 12_137, 16_991, 20_202, 24_977, 28_881, 34_001, 38_671,
            ];
            for (n, at) in hits.into_iter().enumerate() {
                for i in 0..100_u16 {
                    frames[at + usize::from(i)][n % 2] += 0.02 * (1.0 - f32::from(i) / 100.0);
                }
            }
            let sound = Sound::new(rate, frames);
            assert_eq!(sound.attacks(false), &hits, "{rate} phase {phase}");
        }
    }
}

#[test]
fn repeated_quiet_hits_come_through_a_tone_and_noise() {
    for rate in RATES {
        let mut frames = tone(rate, 220.0);
        // Deterministic alternating noise. Neither channel is a clean reference.
        let mut state = 17_u32;
        for sample in frames.iter_mut().flatten() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *sample += f32::from((state >> 16) as u16) * 0.000_000_008 - 0.000_262;
        }
        let hits = [4_011, 12_060, 19_777, 25_001, 37_013];
        for (number, at) in hits.into_iter().enumerate() {
            for i in 0..192_u16 {
                let tap = 0.02 * (1.0 - f32::from(i) / 192.0);
                frames[at + usize::from(i)][number % 2] += tap;
            }
        }
        let sound = Sound::new(rate, frames);
        assert_eq!(sound.attacks(false), &hits, "{rate} Hz");
    }
}

#[test]
fn a_fast_but_smooth_fader_move_is_not_an_attack() {
    for rate in RATES {
        let mut frames = vec![[0.0; 2]; rate as usize];
        let span = u16::try_from(rate / 100).unwrap();
        for i in 0..span {
            let gain = f32::from(i) / f32::from(span);
            frames[3_000 + usize::from(i)] = [gain, -gain];
            frames[20_000 - usize::from(i)] = [gain, -gain];
        }
        frames[3_000 + usize::from(span)..=20_000 - usize::from(span)].fill([1.0, -1.0]);
        let sound = Sound::new(rate, frames);
        assert_eq!(sound.attacks(false), &[], "{rate} forward");
        assert_eq!(sound.attacks(true), &[], "{rate} reverse");
    }
}

#[test]
fn a_decay_over_a_sustained_tone_is_a_smooth_rise_in_reverse() {
    for rate in RATES {
        let mut frames = tone(rate, 220.0);
        let hits = [3_000, 9_000, 15_000, 21_000, 27_000, 33_000, 39_000];
        for at in hits {
            for i in 0..1_200_u16 {
                let tap = f32::from(1_200 - i) / 4_000.0;
                frames[at + usize::from(i)][0] += tap;
            }
        }
        let sound = Sound::new(rate, frames);
        assert_eq!(sound.attacks(false), &hits, "{rate} forward");
        assert_eq!(sound.attacks(true), &[], "{rate} reverse");
    }
}

#[test]
fn the_beginning_of_a_burst_at_a_zero_crossing_is_within_one_frame() {
    for rate in RATES {
        let mut frames = vec![[0.0; 2]; rate as usize];
        let tone = tone(rate, 550.0);
        frames[3_000..9_000].copy_from_slice(&tone[..6_000]);
        let sound = Sound::new(rate, frames);
        assert_eq!(sound.attacks(false), &[3_001]);
    }
}

#[test]
fn bad_samples_cannot_hide_an_attack_on_another_channel() {
    for rate in RATES {
        let mut frames = vec![[f32::NAN, 0.0]; 8_000];
        frames[15] = [f32::INFINITY, f32::NEG_INFINITY];
        frames[4_123][1] = -0.75;
        let sound = Sound::new(rate, frames);
        assert!(sound.whole().unwrap()[0][0].is_nan());
        for reverse in [false, true] {
            assert_eq!(sound.attacks(reverse), &[4_123]);
            assert!(std::ptr::eq(
                sound.attacks(reverse),
                sound.clone().attacks(reverse)
            ));
        }
    }
    for rate in [0, 1, u32::MAX] {
        for frames in [vec![], vec![[f32::NAN, f32::INFINITY]; 17]] {
            let sound = Sound::new(rate, frames);
            assert_eq!(sound.attacks(false), &[]);
            assert_eq!(sound.attacks(true), &[]);
        }
    }
}

#[test]
fn dense_clicks_leave_at_most_one_position_per_ten_milliseconds() {
    for (rate, gap) in [(44_100, 441), (48_000, 480), (96_000, 960)] {
        let mut frames = vec![[0.0; 2]; rate as usize];
        for (n, frame) in frames.iter_mut().step_by(137).enumerate() {
            frame[n % 2] = 1.0;
        }
        let sound = Sound::new(rate, frames);
        for reverse in [false, true] {
            let hits = sound.attacks(reverse);
            assert_ne!(hits, &[]);
            assert!(hits.len() <= 100);
            assert!(hits.iter().all(|at| *at < rate as usize && at % 137 == 0));
            assert!(hits.windows(2).all(|pair| pair[0] + gap <= pair[1]));
        }
    }
}

/// The generated break in `desktop/examples/stills.rs`. One hit per beat at 174 BPM.
fn hits(frames: usize, every: usize) -> Vec<[f32; 2]> {
    let mut state = 1_u32;
    let frame = |at: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = f32::from(u16::try_from(state >> 16).unwrap_or(0)) / 32_768.0 - 1.0;
        let gone = |since: usize, length: f32| {
            f32::from(u16::try_from(since).unwrap_or(u16::MAX)) / length
        };
        let hit = libm::expf(-gone(at % every, 4_000.0));
        let hat = 0.3 * libm::expf(-gone((at + every / 2) % every, 1_200.0));
        [noise * (0.9 * hit + hat); 2]
    };
    (0..frames).map(frame).collect()
}

#[test]
fn beat_and_hat_attacks_over_a_decaying_noise_tail() {
    for reverse in [false, true] {
        let mut frames = hits(16_552 * 8, 16_552);
        if reverse {
            frames.reverse();
        }
        let sound = Sound::new(48_000, frames);
        let attacks = sound.attacks(reverse);
        assert_eq!(attacks.len(), 16, "{attacks:?}");
        assert_eq!(sound.attacks(!reverse), &[]);
        for i in 0..16 {
            let start = i * 8_276;
            let position = if reverse {
                132_415 - attacks[15 - i]
            } else {
                attacks[i]
            };
            if i % 2 == 0 {
                assert_eq!(position, start, "beat {i}");
            } else {
                // The quiet hat can begin below the noise of the last hit.
                assert!(
                    (start..=start + 1).contains(&position),
                    "hat {i} at {position}"
                );
            }
        }
    }
}
