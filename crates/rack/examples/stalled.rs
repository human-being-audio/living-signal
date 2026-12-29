//! What plugins that hang, or that are too slow, cost the thread that fills the buffers.
//!
//! `cargo run --release -p rack --example stalled`
//!
//! Every track plays through a stand-in for a plugin. Some of those never answer, and some
//! take 20 ms each time. Like the line to a real one, a stand-in isn't asked again before it
//! has caught up. It takes about 20 seconds, and nothing is heard.

#![expect(clippy::print_stdout, reason = "it is a report")]

use std::{
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use engine::{Frame, Outside, Piece, Remote, Told};
use headless::{Player, Setup, Which, build_with};
use plugins::hurry;
use project::{Clip, Device, Format, Note, Placement, Project, Settings, Track};
use timing::{Latency, Quarters};

const RATE: u32 = 48_000;
const TRACKS: usize = 8;

/// How long a stand-in takes for each block. `None` is for ever.
type Takes = Option<Duration>;

#[derive(Debug)]
struct StandIn {
    takes: Takes,
    /// When it is done with what it was asked last, and if somebody has waited in vain.
    state: Mutex<(Option<Instant>, bool)>,
}

impl Remote for StandIn {
    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, _: &Piece, _: &[Frame], _: &[Told]) -> Option<u32> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let (done, was_late) = &mut *state;
        let now = Instant::now();
        if *was_late && done.is_none_or(|done| done > now) {
            return None;
        }
        (*done, *was_late) = (self.takes.map(|takes| now + takes), false);
        Some(0)
    }

    fn answer(&self, _: u32, out: &mut [Frame], patience: Duration) -> bool {
        let done = self.state.lock().unwrap_or_else(PoisonError::into_inner).0;
        let until = Instant::now() + patience;
        let answers = done.is_some_and(|done| done <= until);
        let until = done.map_or(until, |done| done.min(until));
        while Instant::now() < until {
            std::hint::spin_loop();
        }
        if answers {
            out.fill([0.1; 2]);
        } else {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.1 = true;
        }
        answers
    }

    fn rests(&self) -> bool {
        false
    }
}

fn main() {
    let _hurries = hurry(Duration::from_millis(3));
    let slow = Some(Duration::from_millis(20));
    for block in [64_u32, 256] {
        let period = Duration::from_secs_f64(f64::from(block) / f64::from(RATE));
        println!("{block} frames, which are {} us:", period.as_micros());
        for (what, takes) in [("hang", None), ("take 20 ms", slow)] {
            for bad in [0, 1, 2, 4, 8] {
                let (late, buffers, most) = play(bad, takes, (block, period));
                let share = most.as_secs_f64() / period.as_secs_f64() * 100.0;
                println!(
                    "  {bad} of {TRACKS} {what:10}: {late:4} of {buffers} buffers were late, the longest took {:5} us ({share:3.0}%)",
                    most.as_micros()
                );
            }
        }
    }
}

/// Play for a second, and say how many buffers took longer than there is time for them.
fn play(bad: usize, takes: Takes, (block, period): (u32, Duration)) -> (u32, u32, Duration) {
    let outside: Vec<_> = (0..TRACKS)
        .map(|track| {
            let takes = if track < bad {
                takes
            } else {
                Some(Duration::ZERO)
            };
            let state = Mutex::default();
            Arc::new(Outside::new(
                Arc::new(StandIn { takes, state }),
                RATE as usize,
            ))
        })
        .collect();
    let find = |track: usize, _: usize| outside.get(track).map(Arc::clone);
    let song = song();
    let rig = build_with(&song, RATE, &find).expect("it can be built").rig;
    let setup = Setup {
        ahead: RATE / 20,
        from: Quarters::ZERO,
        looping: None,
        warm_up: Some(RATE),
        engine: Which::Live,
    };
    let song = song.song(RATE).expect("it can be played");
    let (mut player, mut stage) = Player::live(song, rig, setup).expect("it fits");
    let (mut late, mut most) = (0, Duration::ZERO);
    let buffers = RATE / block;
    let mut sound = vec![[0.0; 2]; block as usize];
    let mut next = Instant::now();
    for buffer in 0..buffers {
        player.keep_up().expect("nothing goes wrong");
        next = Instant::now().max(next + period);
        thread::sleep(next.saturating_duration_since(Instant::now()));
        let began = Instant::now();
        stage.play(&mut sound);
        let took = began.elapsed();
        // Everything is new in the first ones, but nothing is waited for yet.
        if buffer > 0 {
            late += u32::from(took > period);
            most = most.max(took);
        }
    }
    (late, buffers, most)
}

fn song() -> Project {
    let clip = Clip {
        length: Quarters::whole(4),
        notes: vec![Note {
            length: Quarters::whole(1),
            key: 40,
            ..Note::default()
        }],
        ..Clip::default()
    };
    let track = |_| Track {
        devices: vec![
            Device::new("bass", Settings::new()),
            Device::plugin(Format::Clap, "", "", false),
        ],
        placements: vec![Placement {
            clip: 0,
            at: Quarters::ZERO,
            length: Quarters::whole(64),
            offset: Quarters::ZERO,
            ..Placement::default()
        }],
        ..Track::default()
    };
    Project {
        clips: vec![clip].into(),
        tracks: (0..TRACKS).map(track).collect(),
        ..Project::default()
    }
}
