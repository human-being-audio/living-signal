//! Time one call to `Performance::follow` after the first block.
//! Keep the clip, rebuild identical notes, or change its last chance.
//! `cargo run --release -p model --example versions`
#![expect(clippy::print_stdout, reason = "this reports a measurement")]

use std::{hint::black_box, num::NonZeroU32, time::Instant};

use model::{Chance, Clip, ClipId, Note, Performance, Placement, Song};
use timing::{Occurrence, Quarters, Rolls, Tempo, TempoMap};

fn make(count: u32, last: u16) -> Clip {
    let length = Quarters::new(1, 64).expect("short");
    let notes = (0..count)
        .map(|i| Note {
            at: Quarters::new(i64::from(i / 16), 64).expect("beat"),
            key: 60 + u8::try_from(i % 16).expect("in the chord"),
            length,
            ..Note::default()
        })
        .collect::<Vec<_>>();
    let chances: Vec<_> = notes
        .iter()
        .zip(1..)
        .map(|(n, i)| {
            (
                (n.at, n.key),
                Chance {
                    number: NonZeroU32::new(i).expect("id"),
                    turn: 0,
                    thousandths: if i == count { last } else { 500 },
                },
            )
        })
        .collect();
    Clip::new(Quarters::whole(4), notes)
        .expect("notes")
        .with_chances(chances)
        .expect("draws")
}

fn song(c: Clip, places: u32) -> Song {
    let pulse = TempoMap::steady(Tempo::new(48_000, 120, 1).expect("tempo")).expect("clock");
    let pieces = (0..places)
        .map(|i| Placement {
            clip: ClipId::new(0),
            rolls: Rolls {
                seed: u64::from(i) + 1,
                turn: 0,
            },
            at: Quarters::whole(i * 4),
            length: Quarters::whole(4),
            offset: Quarters::ZERO,
        })
        .collect();
    Song::new(pulse, vec![c], vec![pieces]).expect("song")
}

fn main() {
    for (count, places) in [(8, 128), (512, 256), (4096, 1024)] {
        let clip = make(count, 500);
        let before = song(clip.clone(), places);
        let mut base = Performance::new(&before);
        let first = base
            .play(&before, 0, Occurrence::new(256))
            .expect("first block");
        // Seed 1 hits 1, 2, 3, 5, 8, 10, 12, 14 and 16 of the first chord.
        assert_eq!(first.notes.len(), if count == 8 { 5 } else { 9 });
        for (name, next) in [
            ("same", clip),
            ("equal", make(count, 500)),
            ("one", make(count, 400)),
        ] {
            let after = song(next, places);
            let mut times = [0; 31];
            for time in &mut times {
                let mut live = base.clone();
                let start = Instant::now();
                black_box(
                    live.follow(&before, &after, Occurrence::new(256))
                        .expect("follow"),
                );
                *time = start.elapsed().as_nanos();
            }
            times.sort_unstable();
            println!(
                "{count} notes, {places} placements, {name}. Median {} ns",
                times[15]
            );
        }
    }
}
