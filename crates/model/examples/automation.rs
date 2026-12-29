//! Time one lane on the thread that prepares events for the player.
//! `cargo run --release -p model --example automation`
#![expect(
    clippy::print_stdout,
    reason = "printing costs is what this example does"
)]

use std::{hint::black_box, time::Instant};

use model::{Performance, Song, Step};
use timing::{Occurrence, Quarters, Tempo, TempoMap};

fn song(count: u32) -> Song {
    let tempo = Tempo::new(48_000, 120, 1).expect("a desktop tempo");
    let map = TempoMap::steady(tempo).expect("a steady song");
    // A corner every 320 frames. The control changes on every grid tick.
    let steps = (0..count)
        .map(|i| {
            let at = Quarters::new(i64::from(i), 75).expect("a small fraction");
            Step::line(at, f64::from(i % 2))
        })
        .collect();
    Song::new(map, vec![], vec![])
        .expect("an empty song")
        .with_controls(vec![steps])
        .expect("one lane")
}

fn measure(points: u32, start: i64) {
    let song = song(points);
    let mut live = Performance::new(&song);
    if start != 0 {
        live = live.picked_up(&[], &[Occurrence::new(start)]);
    }
    let mut times = [0; 96];
    for (at, time) in (start..).step_by(64).zip(&mut times) {
        let end = Occurrence::new(at + 64);
        let began = Instant::now();
        let result = black_box(live.play_control(black_box(&song), 0, end));
        *time = began.elapsed().as_nanos();
        let changes = result.expect("a short block");
        // Both starting points are troughs. The device already knows zero.
        let expected = (at != start).then_some(Occurrence::new(at));
        assert!(changes.iter().map(|&(at, _)| at).eq(expected));
    }
    times.sort_unstable();
    println!(
        "{points:>6} points, from frame {start:>8}, median {:>8} ns, worst {:>8} ns",
        times[times.len() / 2],
        times[times.len() - 1]
    );
}

fn main() {
    println!("One lane, 48 kHz at 120 BPM, 96 blocks of 64 frames");
    for points in [256, 4_096, 16_384] {
        measure(points, 0);
        measure(points, i64::from(points / 2) * 320);
    }
}
