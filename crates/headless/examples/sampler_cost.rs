//! Repeated eight-key attacks on top of a bass. No sound device.
//! Run with `cargo run --release -p headless --example sampler_cost`.
//! Check every frame for both callback sizes, outside the timing.

#![expect(clippy::print_stdout, reason = "the measurement is a CSV table")]

use headless::{Frame, Player, Setup, Which, build_for};
use project::{
    Clip, Device, Layer, Note, Placement, Project, Reading, Settings, Sound, Track,
    racks::INSTRUMENT,
};
use std::{path::Path, time::Instant};
use timing::Quarters;
use touch::Tuning;

const RATE: u32 = 48_000;
const EVERY: u32 = 2048;
const WARM: usize = 4096;
const RUN: usize = 1 << 20;

fn q(n: u32) -> Quarters {
    Quarters::new(i64::from(n), 24000).expect("120 bpm")
}

fn layered(shot: bool) -> (Project, sound::Sound) {
    let file = Sound::new(Path::new("Pulse.wav"), "00".repeat(32), (RATE, 8192, 2));
    let frames = (0..8192_u16)
        .map(|i| {
            let v = f32::from((i % 127) * 53 % 127) / 4096. - 0.015_625;
            [v, -v]
        })
        .collect();
    let bass = Layer::new("Bass");
    let bite = Layer::new("Bite");
    let mut sample = Device::sampler(Reading::new(file.id, 0)).inside(&bite);
    sample
        .settings
        .insert("one_shot".into(), u8::from(shot).into());
    let devices = vec![
        Device::rack(INSTRUMENT, vec![bass.clone(), bite]),
        Device::new("bass", Settings::new()).inside(&bass),
        sample,
    ];
    // Near the next octave, each reader needs the wide filter. A
    // repeated chord fills all eight tails. Release halfway through
    // the preceding 64-frame block so the two modes differ.
    let notes = (0..8_u8)
        .map(|i| Note {
            key: 60 + i,
            length: q(EVERY - 32),
            tuning: Tuning::new(
                12 * (1 << 25) - (8 - i32::from(i)) * (1 << 20) - i32::from(i) * (1 << 25),
            ),
            ..Note::default()
        })
        .collect();
    let p = Project {
        speed: Quarters::whole(120),
        tracks: vec![Track {
            devices,
            placements: vec![Placement {
                length: q(2_000_000),
                ..Placement::default()
            }],
            ..Track::default()
        }]
        .into(),
        clips: vec![Clip {
            length: q(EVERY),
            notes,
            ..Clip::default()
        }]
        .into(),
        sounds: vec![file].into(),
        ..Project::default()
    };
    (p, sound::Sound::new(RATE, frames))
}

fn measure(shot: bool, block: usize) -> Vec<Frame> {
    let (p, original) = layered(shot);
    let setup = Setup {
        ahead: 2400,
        from: Quarters::ZERO,
        looping: None,
        warm_up: Some(480_000),
        engine: Which::Live,
    };
    let built =
        build_for(&p, RATE, None, (&|_, _| None, &|_| Some(original.clone()))).expect("devices");
    assert_eq!(built.missing, []);
    let (mut player, mut stage) =
        Player::live(p.song(RATE).expect("score"), built.rig, setup).expect("plays");
    assert_eq!(player.wait().get(), 0);
    let mut audio = vec![[0.; 2]; RUN + WARM];
    let mut elapsed = Vec::with_capacity(RUN / block);
    let mut turns = Vec::with_capacity(RUN / block);
    let mut energy = 0_f64;
    for (i, frames) in audio.chunks_exact_mut(block).enumerate() {
        player.keep_up().expect("in time");
        let started = Instant::now();
        stage.play(frames);
        let ns = started.elapsed().as_nanos();
        assert_eq!(player.health(), engine::Health::default());
        if i * block >= WARM {
            let samples = frames.iter().flatten();
            let sum: f64 = samples.map(|&v| f64::from(v).abs()).sum();
            assert!(sum.is_finite() && sum > 0.);
            energy += sum;
            elapsed.push(ns);
            if (i * block).is_multiple_of(EVERY as usize) {
                turns.push(ns);
            }
        }
    }
    let name = if shot { "one_shot" } else { "gate" };
    for (which, mut times) in [("all", elapsed), ("attack", turns)] {
        times.sort_unstable();
        let n = times.len();
        let budget = block as u128 * 1_000_000_000 / u128::from(RATE);
        let late = times.iter().filter(|&&ns| ns > budget).count();
        println!(
            "{name},{block},{which},{n},{},{},{},{late},{energy}",
            times[n / 2],
            times[n * 99 / 100],
            times[n - 1]
        );
    }
    audio
}

fn main() {
    println!("mode,frames,region,n,median_ns,p99_ns,max_ns,overruns,absolute_sum");
    for shot in [false, true] {
        let first = measure(shot, 256);
        let second = measure(shot, 64);
        for (i, (a, b)) in first.iter().zip(&second).enumerate() {
            assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "frame {i}");
        }
    }
}
