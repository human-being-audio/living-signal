//! Time scheduling a chord pattern under one long note.
//! `cargo run --release -p model --example sparse_play`
#![expect(clippy::print_stdout, reason = "the example reports elapsed times")]

use std::{hint::black_box, time::Instant};

use model::{Clip, ClipId, Note, NoteEvent, Performance, Placement, Song};
use timing::{Occurrence, Quarters, Tempo, TempoMap};

const BLOCK: i64 = 256;
const FIRST: i64 = 96_000;

fn beat(frame: i64) -> Quarters {
    Quarters::new(frame, 24_000).expect("one beat is 24,000 frames")
}

fn measure(chords: i64, held: bool) {
    let pulse = Tempo::new(48_000, 120, 1).expect("a desktop tempo");
    let tempo = TempoMap::steady(pulse).expect("steady");
    let length = Quarters::whole(36);
    let mut notes = vec![];
    if held {
        notes.push(Note {
            key: 60,
            length: beat(760_000),
            ..Note::default()
        });
    }
    for i in 0..chords {
        notes.extend((61..69).map(|key| Note {
            key,
            at: beat(FIRST + 100 * i),
            length: beat(50),
            ..Note::default()
        }));
    }
    let count = notes.len();
    let mut builds = [0; 21];
    for elapsed in &mut builds {
        let source = black_box(notes.clone());
        let began = Instant::now();
        let ready = Clip::new(length, source).expect("ordered notes");
        *elapsed = began.elapsed().as_nanos();
        assert_eq!(ready.notes(), notes);
    }
    builds.sort_unstable();
    let clip = Clip::new(length, notes).expect("eight keys and an optional ninth");
    let piece = Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(0),
        at: Quarters::ZERO,
        offset: Quarters::ZERO,
        length,
    };
    let song = Song::new(tempo, vec![clip], vec![vec![piece]]).expect("one track");
    let mut timings = [0; 96];
    let end = FIRST + 100 * chords;
    let mut from = end - 96 * BLOCK;
    let warm = Occurrence::new(from - BLOCK);
    let mut live = Performance::new(&song).picked_up(&[warm], &[]);
    live.play(&song, 0, Occurrence::new(from)).expect("warm up");
    for elapsed in &mut timings {
        let to = Occurrence::new(from + BLOCK);
        let began = Instant::now();
        let block = black_box(&mut live).play(&song, 0, to).expect("a block");
        *elapsed = began.elapsed().as_nanos();
        // Work out the messages from the original frame numbers, without
        // the timing map, the clip index or the scheduler.
        let mut expected = vec![];
        for frame in from..from + BLOCK {
            let phase = (frame - FIRST) % 100;
            if phase == 0 || phase == 50 {
                for key in 61..69 {
                    let event = if phase == 0 {
                        NoteEvent::on(key)
                    } else {
                        NoteEvent::off(key)
                    };
                    expected.push((Occurrence::new(frame), event));
                }
            }
        }
        assert_eq!(block.notes, expected);
        from += BLOCK;
    }
    timings.sort_unstable();
    println!(
        "{count} notes, held {held}. Prepare {} ns, block median {} ns, worst {} ns",
        builds[10], timings[48], timings[95]
    );
}

fn main() {
    for chords in [512, 4_320] {
        measure(chords, false);
        measure(chords, true);
    }
}
