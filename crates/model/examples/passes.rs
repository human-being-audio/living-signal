//! Time Capture after many passes of a one-bar loop, with two inputs.
//! `cargo run --release -p model --example passes`
#![expect(
    clippy::print_stdout,
    reason = "this example reports the measured times"
)]

use std::{hint::black_box, time::Instant};

use model::{Action, Clip, ClipId, Cut, Note, Performance, Placement, Scene, Song, Step};
use timing::{Loop, Occurrence, Quarters, Tempo, TempoMap};

const BAR: Quarters = Quarters::whole(4);
const INPUTS: [u64; 2] = [500, 501];

fn beat(i: i64) -> Quarters {
    Quarters::new(i, 4).expect("a sixteenth note")
}

fn song(backing: u32) -> Song {
    let tempo = Tempo::new(48_000, 174, 1).expect("a desktop tempo");
    let map = TempoMap::steady(tempo).expect("a steady song");
    // Eight clips and four lanes per backing track.
    let notes: Vec<_> = (0..16)
        .map(|i| Note {
            key: 48,
            at: beat(i),
            length: Quarters::new(1, 8).expect("half a step"),
            ..Note::default()
        })
        .collect();
    let mut clips = vec![];
    let mut tracks = vec![vec![]; INPUTS.len()];
    let mut lanes = vec![];
    for _ in 0..backing {
        let mut line = vec![];
        for bar in 0..8 {
            let clip = ClipId::new(u32::try_from(clips.len()).expect("a small song"));
            clips.push(Clip::new(BAR, notes.clone()).expect("one bar"));
            line.push(Placement {
                rolls: timing::Rolls::default(),
                clip,
                at: Quarters::whole(bar * 4),
                length: BAR,
                offset: Quarters::ZERO,
            });
        }
        tracks.push(line);
        for _ in 0..4 {
            lanes.push(
                (0..16)
                    .map(|i| Step::line(beat(i64::from(i)), f64::from(i % 2)))
                    .collect(),
            );
        }
    }
    Song::new(map, clips, tracks)
        .expect("no overlaps")
        .with_controls(lanes)
        .expect("lanes in time order")
}

fn measure(song: &Song, live: &Performance, passes: u32, bars: u32) {
    let until = Quarters::whole(4 * passes);
    // A bar lasts 1,920,000 / 29 frames. Round up once at each return.
    let from = |pass: u32| (i64::from(pass) * 1_920_000 + 28) / 29;
    let offset = Quarters::whole(4 * (bars - 1));
    let count = usize::try_from(bars).expect("at most 1,024 bars");
    let mut times = [0; 8];
    for time in &mut times {
        let start = Instant::now();
        let take = black_box(live).take(song, until);
        *time = start.elapsed().as_nanos();
        let take = take.expect("a complete pass");
        for (track, sound) in INPUTS.into_iter().enumerate() {
            assert_eq!(take.track(track).len(), 1);
            let placed = take.track(track)[0];
            assert_eq!(
                (placed.at, placed.length, placed.offset),
                (Quarters::ZERO, BAR, offset)
            );
            let clip = take.clip(placed.clip).expect("a recording");
            assert_eq!(clip.cuts().len(), count);
            for (bar, cut) in (0..).zip(clip.cuts()) {
                assert_eq!(
                    *cut,
                    Cut {
                        sound,
                        from: from(passes - bars + bar),
                        at: Quarters::whole(4 * bar),
                        length: (bar + 1 < bars).then_some(BAR),
                        ..Cut::default()
                    }
                );
            }
        }
    }
    let times = &mut times[1..];
    times.sort_unstable();
    println!(
        "{:>2} tracks, {passes:>4} passes, median {:>9} ns, worst {:>9} ns",
        song.track_count(),
        times[3],
        times[6]
    );
}

fn run(song: &Song, scene: Option<&Scene>) {
    let region = Loop::new(Quarters::ZERO, BAR).expect("one bar");
    let mut live = Performance::new(song)
        .in_loop(region)
        .expect("a steady loop");
    if let Some(start) = scene {
        live.commit(song, start, Quarters::ZERO)
            .expect("a scene at the start");
    }
    for (track, sound) in INPUTS.into_iter().enumerate() {
        live.record(track, sound, Occurrence::new(0));
    }
    for passes in [128, 256, 512, 1_024] {
        let bars = if scene.is_some() { passes } else { 1 };
        measure(song, &live, passes, bars);
    }
}

fn main() {
    println!("48 kHz at 174 BPM, two inputs, seven runs after one warm-up");
    let pair = song(0);
    run(&pair, None);
    run(&song(62), None);
    println!("Both recording tracks have a Launcher note held across all returns");
    let length = Quarters::whole(4_096);
    let note = Note {
        key: 60,
        length,
        ..Note::default()
    };
    let clip = Clip::new(length, vec![note])
        .expect("one held note")
        .with_cuts(vec![Cut {
            sound: 3,
            ..Cut::default()
        }])
        .expect("a file underneath");
    let held = Song::new(pair.tempo().clone(), vec![clip], vec![vec![]; INPUTS.len()])
        .expect("two tracks");
    let scene = Scene(vec![Action::Launch(ClipId::new(0)); INPUTS.len()]);
    run(&held, Some(&scene));
}
