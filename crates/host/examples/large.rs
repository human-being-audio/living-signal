//! What a very large song costs, step by step.
//!
//! `cargo run --release -p host --example large -- TRACKS NOTES HELPERS`
#![expect(clippy::print_stdout, reason = "it is what this is for")]

use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use headless::{Crew, Session, Setup, build};
use project::{
    Clip, Device, Edit, History, Note, Placement, Project, Row, Settings, Slot, Track, What,
};
use timing::Quarters;

const RATE: u32 = 48_000;
const BLOCK: u32 = 256;

fn whole(count: usize) -> Quarters {
    Quarters::whole(u32::try_from(count).unwrap_or(0))
}

/// Each track has ten clips, an instrument and three effects.
fn song(tracks: usize, notes: usize) -> Project {
    let each = (notes / (tracks * 10)).max(1);
    let clip = |number: usize| Clip {
        name: format!("Clip {number}"),
        length: Quarters::whole(16),
        notes: (0..each)
            .map(|note| Note {
                at: Quarters::new(i64::try_from(note % 256).unwrap_or(0), 16).unwrap_or_default(),
                length: Quarters::new(1, 16).unwrap_or_default(),
                key: u8::try_from(24 + (note / 256 * 7 + number) % 100).unwrap_or(60),
                ..Note::default()
            })
            .collect(),
        ..Clip::default()
    };
    let device = |kind: &str| Device::new(kind, Settings::new());
    let track = |number: usize| Track {
        name: format!("Track {number}"),
        placements: (0..10)
            .map(|place| Placement {
                clip: u32::try_from(number * 10 + place).unwrap_or(0),
                at: whole(place * 16),
                length: whole(16),
                offset: Quarters::ZERO,
                ..Placement::default()
            })
            .collect(),
        devices: ["bass", "drive", "gate", "soft clipper"]
            .map(device)
            .to_vec(),
        ..Track::default()
    };
    let slots = |row: usize| {
        let slot = |track| Slot::Clip(u32::try_from(track * 10 + row % 10).unwrap_or(0));
        (0..tracks).map(slot).collect()
    };
    let scene = |row: usize| Row {
        name: format!("Scene {row}"),
        slots: slots(row),
        ..Row::default()
    };
    Project {
        clips: (0..tracks * 10).map(clip).collect(),
        tracks: (0..tracks).map(track).collect(),
        scenes: (0..50).map(scene).collect(),
        ..Project::default()
    }
}

fn period() -> Duration {
    Duration::from_secs_f64(f64::from(BLOCK) / f64::from(RATE))
}

fn timed<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let done = work();
    println!(
        "{what:<44} {:>10.3} ms",
        began.elapsed().as_secs_f64() * 1e3
    );
    done
}

fn main() {
    let mut words = std::env::args()
        .skip(1)
        .filter_map(|word| word.parse().ok());
    let (tracks, notes) = (words.next().unwrap_or(200), words.next().unwrap_or(200_000));
    let crew = Crew::new(words.next().unwrap_or(0), 0.0);
    for helper in 0..crew.size() {
        let crew = Arc::clone(&crew);
        thread::spawn(move || {
            let _hurries = plugins::hurry(period());
            crew.help(helper);
        });
    }
    println!("{tracks} tracks, {} devices, {notes} notes", tracks * 4);
    let project = timed("making it", || song(tracks, notes));
    let text = timed("writing it", || project.to_text());
    println!("{:<44} {:>10} kB", "", text.len() / 1_000);
    let read = timed("reading it", || Project::from_text(&text));
    drop(read);
    let mut history = History::new(project);
    let first = history.now().tracks[0].id;
    let louder = |volume: f64| Edit::set(first, What::VOLUME, volume);
    timed("one edit", || {
        history.edit("Volume", |project| project.apply(&louder(-1.0)));
    });
    timed("one more", || {
        history.edit("Volume", |project| project.apply(&louder(-2.0)));
    });
    let unsaved = timed("asking whether it is saved", || history.is_unsaved());
    println!("{:<44} {unsaved:>10}", "");
    timed("undoing", || history.undo());
    let project = history.now();
    let song = timed("a song to play", || project.song(RATE)).expect("it plays");
    let note = |key| Edit::Notes {
        clip: 0,
        remove: vec![],
        add: vec![Note {
            at: Quarters::ZERO,
            length: Quarters::whole(1),
            key,
            ..Note::default()
        }],
    };
    timed("one more note, and the song to play", || {
        history.edit("Add notes", |project| project.apply(&note(1)));
        history.now().song(RATE)
    })
    .expect("it plays");
    timed("two hundred more, each a step to undo", || {
        for key in (2..102).chain(2..102) {
            history.edit("Add notes", |project| project.apply(&note(key)));
        }
    });
    let project = history.now();
    let built = timed("its devices", || build(project, RATE)).expect("it plays");
    let mut session = timed("an engine", || {
        Session::new(song, built.rig, Setup::default())
    })
    .expect("it fits");
    session.hire(&crew);
    // This is what the thread of a sound card is like.
    let _hurries = plugins::hurry(period());
    for _ in 0..50 {
        session.render(BLOCK).expect("nothing goes wrong");
    }
    let mut blocks = vec![];
    let mut next = Instant::now();
    for _ in 0..300 {
        // A thread that never rests is not one of a sound card's for long.
        next = Instant::now().max(next + period());
        thread::sleep(next.saturating_duration_since(Instant::now()));
        let began = Instant::now();
        session.render(BLOCK).expect("nothing goes wrong");
        blocks.push(began.elapsed().as_secs_f64() * 1e3);
    }
    blocks.sort_by(f64::total_cmp);
    let share = 100.0 / (f64::from(BLOCK) / f64::from(RATE) * 1e3);
    println!(
        "{:<44} {:>10.3} ms, {:.0}% of the time there is",
        "a block, in the middle case",
        blocks[150],
        blocks[150] * share
    );
    println!(
        "{:<44} {:>10.3} ms, {:.0}%",
        "the slowest of 300",
        blocks[299],
        blocks[299] * share
    );
}
