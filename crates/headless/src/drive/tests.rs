use std::f32::consts::{PI, TAU};

use super::Drive;

// An always-running 4x reference on a plain timeline, without a ring buffer,
// priming or shared channels. Index 64 is the centre of the Blackman window.
fn kernel() -> [f32; 129] {
    let mut taps = [0.0; 129];
    for (n, tap) in (0_u16..).zip(&mut taps) {
        let position = f32::from(n);
        let angle = PI * ((position - 64.0) / 4.0);
        let sinc = if n == 64 {
            1.0
        } else {
            libm::sinf(angle) / angle
        };
        let turn = position / 128.0 * TAU;
        *tap = sinc * (0.42 - 0.5 * libm::cosf(turn) + 0.08 * libm::cosf(turn * 2.0));
    }
    let gain: f32 = taps.iter().sum();
    taps.map(|tap| tap / gain)
}

fn at(samples: &[f32], now: usize, ago: usize) -> f32 {
    now.checked_sub(ago).map_or(0.0, |n| samples[n])
}

fn reference(input: &[f32], switches: &[bool]) -> Vec<f32> {
    let taps = kernel();
    let clip = |x| libm::tanhf(x * 2.5) / libm::tanhf(2.5);
    let mut high = Vec::new();
    let mut level = 0_u8;
    let mut output = Vec::new();
    for now in 0..input.len() {
        for phase in 0..4 {
            let lifted: f32 = (phase..129)
                .step_by(4)
                .enumerate()
                .map(|(ago, n)| taps[n] * at(input, now, ago))
                .sum();
            high.push(clip(lifted * 4.0));
        }
        let wet: f32 = (0..129).map(|n| taps[n] * at(&high, now * 4, n)).sum();
        let dry = clip(at(input, now, 32));
        if now >= 32 && switches[now - 32] {
            level = (level + 1).min(64);
        } else {
            level = level.saturating_sub(1);
        }
        output.push(match level {
            0 => dry,
            64 => wet,
            _ => dry + (wet - dry) * (f32::from(level) / 64.0),
        });
    }
    output
}

#[test]
fn both_channels_match_independent_filters_even_after_the_inputs_rejoin() {
    let left: Vec<_> = (0_i16..520)
        .map(|n| f32::from((n * 43) % 119 - 59) / 31.0)
        .collect();
    let switches: Vec<_> = (0..left.len())
        .map(|n| matches!(n, 16..=169 | 215..=281 | 360..=420))
        .collect();
    let expected_left = reference(&left, &switches);
    // Cover stereo from the start, a split during a fade, a split with the
    // full filter running, and two channels identical throughout.
    for split in [0, 57, 151, 234, 319, 391, left.len()] {
        let mut right = left.clone();
        for sample in right.iter_mut().skip(split).take(17) {
            *sample = -*sample;
        }
        let expected_right = reference(&right, &switches);
        let mut drive = Drive::default();
        for (n, on) in switches.iter().copied().enumerate() {
            for side in &mut drive.sides {
                side.on = on;
            }
            let actual = drive.frame([left[n], right[n]]);
            let expected = [expected_left[n], expected_right[n]];
            assert_eq!(
                actual.map(f32::to_bits),
                expected.map(f32::to_bits),
                "split at {split}, frame {n}"
            );
        }
    }
}

#[test]
fn a_difference_of_zero_sign_survives_the_delay() {
    let mut drive = Drive::default();
    drive.frame([0.0, -0.0]);
    for _ in 1..32 {
        drive.frame([0.5, 0.5]);
    }
    let actual = drive.frame([0.5, 0.5]);
    assert_eq!(actual.map(f32::to_bits), [0, 0x8000_0000]);
}

#[test]
fn one_filter_runs_until_the_first_different_sample() {
    let mut drive = Drive::default();
    for side in &mut drive.sides {
        side.on = true;
    }
    for _ in 0..131 {
        drive.frame([0.25, 0.25]);
    }
    assert_eq!(drive.sides[0].input.next, 3);
    assert_eq!(drive.sides[1].input.next, 0);
    assert_eq!(drive.sides[1].shaped.next, 0);
    drive.frame([0.25, 0.5]);
    drive.frame([0.25, 0.25]);
    assert_eq!(drive.sides[1].input.next, 5);
}

#[test]
fn either_channel_ends_the_startup_on_the_exact_delayed_frame() {
    // Give the independently running filter 128 frames to settle
    // before the first strike. Only the switch on that strike takes
    // effect at once. Turning back one frame later must still fade.
    for early in [0, 1] {
        for back in [1, 78] {
            let mut input = [[0.; 2]; 512];
            input[137][early] = 0.75;
            for frame in &mut input[138..232] {
                *frame = [0.5, -0.25];
            }
            // After both histories have gone quiet, a second strike.
            input[412] = [0.3, 0.9];
            let on = |i| i < 137 + back || i >= 412;
            let switches: Vec<_> = (0..512).map(on).collect();
            let expected = [0, 1].map(|side| {
                let data: Vec<_> = input.iter().map(|frame| frame[side]).collect();
                let mut values = reference(&data, &switches);
                // No higher-rate output before the first switch arrives.
                values[..169].fill(0.);
                values
            });
            let mut drive = Drive::new(2);
            for (i, frame) in input.into_iter().enumerate() {
                for side in &mut drive.sides {
                    side.on = i >= 137 && on(i);
                }
                let actual = drive.frame(frame);
                let wanted = [expected[0][i], expected[1][i]];
                assert_eq!(
                    actual.map(f32::to_bits),
                    wanted.map(f32::to_bits),
                    "first on channel {early}, turn after {back}, frame {i}"
                );
            }
        }
    }
}

// Start the independent filter in silence until the oversampled
// path is fully up. Version 1 instead fades from the first frame.
fn first_strike(version: u32, data: &[[f32; 2]]) -> Vec<[u32; 2]> {
    let pad = if version == 1 { 0 } else { 96 };
    let expected = [0, 1].map(|side| {
        let mut channel = vec![0.; pad];
        channel.extend(data.iter().map(|frame| frame[side]));
        reference(&channel, &vec![true; channel.len()])
    });
    (pad + 32..pad + 128)
        .map(|i| [expected[0][i], expected[1][i]].map(f32::to_bits))
        .collect()
}

fn strike(id: project::Id) -> project::Project {
    use project::{Clip, Cut, Placement, Project, Reading, Track};
    let length = timing::Quarters::new(1, 1).expect("one beat");
    let clip = Clip {
        length,
        sounds: vec![Cut {
            reading: Reading::new(id, 0),
            ..Cut::default()
        }],
        ..Clip::default()
    };
    Project {
        clips: vec![clip.numbered()].into(),
        sounds: vec![project::Sound {
            id,
            rate: 48_000,
            channels: 2,
            frames: 1024,
            ..project::Sound::default()
        }]
        .into(),
        tracks: vec![Track {
            placements: vec![Placement {
                clip: 0,
                length,
                ..Placement::default()
            }],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    }
}

#[test]
fn a_recalled_rack_plays_the_saved_drive_from_the_first_frame() {
    use crate::{Session, Setup, Which, build_for};
    use project::{
        Device, Edit, Id, Layer, Project, RackEdit, RackPreset, Settings, Track, racks::EFFECT,
    };
    for version in [1, 2] {
        let layer = Layer::new("Wet");
        let rack = Device::rack(EFFECT, vec![layer.clone()]);
        let header = rack.id;
        let mut drive = Device::new("drive", Settings::new()).inside(&layer);
        drive.sound = version;
        drive.settings.insert("oversampling".into(), 1.into());
        let before = Project {
            tracks: vec![Track {
                devices: vec![rack, drive],
                ..Track::default()
            }]
            .into(),
            ..Project::default()
        };
        let (saved, _) = before
            .rack_preset(header, &std::collections::HashMap::new())
            .unwrap();
        let preset = RackPreset::from_text(&saved.to_text().unwrap()).unwrap();
        let file = Id::new();
        let mut p = strike(file);
        let on = Some(p.tracks[0].id);
        p.try_apply(&Edit::Rack(RackEdit::Recall { on, preset }))
            .unwrap();
        let p = Project::from_text(&p.to_text()).unwrap();
        for early in [0, 1] {
            let mut data = vec![[0.; 2]; 1024];
            data[0][early] = 0.75;
            data[1..69].fill([0.5, -0.25]);
            let expected = first_strike(version, &data);
            let sound = sound::Sound::new(48_000, data);
            let find = |id| (id == file.get()).then(|| sound.clone());
            for engine in [Which::Reference, Which::Live] {
                let setup = Setup {
                    engine,
                    ahead: 2_400,
                    warm_up: Some(480_000),
                    ..Setup::default()
                };
                let rig = build_for(&p, 48_000, None, (&|_, _| None, &find))
                    .unwrap()
                    .rig;
                let mut session = Session::new(p.song(48_000).unwrap(), rig, setup).unwrap();
                let wait = session.wait().get();
                for frames in [wait, 1, 17, 31, 47] {
                    session.render(frames).unwrap();
                }
                let heard = &session.heard()[wait as usize..];
                assert_eq!(heard.len(), expected.len());
                for (i, frame) in heard.iter().enumerate() {
                    assert_eq!(
                        frame.map(f32::to_bits),
                        expected[i],
                        "version {version}, side {early}, frame {i}"
                    );
                }
            }
        }
    }
}
