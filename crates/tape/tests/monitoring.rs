//! A microphone and speakers with independently timed callbacks.
use std::f64::consts::TAU;
use tape::{Shape, ear};

const RATE: u32 = 48_000;
const BLOCK: u32 = 256;
const ZERO: u64 = 300_000_000_000;

fn at(frame: u32) -> u64 {
    ZERO + u64::from(frame) * 1_000_000_000 / u64::from(RATE)
}

fn sample(frame: u32) -> [f32; 3] {
    [
        0.25,
        f32::from((frame % 7919) as u16) / 8192.0,
        -f32::from((frame % 1237) as u16) / 2048.0,
    ]
}

#[test]
fn two_tracks_hear_their_channels_to_the_bit_even_when_the_ring_goes_round() {
    let (mut mic, inlet) = ear(Shape {
        rate: RATE,
        channels: 3,
    });
    let live = inlet.live();
    let mut both = live.reader(1, true, RATE);
    let mut one = live.reader(2, false, RATE);
    assert_eq!(both.delay(), None);
    for block in 0..400 {
        let start = block * BLOCK;
        let samples = (start..start + BLOCK).flat_map(sample).collect::<Vec<_>>();
        // A third of a frame of uncertainty at either end.
        let jitter = (u64::from(block) * 1087) % 13_800;
        mic.hear(&samples, at(start) + jitter);
        let heard = at(start + 768) + 13_800 - jitter;
        both.begin(heard, BLOCK as usize);
        one.begin(heard, BLOCK as usize);
        for offset in 0..BLOCK {
            let (stereo, mono) = (both.next_frame(), one.next_frame());
            if block >= 2 {
                // 256 to fill, 512 to the speakers, 32 to read between samples.
                let [_, left, right] = sample(start + offset - 32);
                assert_eq!(stereo.map(f32::to_bits), [left, right].map(f32::to_bits));
                assert_eq!(mono.map(f32::to_bits), [right, right].map(f32::to_bits));
            }
        }
    }
    assert!((both.delay().unwrap() - 1000.0 / 60.0).abs() < 0.02);
}

#[test]
fn a_gap_in_either_clock_a_stalled_input_and_a_restart_fade() {
    let (mut mic, inlet) = ear(Shape {
        rate: RATE,
        channels: 1,
    });
    let mut hear = inlet.live().reader(0, false, RATE);
    let mut last = 0.0_f32;
    for block in 0..20 {
        let when = (block + u32::from(block >= 5)) * BLOCK;
        let level = if (5..12).contains(&block) { -1.0 } else { 1.0 };
        if block != 9 {
            let start = when + if block >= 12 { BLOCK } else { 0 };
            mic.hear(&[level; BLOCK as usize], at(start));
        }
        if block == 16 {
            hear.reset();
        }
        let output = when + if block >= 7 { BLOCK } else { 0 };
        hear.begin(at(output + 2 * BLOCK), BLOCK as usize);
        for _ in 0..BLOCK {
            let [now, _] = hear.next_frame();
            assert!((last - now).abs() <= 0.04, "block {block}: {last} to {now}");
            last = now;
        }
        if block == 9 {
            assert_eq!(last.to_bits(), 0);
        } else if matches!(block, 3 | 6 | 11 | 15 | 19) {
            assert_eq!(last.to_bits(), level.to_bits());
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "positive times over a few seconds"
)]
fn jittery(seconds: f64, tick: u32) -> u64 {
    ZERO + (seconds * 1e9) as u64 + u64::from(tick * 3181 % 13_700)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "samples are between -1 and 1"
)]
fn tone(turn: f64) -> [f32; 2] {
    [libm::cos(turn) as f32, libm::sin(turn) as f32]
}

#[test]
fn a_tone_keeps_its_level_pitch_and_delay_between_two_unsteady_clocks() {
    let out = f64::from(RATE);
    let angle = TAU * 997.0;
    let [cos, sin] = tone(angle / out);
    for (rate, ppm) in [
        (RATE, 250.0),
        (RATE, -250.0),
        (RATE, -25.0),
        (RATE, 25.0),
        (44_100, 250.0),
        (44_100, -250.0),
        (44_100, 0.0),
    ] {
        let (mut mic, inlet) = ear(Shape { rate, channels: 2 });
        let mut reader = inlet.live().reader(0, true, RATE);
        let input = f64::from(rate) * (1.0 + ppm / 1e6);
        let mut sent = 0;
        let mut last = [0.0; 2];
        let mut late = None;
        for block in 0..4000 {
            let start = block * BLOCK;
            let now = 0.02 + f64::from(start) / out;
            while f64::from(sent + BLOCK) / input <= now {
                let samples = (sent..sent + BLOCK)
                    .flat_map(|frame| tone(angle * f64::from(frame) / input))
                    .collect::<Vec<_>>();
                mic.hear(&samples, jittery(f64::from(sent) / input, sent / BLOCK));
                sent += BLOCK;
            }
            reader.begin(jittery(now + 0.01, block), BLOCK as usize);
            for step in 0..BLOCK {
                let [a, b] = last;
                last = reader.next_frame();
                let [x, y] = last;
                if start >= RATE {
                    assert!(
                        (x * x + y * y - 1.0).abs() < 0.000_05,
                        "{rate} {ppm} block {block}"
                    );
                    let error = (x - (a * cos - b * sin))
                        .abs()
                        .max((y - (b * cos + a * sin)).abs());
                    assert!(
                        error < 0.000_16,
                        "{rate} {ppm} block {block}: step off {error}"
                    );
                }
                if start >= RATE * 14 {
                    let delay = reader.delay().unwrap() / 1000.0;
                    assert!(
                        (0.015..0.025).contains(&delay),
                        "{rate} {ppm} {block}: {delay}"
                    );
                    let steady = *late.get_or_insert(delay);
                    assert!((delay - steady).abs() * out < 1.5);
                    let [cx, cy] = tone(angle * (now + 0.01 + f64::from(step) / out - steady));
                    assert!((x - cx).abs().max((y - cy).abs()) < 0.1);
                }
            }
        }
    }
}

#[test]
fn the_top_of_the_band_passes_and_what_would_fold_back_does_not() {
    for (rate, sent, asked, hz, delay) in [
        (44_100, 147, 160, 20_000., 197),
        (96_000, 256, 128, 20_000., 360),
        (96_000, 256, 128, 30_000., 360),
    ] {
        let (mut mic, inlet) = ear(Shape { rate, channels: 2 });
        let mut reader = inlet.live().reader(0, true, RATE);
        let angle = TAU * hz;
        for block in 0..16 {
            let when = at(block * asked);
            let samples = (block * sent..(block + 1) * sent)
                .flat_map(|frame| tone(angle * f64::from(frame) / f64::from(rate)))
                .collect::<Vec<_>>();
            mic.hear(&samples, when);
            reader.begin(at((block + 1) * asked), asked as usize);
            for step in 0..asked {
                let [a, b] = reader.next_frame();
                if block >= 3 {
                    let time = f64::from((block + 1) * asked + step) / f64::from(RATE)
                        - f64::from(delay) / f64::from(rate);
                    let [x, y] = if hz < 24_000. {
                        tone(angle * time)
                    } else {
                        [0.0; 2]
                    };
                    let error = (x - a).abs().max((y - b).abs());
                    assert!(error < 0.000_02, "{rate} {hz} at {step}: {error}");
                }
            }
        }
    }
}

#[test]
fn missing_channels_and_bad_samples_are_silent() {
    let (mut mic, inlet) = ear(Shape {
        rate: RATE,
        channels: 1,
    });
    let mut gone = inlet.live().reader(0, true, RATE);
    let mut valid = inlet.live().reader(0, false, RATE);
    for block in 0..4 {
        let samples = [f32::NAN, 0.25, f32::INFINITY, f32::NEG_INFINITY].repeat(64);
        mic.hear(&samples, at(block * BLOCK));
        for reader in [&mut gone, &mut valid] {
            reader.begin(at((block + 1) * BLOCK), BLOCK as usize);
        }
        for step in 0..BLOCK {
            let output = valid.next_frame();
            assert_eq!(gone.next_frame().map(f32::to_bits), [0; 2]);
            if block >= 2 {
                let expected = if step % 4 == 1 { 0.25_f32 } else { 0.0 };
                assert_eq!(output.map(f32::to_bits), [expected.to_bits(); 2]);
            }
        }
    }
}

#[test]
fn a_new_stage_in_the_last_224_frames_keeps_the_same_delay() {
    let (mut mic, inlet) = ear(Shape {
        rate: RATE,
        channels: 1,
    });
    let mut reader = inlet.live().reader(0, false, RATE);
    for start in [0, 480, 960] {
        let frames = (start..start + 480)
            .map(|i| sample(i)[1])
            .collect::<Vec<_>>();
        mic.hear(&frames, at(start));
        let skipped = if start == 0 { 256 } else { 0 };
        reader.begin(at(start + 480 + skipped), (480 - skipped) as usize);
        for step in skipped..480 {
            let heard = reader.next_frame();
            if start > 0 {
                assert_eq!(heard[0].to_bits(), sample(start + step - 32)[1].to_bits());
            }
        }
        assert!((reader.delay().unwrap() * 48.0 - 512.0).abs() < 0.001);
    }
}

#[test]
fn a_jump_crossfades_the_two_stretches_if_both_are_there() {
    let (mut mic, inlet) = ear(Shape {
        rate: RATE,
        channels: 1,
    });
    let mut reader = inlet.live().reader(0, false, RATE);
    // The missing output buffer is a whole number of periods. The input
    // carried on, so even in the fade the two sounds have to agree.
    let samples = [-0.5_f32, 0.5].repeat(128);
    for block in 0..6 {
        mic.hear(&samples, at(block * BLOCK));
        if block != 4 {
            reader.begin(at((block + 1) * BLOCK), BLOCK as usize);
            for sample in &samples {
                let heard = reader.next_frame();
                if block >= 3 {
                    assert_eq!(heard[0].to_bits(), sample.to_bits());
                }
            }
        }
    }
}

#[test]
fn a_gap_does_not_give_up_room_already_taken() {
    let (mut mic, inlet) = ear(Shape {
        rate: RATE,
        channels: 1,
    });
    let mut reader = inlet.live().reader(0, false, RATE);
    for block in 0..10 {
        let start = block * BLOCK;
        // The input drops a buffer. The same time from arrival to output
        // must still be allowed for what comes after the gap.
        let input = if block < 4 { start } else { start + BLOCK };
        mic.hear(&[0.5; BLOCK as usize], at(input));
        reader.begin(at(start + 4 * BLOCK), BLOCK as usize);
        for _ in 0..BLOCK {
            reader.next_frame();
        }
        if block == 3 || block == 9 {
            assert!((reader.delay().unwrap() * 48.0 - 1056.0).abs() < 0.001);
        }
    }
}

#[test]
fn unknown_times_fade_without_teaching_the_reader_a_false_delay() {
    let (mut mic, inlet) = ear(Shape {
        rate: RATE,
        channels: 1,
    });
    let mut reader = inlet.live().reader(0, false, RATE);
    let mut last = 0.0_f32;
    for block in 0..20 {
        let start = block * BLOCK;
        let input = if block == 13 { u64::MAX } else { at(start) };
        mic.hear(&[1.0; BLOCK as usize], input);
        let heard = match block {
            4 => 0,
            8 => u64::MAX,
            _ => at(start + BLOCK),
        };
        reader.begin(heard, BLOCK as usize);
        for _ in 0..BLOCK {
            let [now, _] = reader.next_frame();
            assert!((last - now).abs() <= 0.02);
            last = now;
        }
        if matches!(block, 4 | 8 | 13) {
            assert_eq!(reader.delay(), None);
            assert_eq!(last.to_bits(), 0);
        }
        if matches!(block, 3 | 7 | 12 | 19) {
            assert!((reader.delay().unwrap() - 6.0).abs() < 0.001);
            assert_eq!(last.to_bits(), 1.0_f32.to_bits());
        }
    }
}

#[test]
fn every_buffer_size_passes_whole_samples_and_only_waits_for_its_own_frames() {
    for size in [32, 64, 128, 256, 512, 1024] {
        let (mut mic, inlet) = ear(Shape {
            rate: RATE,
            channels: 1,
        });
        let mut reader = inlet.live().reader(0, false, RATE);
        for block in 0..10 {
            let start = block * size;
            let samples = (start..start + size)
                .map(|i| sample(i)[1])
                .collect::<Vec<_>>();
            mic.hear(&samples, at(start));
            reader.begin(at(start + size), size as usize);
            for step in 0..size {
                let output = reader.next_frame();
                if block >= 3 {
                    let expected = sample(start + step - 32)[1].to_bits();
                    assert_eq!(output.map(f32::to_bits), [expected; 2]);
                }
            }
        }
        let delay = reader.delay().unwrap() * 48.0;
        assert!(
            (delay - f64::from(size + 32)).abs() < 0.001,
            "{size}: {delay}"
        );
    }
}

#[test]
fn passing_a_buffer_boundary_with_different_clocks_never_runs_out_of_sound() {
    let angle = TAU * 997.0;
    let out = f64::from(RATE);
    let [cos, sin] = tone(angle / out);
    for size in [32, 64, 128, 256, 512, 1024] {
        // The slower input occasionally has nothing for a whole output
        // callback. Start at different places so this happens during playback.
        for (rate, ppm, phase, packet) in [
            (RATE, -250.0, 8, size),
            (RATE, -250.0, 2, size),
            (RATE, -250.0, 1, size),
            (RATE, -25.0, 2, size),
            (RATE, -25.0, 1, 32),
            (RATE, 250.0, 14, size),
            (44_100, -250.0, 8, size),
            (44_100, 250.0, 2, size),
        ] {
            let (mut mic, inlet) = ear(Shape { rate, channels: 2 });
            let mut reader = inlet.live().reader(0, true, RATE);
            let input = f64::from(rate) * (1.0 + ppm / 1e6);
            let began = f64::from(3 * packet + phase * packet / 16) / input;
            let mut sent = 0;
            let mut last = [0.0; 2];
            for block in 0..(RATE * 4 / size) {
                let start = block * size;
                let now = began + f64::from(start) / out;
                while f64::from(sent + packet) / input <= now {
                    let samples = (sent..sent + packet)
                        .flat_map(|frame| tone(angle * f64::from(frame) / input))
                        .collect::<Vec<_>>();
                    mic.hear(&samples, jittery(f64::from(sent) / input, sent / packet));
                    sent += packet;
                }
                reader.begin(jittery(now + 0.01, block), size as usize);
                for _ in 0..size {
                    let [a, b] = last;
                    last = reader.next_frame();
                    if start >= RATE {
                        let [x, y] = last;
                        let error = (x - (a * cos - b * sin))
                            .abs()
                            .max((y - (b * cos + a * sin)).abs());
                        assert!(
                            error < 0.000_16 && (x * x + y * y - 1.0).abs() < 0.000_05,
                            "{size} frames, {rate} Hz {ppm} ppm, block {block}: {error}"
                        );
                    }
                }
            }
        }
    }
}
