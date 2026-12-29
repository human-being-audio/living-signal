//! Measure preparation of a stereo sound. No file IO or audio device.
//! `cargo run --locked --release -p sound --example attacks -- 180`
#![expect(clippy::print_stdout, reason = "this is a report")]

use std::{hint::black_box, time::Instant};

use sound::{Frame, LONGEST, Sound};

const RATE: u32 = 48_000;

/// A sustained tone in each channel and eight short hits each second.
fn second() -> Vec<Frame> {
    let mut frames = Vec::with_capacity(RATE as usize);
    for i in 0..48_000_u16 {
        let phase = std::f32::consts::TAU * f32::from(i) / 48_000.0;
        let tap = f32::from(1_200_u16.saturating_sub((i + 3_000) % 6_000)) / 4_000.0;
        frames.push([
            0.25 * libm::sinf(220.0 * phase) + tap,
            0.15 * libm::sinf(147.0 * phase) - tap,
        ]);
    }
    frames
}

fn main() {
    let seconds = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(180)
        .clamp(1, LONGEST);
    let frames = second().repeat(seconds as usize);
    let start = Instant::now();
    let sound = black_box(Sound::new(RATE, frames));
    let elapsed = start.elapsed();
    let forward = sound.attacks(false);
    let backward = sound.attacks(true);
    let (forward_hits, reverse_hits) = (forward.len(), backward.len());
    let bytes = size_of_val(forward) + size_of_val(backward);
    println!(
        "{seconds} s at {RATE} Hz, {} stereo frames.",
        sound.length()
    );
    println!("Overview and attacks in {elapsed:.2?}.");
    println!("{forward_hits} forward and {reverse_hits} reverse, {bytes} bytes of indices.");
}
