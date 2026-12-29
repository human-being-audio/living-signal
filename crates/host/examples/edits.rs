//! How long it takes until an edit is heard while a large song plays, and whether the
//! sound keeps up meanwhile. Nothing is heard of it.
//!
//! `cargo run --release -p host --example edits -- TRACKS`
#![expect(clippy::print_stdout, reason = "it is what this is for")]

use std::{
    sync::{
        Arc,
        atomic::{
            AtomicBool, AtomicU64,
            Ordering::{Relaxed, Release},
        },
    },
    thread,
    time::{Duration, Instant},
};

use headless::{Player, Rig, Setup, Stage, Which, build};
use project::{Chain, Clip, Device, Edit, Note, Placement, Project, Row, Settings, Slot, Track};
use timing::Quarters;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

/// How long the sound card gives for a buffer.
const PERIOD: Duration = Duration::from_nanos(BLOCK as u64 * 1_000_000_000 / RATE as u64);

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

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("it can be played").rig
}

/// What a thread that stands in for the sound card has seen. It has no right of way over
/// others, which a real one has.
#[derive(Default)]
struct Seen {
    is_over: AtomicBool,
    buffers: AtomicU64,
    late: AtomicU64,
    busy: AtomicU64,
}

impl Seen {
    fn play(&self, mut stage: Stage) {
        let (began, mut played) = (Instant::now(), 0);
        while !self.is_over.load(Relaxed) {
            if let Some(rest) = (PERIOD * played).checked_sub(began.elapsed()) {
                thread::sleep(rest);
            }
            played += 1;
            let since = Instant::now();
            stage.play(&mut [[0.0; 2]; BLOCK]);
            let busy = since.elapsed();
            self.buffers.fetch_add(1, Relaxed);
            self.late.fetch_add(u64::from(busy > PERIOD), Relaxed);
            let busy = u64::try_from(busy.as_micros()).unwrap_or(u64::MAX);
            self.busy.fetch_add(busy, Relaxed);
        }
    }

    /// What has happened since the last time.
    fn since(&self) -> String {
        let of = |count: &AtomicU64| count.swap(0, Relaxed);
        let (buffers, late, busy) = (of(&self.buffers), of(&self.late), of(&self.busy));
        let each = busy / buffers.max(1);
        let all = PERIOD.as_micros();
        format!("{each} of {all} µs for a buffer, and {late} of {buffers} took longer")
    }
}

fn wait(player: &mut Player, time: Duration) {
    let began = Instant::now();
    while began.elapsed() < time {
        player.keep_up().expect("nothing goes wrong");
        thread::sleep(Duration::from_millis(4));
    }
}

fn main() {
    let tracks = std::env::args().nth(1).and_then(|word| word.parse().ok());
    let tracks: usize = tracks.unwrap_or(100);
    let all = Project {
        speed: whole(174),
        ..song(tracks, tracks * 1_000)
    };
    let mut less = all.clone();
    less.apply(&Edit::RemoveTrack(tracks / 2));
    let mut late = less.clone();
    let frames = [("frames".to_owned(), 4_096.into())];
    late.apply(&Edit::Chain {
        track: 0,
        change: Chain::Add {
            at: usize::MAX,
            device: Device::new("lookahead", frames.into_iter().collect()),
            control: None,
        },
    });
    let setup = Setup {
        ahead: RATE / 20,
        from: Quarters::ZERO,
        looping: None,
        warm_up: Some(RATE * 10),
        engine: Which::Live,
    };
    let song = |project: &Project| project.song(RATE).expect("it plays");
    let (mut player, stage) = Player::live(song(&all), rig(&all), setup).expect("it fits");
    player.keep_up().expect("nothing goes wrong");
    let seen = Arc::new(Seen::default());
    let card = Arc::clone(&seen);
    let card = thread::spawn(move || card.play(stage));

    // Longer than new devices are ever warmed up.
    wait(&mut player, Duration::from_secs(11));
    println!("{tracks} tracks: {}", seen.since());
    for (what, to) in [
        ("Delete a track", &less),
        ("Undo that", &all),
        ("Delete it again", &less),
        ("Add 85 ms of latency", &late),
        ("Take that away", &less),
    ] {
        let began = Instant::now();
        player.mix(&to.mixed());
        player.edit(song(to)).expect("it can be followed");
        player.change(rig(to)).expect("nothing else is");
        while player.is_changing() && began.elapsed() < Duration::from_secs(10) {
            player.keep_up().expect("nothing goes wrong");
            thread::sleep(Duration::from_millis(1));
        }
        let took = began.elapsed().as_millis();
        let words = if player.is_changing() {
            "not heard"
        } else {
            "heard"
        };
        println!("{what}: {words} after {took} ms, {}", seen.since());
        if player.is_changing() {
            break;
        }
        wait(&mut player, Duration::from_millis(700));
        let _before = seen.since();
    }
    seen.is_over.store(true, Release);
    card.join().expect("it plays to the end");
    println!("{:?}", player.health());
}
