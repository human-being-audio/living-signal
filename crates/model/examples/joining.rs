//! `cargo run --release -p model --example joining`
//! A new instrument joins a performance with a held controller key.
//! Measure the first block of notes, including reconstruction.
#![expect(
    clippy::print_stdout,
    reason = "this example reports the measured times"
)]

use std::{hint::black_box, time::Instant};

use model::{Action, Clip, ClipId, Note, NoteEvent, Performance, Placement, Scene, Song};
use timing::{Latency, Loop, Occurrence, Quarters, Tempo, TempoMap};

const BAR: Quarters = Quarters::whole(4);

fn notes(key: u8, bar: i64) -> impl Iterator<Item = Note> {
    (0..16).map(move |i| Note {
        key,
        at: Quarters::new(16 * bar + i, 4).expect("a step"),
        length: Quarters::new(1, 8).expect("half a step"),
        ..Note::default()
    })
}

fn measure(song: &Song, live: &Performance, passes: i64, intro: i64, expected: &[u8]) {
    let bars = passes + intro;
    let start = (1_920_000 * bars + 28) / 29 + 3_000;
    let at = Occurrence::new(start);
    let mut elapsed = [0; 6];
    for run in &mut elapsed {
        let timer = Instant::now();
        let mut joining = black_box(live).picked_up(&[at], &[]);
        let told = joining
            .play(song, 0, Occurrence::new(start + 256))
            .expect("a block");
        *run = timer.elapsed().as_nanos();
        let held = expected.iter().map(|&key| (at, NoteEvent::on(key)));
        assert!(told.notes.into_iter().eq(held));
    }
    elapsed[1..].sort_unstable();
    println!(
        "{passes:>5} passes, median {} ns, worst {} ns",
        elapsed[3], elapsed[5]
    );
}

fn main() {
    let tempo = Tempo::new(48_000, 174, 1).expect("a desktop tempo");
    let beats = TempoMap::steady(tempo).expect("a steady map");
    let clip = Clip::new(BAR, notes(48, 0).collect()).expect("a bar");
    let intro = Clip::new(BAR, notes(64, 0).collect()).expect("a bar");
    let placed = Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(0),
        length: BAR,
        at: Quarters::ZERO,
        offset: Quarters::ZERO,
    };
    let looping = Loop::new(Quarters::ZERO, BAR).expect("one bar");
    let song = Song::new(beats.clone(), vec![clip.clone()], vec![vec![placed]]).expect("a track");
    let mut live = Performance::new(&song).in_loop(looping).expect("a loop");
    // Key 48 is released on the very first step. Key 64 stays down.
    for key in [48, 64] {
        live.press(0, Occurrence::new(50), Latency::ZERO, NoteEvent::on(key));
    }
    println!("Repeating one bar");
    for passes in [8, 32, 128, 256, 2_610, 62_640] {
        measure(&song, &live, passes, 0, &[64]);
    }

    let first = Placement {
        clip: ClipId::new(1),
        ..placed
    };
    let clips = vec![clip, intro];
    let dropped = Song::new(beats.clone(), clips.clone(), vec![vec![first]]).expect("an intro");
    let later = Placement { at: BAR, ..placed };
    let separate = Song::new(beats.clone(), clips, vec![vec![first, later]]).expect("two clips");
    let both = Quarters::whole(8);
    let phrase = Clip::new(both, notes(64, 0).chain(notes(48, 1)).collect()).expect("two bars");
    let long = Placement {
        length: both,
        ..placed
    };
    let together = Song::new(beats, vec![phrase], vec![vec![long]]).expect("one clip");
    let second = Loop::new(BAR, both).expect("the second bar");
    let launch = Action::Launch(ClipId::new(0));
    for (label, song, region, action, down) in [
        ("Intro, two clips", &separate, second, Action::Leave, 50),
        ("Hand after intro", &separate, second, Action::Leave, 70_000),
        ("Intro, one clip", &together, second, Action::Leave, 50),
        ("Stop", &dropped, looping, Action::Stop, 50),
        ("Replacement launch", &dropped, looping, launch, 50),
    ] {
        println!("{label}");
        let mut live = Performance::new(song).in_loop(region).expect("a loop");
        live.commit(song, &Scene(vec![action]), BAR)
            .expect("after the first bar");
        for key in [64, 71] {
            live.press(0, Occurrence::new(down), Latency::ZERO, NoteEvent::on(key));
        }
        let expected: &[u8] = if down == 50 { &[71] } else { &[64, 71] };
        for passes in [256, 62_640] {
            let intro = i64::from(region == second);
            measure(song, &live, passes, intro, expected);
        }
    }
}
