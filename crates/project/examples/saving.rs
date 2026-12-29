//! How long it takes to write and to read a large song, and how large it is.
//! `cargo run --release -p project --example saving`, with a path after `--` for the time
//! that it takes to read that song.
#![expect(clippy::print_stdout, reason = "it is a report")]
use std::{
    hint::black_box,
    path::Path,
    time::{Duration, Instant},
};

use project::{
    Address, Clip, Control, Crossfade, Cut, Device, Exact, Note, Placement, Project, Reading,
    Settings, Sound, Step, Track, What,
};
use timing::Quarters;

const TRACKS: u32 = 100;
/// In each clip. There is one clip for each track.
const NOTES: u32 = 1_000;
const CUTS: u32 = 64;
/// In each lane. There is one for each track.
const POINTS: u32 = 500;

fn sixteenths(count: u32) -> Quarters {
    Quarters::new(count.into(), 4).expect("a short song")
}

/// A piece of the second file that the first one fades into.
fn cut(files: &[Sound; 2], number: u32) -> Cut {
    // The places and the ends are on frames of 48 kHz, as they are after an edit, in files
    // of 44.1 kHz.
    let frames = |count| Exact::new(count, 48_000).expect("a part of a second");
    let place = |count: u64| Exact::new(u128::from(count) * 147, 160).expect("a place in a file");
    let from = |file: usize, length: u64, fade_in| {
        let first = u64::from(number) * 1_500 + 7;
        Reading {
            from: place(first),
            to: Some(place(first + length)),
            fade_in: frames(fade_in),
            fade_out: frames(64),
            ..Reading::new(files[file].id, 0)
        }
    };
    Cut {
        number: number + 1,
        reading: from(1, 1_500, 480),
        at: sixteenths(number * 4),
        crossfade: Some(Box::new(Crossfade {
            reading: from(0, 24_000, 0),
            before: sixteenths(1),
            unknown: Settings::new(),
        })),
        ..Cut::default()
    }
}

fn song() -> Project {
    let file = |name: &str, digits: &str| {
        Sound::new(Path::new(name), digits.repeat(32), (44_100, 1_000_000, 2))
    };
    let files = [file("Pulse.wav", "ab"), file("Voice.wav", "cd")];
    let note = |number: u32| Note {
        number: number + 1,
        at: sixteenths(number),
        length: sixteenths(1),
        key: 60,
        ..Note::default()
    };
    let clip = Clip {
        length: sixteenths(NOTES),
        notes: (0..NOTES).map(note).collect(),
        sounds: (0..CUTS).map(|number| cut(&files, number)).collect(),
        ..Clip::default()
    };
    let track = |clip| Track {
        placements: vec![Placement {
            clip,
            length: sixteenths(NOTES),
            ..Placement::default()
        }],
        devices: vec![Device::new("drive", Settings::new())],
        ..Track::default()
    };
    let mut song = Project {
        sounds: files.into_iter().collect(),
        clips: (0..TRACKS).map(|_| clip.clone()).collect(),
        tracks: (0..TRACKS).map(track).collect(),
        ..Project::default()
    };
    song.tell_apart();
    let step = |number: u32| Step::new(sixteenths(number), f64::from(number % 2));
    let lane = |track: &Track| Control {
        turns: Address::new(track.devices[0].id, What::OVERSAMPLING),
        steps: (0..POINTS).map(step).collect(),
        ..Control::default()
    };
    song.controls = song.tracks.iter().map(lane).collect();
    song.tell_apart();
    song
}

fn median(what: impl Fn()) -> Duration {
    let mut times = [Duration::ZERO; 31];
    for time in &mut times {
        let start = Instant::now();
        what();
        *time = start.elapsed();
    }
    times.sort_unstable();
    times[15]
}

fn main() {
    if let Some(path) = std::env::args_os().nth(1) {
        let text = std::fs::read_to_string(path).expect("a file");
        let read = median(|| drop(black_box(Project::read(black_box(&text)))));
        println!("{} bytes, read in {read:?}", text.len());
        return;
    }
    let song = song();
    let text = song.to_text();
    let opened = Project::read(&text).expect("a song");
    assert!(opened.mended.is_empty(), "{:?}", opened.mended);
    let write = median(|| drop(black_box(black_box(&song).to_text())));
    let read = median(|| drop(black_box(Project::read(black_box(&text)))));
    let cuts = TRACKS * CUTS;
    println!(
        "{} notes, {cuts} cuts with a crossfade each, {} points: {} bytes, written in {write:?}, read in {read:?}",
        TRACKS * NOTES,
        TRACKS * POINTS,
        text.len()
    );
}
