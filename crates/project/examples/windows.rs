//! Time preparation of repeated audio edits, without a device or any audio.
//! `cargo run --release -p project --example windows`
#![expect(clippy::print_stdout, reason = "it is a report")]
use std::{hint::black_box, path::Path, time::Instant};

use project::{Clip, Cut, Exact, Placement, Project, Reading, Sound, Track};
use timing::Quarters;

fn song(turns: u32) -> Project {
    let file = Sound::new(Path::new("Pulse.wav"), "ab".repeat(32), (48_000, 96_000, 2));
    let length = Quarters::whole(4);
    let cuts = (0..64_u32).map(|i| {
        let from = u64::from(i) * 1_500;
        let fade = |frames| Exact::new(frames, 48_000).expect("a part of a second");
        Cut {
            reading: Reading {
                to: Some(Exact::whole(from + 1_500)),
                backwards: i % 2 == 0,
                fade_in: fade(32),
                fade_out: fade(64),
                ..Reading::new(file.id, from)
            },
            at: Quarters::new(i.into(), 16).expect("a sixteenth of a beat"),
            ..Cut::default()
        }
    });
    let clip = Clip {
        length,
        sounds: cuts.collect(),
        ..Clip::default()
    };
    let tracks = (0..16).map(|_| {
        let placements = (0..turns)
            .map(|i| Placement {
                at: Quarters::whole(i * 4),
                length,
                ..Placement::default()
            })
            .collect();
        Track {
            placements,
            ..Track::default()
        }
    });
    Project {
        sounds: vec![file].into(),
        clips: vec![clip].into(),
        tracks: tracks.collect(),
        ..Project::default()
    }
}

fn main() {
    for turns in [1, 16, 128] {
        let song = song(turns);
        let mut times = [std::time::Duration::ZERO; 31];
        assert!(
            song.playback_by_track(48_000)
                .iter()
                .all(|table| table.len() == 64)
        );
        for time in &mut times {
            let start = Instant::now();
            black_box(black_box(&song).playback_by_track(48_000));
            *time = start.elapsed();
        }
        times.sort_unstable();
        println!(
            "16 tracks, 64 edits, {turns} placements each, median {:?}, slowest {:?}",
            times[15], times[30]
        );
    }
}
