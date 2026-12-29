//! Measure what it costs to keep many long takes: the record that is written every few
//! beats, and the files that are written once. It takes a few seconds.
//!
//! `cargo run --offline --locked --release -p project --example takes`
#![expect(clippy::print_stdout, reason = "it is a report")]

use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    time::{Duration, Instant},
};

use project::{Clip, Id, Label, Note, Placement, Project, Taken, Track, Unsaved, Vault};
use timing::Quarters;

const TRACKS: u32 = 64;

fn song() -> Project {
    let note = |i: u32| Note {
        at: Quarters::new(i.into(), 4).expect("a sixteenth"),
        length: Quarters::new(1, 4).expect("a sixteenth"),
        key: 40,
        ..Note::default()
    };
    let clip = |_| Clip {
        length: Quarters::whole(4),
        notes: (0..16).map(note).collect(),
        ..Clip::default()
    };
    let track = |t: u32| Track {
        name: format!("Track {t}"),
        placements: (0..8)
            .map(|i| Placement {
                clip: t * 8 + i,
                at: Quarters::whole(i * 64),
                length: Quarters::whole(64),
                ..Placement::default()
            })
            .collect(),
        ..Track::default()
    };
    Project {
        clips: (0..TRACKS * 8).map(clip).collect(),
        tracks: (0..TRACKS).map(track).collect(),
        ..Project::default()
    }
}

/// Ten minutes at 174 BPM: a scene every four bars and ten keys a second.
fn take(song: &Project) -> Project {
    let mut take = song.clone();
    let place = |t: u32, i: u32| Placement {
        clip: t * 8 + i % 8,
        at: Quarters::whole(i * 16),
        length: Quarters::whole(16),
        ..Placement::default()
    };
    for (t, track) in (0..TRACKS).zip(0..) {
        take.tracks[t as usize].placements = (0..109).map(|i| place(track, i)).collect();
    }
    take.clips.push(Clip {
        name: "Take 1".into(),
        length: Quarters::whole(1740),
        notes: (0..6000_u32)
            .map(|i| Note {
                at: Quarters::new(i64::from(i) * 13_921, 48_000).expect("a frame"),
                length: Quarters::new(1_113, 8_000).expect("a frame"),
                key: 60,
                ..Note::default()
            })
            .collect(),
        ..Clip::default()
    });
    take
}

fn main() {
    let folder = std::env::temp_dir().join(format!("takes-{}", std::process::id()));
    let project = song();
    let take = take(&project);
    for count in [0, 1, 20, 100] {
        let vault = Vault::open(&folder).expect("a folder");
        let ids: Vec<_> = (0..count).map(|_| Id::new()).collect();
        // The newest is in the record itself, and all others have a file.
        let older = ids.get(1..).unwrap_or_default();
        let started = Instant::now();
        for id in older {
            vault
                .keep_take(*id, &project, &take)
                .expect("there is room");
        }
        let files = (started.elapsed(), size(&folder, "take"));
        let label = |id: &Id| Label {
            id: *id,
            played: 1_798_000_000_000,
            ran: Some(600_000),
            length: Quarters::whole(1740),
            milliseconds: 600_000,
            tracks: project
                .tracks
                .iter()
                .map(|on| (on.id, on.name.clone()))
                .collect(),
            tapes: [Id::new()].into(),
            borrowed: [].into(),
            lost: None,
            refused: None,
            captured: None,
            passes: vec![],
        };
        let unsaved = Unsaved {
            path: None,
            revision: None,
            project: project.clone(),
            before: None,
            take: ids.first().map(|_| take.clone()),
            taken: ids.first().map(|&id| Taken {
                id,
                played: 1_798_000_000_000,
                ran: Some(600_000),
            }),
            takes: older.iter().map(|id| vault.kept_take(label(id))).collect(),
            sounds: BTreeMap::new(),
            tapes: BTreeMap::new(),
        };
        let mut times = [Duration::ZERO; 9];
        for time in &mut times {
            let started = Instant::now();
            vault.keep(&unsaved).expect("there is room");
            *time = started.elapsed();
        }
        times.sort_unstable();
        println!(
            "{count:3} takes: record {} bytes, median {:.1?}, slowest {:.1?}; files {} bytes, {:.1?} in all",
            size(&folder, "kept"),
            times[4],
            times[8],
            files.1,
            files.0
        );
        drop(vault);
        fs::remove_dir_all(&folder).expect("it is ours");
    }
}

/// How much all files of one kind take.
fn size(folder: &Path, ending: &str) -> u64 {
    let files = fs::read_dir(folder).expect("a folder").flatten();
    let files = files.filter(|file| file.path().extension().is_some_and(|its| its == ending));
    files
        .map(|file| file.metadata().expect("a file").len())
        .sum()
}
