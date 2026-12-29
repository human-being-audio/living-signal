//! Show how much of a repeated performance Capture can keep.
//! `cargo run --release -p model --example chance_take`
//!
//! The clock advances by hand. No audio, file or window is needed.
#![expect(clippy::print_stdout, reason = "this reports a measurement")]

use std::{num::NonZeroU32, time::Instant};

use model::{Action, Chance, Clip, ClipId, Note, Performance, Scene, Song};
use timing::{Quarters, Tempo, TempoMap};

fn bar() -> Clip {
    let notes = (0..16).map(|i| Note {
        at: Quarters::new(i, 4).expect("sixteenth note"),
        length: Quarters::new(1, 4).expect("sixteenth note"),
        key: 60,
        ..Note::default()
    });
    let first = Chance {
        number: NonZeroU32::new(17).expect("a note number"),
        turn: 0,
        thousandths: 500,
    };
    Clip::new(Quarters::whole(4), notes.collect())
        .expect("one bar")
        .with_chances([((Quarters::ZERO, 60), first)])
        .expect("one uncertain note")
}

fn play(tracks: u32, shared: bool) {
    let tempo = Tempo::new(48_000, 174, 1).expect("174 BPM");
    let clock = TempoMap::steady(tempo).expect("steady");
    let clip = bar();
    let count = if shared { 1 } else { tracks };
    let clips = (1..=count).map(|i| clip.clone().with_origin(40 + u64::from(i)));
    let song =
        Song::new(clock, clips.collect(), vec![vec![]; tracks as usize]).expect("short clips");
    let launch = |i| Action::Launch(ClipId::new(if shared { 0 } else { i }));
    let scene = Scene((0..tracks).map(launch).collect());
    let mut run = Performance::new(&song);
    run.commit(&song, &scene, Quarters::ZERO)
        .expect("one scene");

    // The original cost was one turn and sixteen candidates. Exercise
    // the neighbouring bars from the review and a twenty-minute set.
    let before = 3_840 / tracks;
    for bars in [before, before + 1, 870] {
        let until = Quarters::whole(bars * 4);
        let start = Instant::now();
        let take = run.take(&song, until);
        let elapsed = start.elapsed();
        let notes = take.map(|take| {
            assert_eq!(take.near_take_limit(), tracks == 64 && bars == 870);
            let mut total = 0;
            for track in 0..tracks as usize {
                let placements = take.track(track);
                // The other fifteen notes sound on every turn. Catch
                // a partial success or a measurement of an empty song.
                assert_eq!(placements.len(), bars as usize);
                for placement in placements {
                    let part = &take.clips()[placement.clip.get() as usize];
                    assert!((15..=16).contains(&part.notes().len()));
                    total += part.notes().len();
                }
            }
            total
        });
        println!("{tracks} tracks, shared {shared}, {bars} bars, notes {notes:?}, {elapsed:?}");
        notes.expect("both sides of the old limit and twenty minutes must fit");
    }
}

fn main() {
    for tracks in [16, 64] {
        play(tracks, true);
        play(tracks, false);
    }
}
