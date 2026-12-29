//! Time preparing a dense clip after one edit, without playback or a window.
//! `cargo run --release -p model --example clip_edits`
#![expect(clippy::print_stdout, reason = "the example reports elapsed times")]

use std::{hint::black_box, time::Instant};

use model::{Clip, Note};
use timing::Quarters;

fn compare(count: i64, pitches: u8, backwards: bool) {
    let length = Quarters::new(count, 4 * u32::from(pitches)).expect("whole steps");
    let written: Vec<_> = (0..count)
        .map(|i| Note {
            at: Quarters::new(i / i64::from(pitches), 4).expect("a sixteenth"),
            key: 60 + u8::try_from(i % i64::from(pitches)).expect("one chord"),
            length: Quarters::new(1, 4).expect("touch the next start"),
            ..Note::default()
        })
        .collect();
    let mut supplied = written.clone();
    if backwards {
        supplied.reverse();
    }
    let mut times = [0; 101];
    for time in &mut times {
        let next = black_box(supplied.clone());
        let begin = Instant::now();
        let clip = Clip::new(length, next).expect("a playable clip");
        *time = begin.elapsed().as_nanos();
        assert_eq!(clip.notes(), written);
    }
    times.sort_unstable();
    let order = if backwards { "backwards" } else { "in order" };
    println!(
        "{count} notes, chord size {pitches}, {order}. Median {} ns",
        times[50]
    );
}

fn main() {
    for count in [4, 512, 4096] {
        compare(count, 4, false);
    }
    compare(4096, 4, true);
    compare(4096, 1, false);
}
