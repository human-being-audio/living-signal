//! Time Capture and preparing a whole take at the studio's default
//! buffer size. These operations run outside the audio callback.
//! `cargo run --release -p model --example chords`
#![expect(
    clippy::print_stdout,
    reason = "this example reports the measured times"
)]

use std::{hint::black_box, time::Instant};

use model::{Note, NoteEvent, Performance, Song};
use timing::{Latency, Occurrence, Quarters, Tempo, TempoMap};

const CHORDS: i64 = 64;
const STRIDE: i64 = 3_000;
const FRAMES: i64 = CHORDS * STRIDE;
const BLOCK: i64 = 256;
const NOTES: usize = 1_024;

fn empty() -> Song {
    let tempo = Tempo::new(48_000, 120, 1).expect("a desktop tempo");
    let map = TempoMap::steady(tempo).expect("a steady song");
    Song::new(map, vec![], vec![vec![]]).expect("one track")
}

fn performed(song: &Song, reverse: bool) -> Performance {
    let mut live = Performance::new(song);
    for n in 0..CHORDS {
        for (offset, down) in [(0, true), (STRIDE / 2, false)] {
            let at = Occurrence::new(n * STRIDE + offset);
            for i in 0..16 {
                let key = if reverse { 75 - i } else { 60 + i };
                let event = if down {
                    NoteEvent::on(key)
                } else {
                    NoteEvent::off(key)
                };
                live.press(0, at, Latency::ZERO, event);
            }
        }
    }
    live
}

fn measure(reverse: bool) {
    let song = empty();
    let live = performed(&song, reverse);
    let mut capture = [0; 51];
    let mut replay = [0; 51];
    for (write, play) in capture.iter_mut().zip(&mut replay) {
        let began = Instant::now();
        let take = black_box(&live)
            .capture(&song, Quarters::whole(8))
            .expect("eight beats");
        *write = began.elapsed().as_nanos();
        assert_eq!(take.clips()[0].notes().len(), NOTES);
        let mut performance = Performance::new(&take);
        let mut count = 0;
        let began = Instant::now();
        for to in (BLOCK..=FRAMES).step_by(usize::try_from(BLOCK).expect("a buffer")) {
            let end = Occurrence::new(to);
            let played = performance.play(black_box(&take), 0, end).expect("a block");
            count += black_box(played).notes.len();
        }
        *play = began.elapsed().as_nanos();
        assert_eq!(count, 2 * NOTES);
    }
    capture.sort_unstable();
    replay.sort_unstable();
    let order = if reverse {
        "high to low"
    } else {
        "low to high"
    };
    println!(
        "{order}, {NOTES} notes, median of 51 runs in ns. Capture {}, prepare {} blocks {}",
        capture[25],
        FRAMES / BLOCK,
        replay[25]
    );
}

fn main() {
    println!("Note takes {} bytes", size_of::<Note>());
    measure(false);
    measure(true);
}
