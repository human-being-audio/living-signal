//! Wall time and, where available, thread CPU time from input through a headless
//! frame while the Arrangement plays. Block times are measured separately.
//! `cargo run --release -p desktop --example flow`. An optional count
//! sets the number of 32-frame sweeps per action (one to four, default three).

#![expect(clippy::print_stdout, reason = "the example reports elapsed times")]

use std::{
    fs,
    time::{Duration, Instant},
};

use desktop::{Window, app, crowd};
use project::{Clip, Note, Onto, Placement, Project};
use rune::{Env, GesturePhase, Key, KeyEvent, MagnifyEvent, Mods, PhysicalInput, Runtime};
use serde_json::Value;
use studio::{Buffer, Command, Reading, Rehearsal, Studio, Venue};
use timing::Quarters;

const PLACES: usize = 12;
const SOUNDS: usize = 8;
const STEP: f64 = 1.0 / 60.0;
const TARGETS: [&str; 4] = ["Kick 1", "Snare 1", "Hats 1", "Breaks 1"];

/// Each four-bar phrase has one note per sixteenth or a chord per beat.
/// Every fourth track is audio. Leave room after the second placement to edit.
fn arranged() -> (Project, usize) {
    let mut song = crowd();
    let start = song.clips.len();
    for index in 0..64 {
        let audio = index % 4 == 3;
        let first = song.clips.len();
        for voice in 0..2 {
            let mut clip = Clip {
                name: format!("Phrase {}", voice + 1),
                length: Quarters::whole(16),
                ..Clip::default()
            };
            if !audio {
                let chord = index % 8 == 6;
                let note = |i: u8| Note {
                    at: Quarters::new(i64::from(if chord { i / 4 * 4 } else { i }), 4)
                        .expect("a sixteenth"),
                    length: Quarters::new(if chord { 7 } else { 1 }, 8).expect("eighths"),
                    key: if chord {
                        48 + 3 * (i % 4)
                    } else {
                        36 + ((i + voice) % 5)
                    },
                    ..Note::default()
                };
                clip.notes = (0..64).map(note).collect();
            }
            song.clips.push(clip);
        }
        let place = |i: usize| Placement {
            clip: u32::try_from(first + i % 2).expect("a clip index"),
            at: Quarters::whole(16 * u32::try_from(i + usize::from(i >= 2)).expect("a bar")),
            length: Quarters::whole(16),
            ..Placement::default()
        };
        song.tracks[index].placements = (0..PLACES).map(place).collect();
    }
    (song, start)
}

/// The usual file reader prepares all the waveforms before Play.
/// The fixture is never read from disk by the audio path.
fn load(window: &mut Window, first: usize) {
    let folder = std::env::temp_dir().join(format!("flow-{}", std::process::id()));
    fs::create_dir(&folder).expect("a fresh folder");
    for i in 0..SOUNDS {
        // Just under four bars at 174 BPM. Vary the transients between sources.
        let samples: Vec<_> = (0..264_827)
            .map(|t| {
                let phase = u16::try_from(t % (9_000 + 651 * i)).expect("a short hit");
                let sample = 0.05 * (1.0 - f32::from(phase) / 6_000.0).max(0.0);
                [sample, -sample]
            })
            .collect();
        fs::write(
            folder.join(format!("{i}.wav")),
            sound::write(48_000, &samples),
        )
        .expect("room for a waveform");
    }
    for track in (3..64).step_by(4) {
        for take in 0..2 {
            let clip = first + track * 2 + take;
            let i = (track / 4 * 2 + take) % SOUNDS;
            let path = folder.join(format!("{i}.wav"));
            window.act(Command::AddSound {
                path,
                onto: Onto::Clip(clip),
            });
            let begin = Instant::now();
            while window.studio.reads() > 0 {
                assert!(
                    begin.elapsed() < Duration::from_secs(10),
                    "reading a fixture"
                );
                std::thread::sleep(Duration::from_millis(1));
                window.look();
            }
            window.look();
            let phrase = &window.studio.project().clips[clip];
            assert_eq!(phrase.length, Quarters::whole(16));
            assert_eq!(phrase.sounds.len(), 1);
            assert!(matches!(
                window.studio.reading(&phrase.sounds[0]),
                Some(Reading::Ready(_))
            ));
        }
    }
    fs::remove_dir_all(folder).expect("only the fixture folder");
}

fn report(what: &str, times: &mut [Duration], budget: Duration) {
    times.sort_unstable();
    let n = times.len();
    let ms = |index: usize| times[index].as_secs_f64() * 1_000.0;
    let median = f64::midpoint(ms((n - 1) / 2), ms(n / 2));
    let p95 = ms((95 * n).div_ceil(100) - 1);
    let peak = ms(n - 1);
    let slow = times.iter().filter(|&&time| time > budget).count();
    println!("{what:>9} {n:4}   {median:7.3} {p95:7.3} {peak:7.3}    {slow}");
}

type Screen = Runtime<Window>;

/// Read the same targets a screen reader sees. Run outside the measured frames.
fn targets(screen: &Screen, expected: usize) -> [[f32; 4]; 4] {
    let tree: Value = serde_json::from_str(&screen.accessibility_json().to_string()).expect("tree");
    let mut points = [[0.0; 4]; 4];
    let (mut placed, mut selected) = (0, 0);
    let mut left = vec![&tree];
    while let Some(node) = left.pop() {
        left.extend(node["children"].as_array().into_iter().flatten());
        let name = node["name"].as_str().unwrap_or_default();
        if node["role"] != "list-box-option" || !name.contains(", Phrase ") {
            continue;
        }
        placed += 1;
        let on = node["states"]
            .as_array()
            .is_some_and(|s| s.iter().any(|v| v == "selected"));
        if on {
            selected += 1;
        }
        if let Some((track, _)) = name.split_once(", Phrase 2 at 5,")
            && let Some(index) = TARGETS.iter().position(|&t| t == track)
        {
            assert_eq!(on, expected > 0);
            #[expect(
                clippy::cast_possible_truncation,
                reason = "Rune uses f32 layout points"
            )]
            let bounds = [0, 1, 2, 3].map(|i| node["bounds"][i].as_f64().expect("bounds") as f32);
            points[index] = bounds;
        }
    }
    assert_eq!(placed, PLACES * 64);
    assert_eq!(selected, expected);
    assert!(points.iter().all(|p| p[2] > 0.0), "{points:?}");
    points
}

struct Desk {
    screen: Screen,
    room: Rehearsal,
    blocks: Vec<Duration>,
}

impl Desk {
    fn new() -> Self {
        let mut room = Rehearsal::default();
        room.set_buffer(Buffer::Frames256);
        let (song, start) = arranged();
        let mut window = Window::new(Studio::new(song, Box::new(room.clone())));
        load(&mut window, start);
        assert_eq!(window.studio.sample_rate(), 48_000);
        assert_eq!(window.studio.buffer(), Buffer::Frames256);
        window.show_arrangement();
        window.act(Command::Play);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut screen = app(move || window).headless_runtime((1_400.0, 900.0), env);
        screen.frame(0.0);
        Self {
            screen,
            room,
            blocks: Vec::new(),
        }
    }

    fn action(
        &mut self,
        name: &str,
        count: usize,
        mut input: impl FnMut(&mut Screen, usize),
        mut check: impl FnMut(&Screen, usize),
    ) {
        let start = self.screen.state.studio.position();
        let mut frames = Vec::with_capacity(count);
        let mut cpu = Vec::with_capacity(count);
        for i in 0..count {
            // Exactly 6,400 frames every eight pictures at 48 kHz.
            for _ in 0..3 + usize::from(i % 8 == 7) {
                let begin = Instant::now();
                self.room.wait(256);
                self.blocks.push(begin.elapsed());
            }
            let mark = rune::thread_cpu_mark();
            let begin = Instant::now();
            input(&mut self.screen, i);
            self.screen.frame(STEP);
            let elapsed = begin.elapsed();
            if let Some(ns) = mark.and_then(rune::thread_cpu_since) {
                cpu.push(Duration::from_secs_f64(ns * 1.0e-9));
            }
            frames.push(elapsed);
            check(&self.screen, i);
            let studio = &self.screen.state.studio;
            assert_eq!(studio.problem(), None);
            assert!(studio.is_playing());
            assert_eq!(studio.audio_health().frames, 256);
        }
        let now = self.screen.state.studio.now().expect("playing");
        assert!(now.place > start);
        assert_eq!(now.speed, Quarters::whole(174));
        assert_eq!(now.tracks.len(), 64);
        assert_eq!(now.late, 0);
        let heard = self.room.heard();
        assert_eq!(heard.len(), count * 800);
        assert!(heard.iter().flatten().all(|s| s.is_finite()));
        assert!(heard.iter().flatten().any(|s| s.abs() > 0.001));
        if name.is_empty() {
            self.blocks.clear();
        } else {
            let budget = Duration::from_secs_f64(STEP);
            report(name, &mut frames, budget);
            if cpu.len() == count {
                report(&format!("{name}CPU"), &mut cpu, budget);
            }
        }
    }

    fn select(&mut self) -> (f32, f32) {
        let points = targets(&self.screen, 0);
        for (i, [x, y, width, height]) in points.into_iter().enumerate() {
            let (x, y) = (x + width / 2.0, y + height / 2.0);
            let mods = if i == 0 { Mods::NONE } else { Mods::SHIFT };
            self.screen.physical_input(PhysicalInput::Modifiers(mods));
            self.screen.pointer_down(x, y);
            self.screen.pointer_up(x, y);
            self.screen.frame(0.0);
        }
        self.screen
            .physical_input(PhysicalInput::Modifiers(Mods::NONE));
        self.screen.frame(0.0);
        let [x, y, w, h] = targets(&self.screen, 4)[0];
        assert!((w - 128.0).abs() < 0.1);
        (x + w / 2.0, y + h / 2.0)
    }
}

fn move_clips(desk: &mut Desk, count: usize, (x, y): (f32, f32)) {
    let undo = desk.screen.state.studio.undo_step();
    desk.screen.pointer_down(x, y);
    desk.screen.frame(0.0);
    desk.action(
        "drag",
        count,
        |screen, i| {
            let n = i16::try_from(i % 32).expect("short sweep");
            let dx = 6.0 * f32::from(16 - (15 - n).abs());
            screen.pointer_move(x + dx, y);
        },
        |screen, i| {
            let studio = &screen.state.studio;
            assert_eq!(studio.undo_step(), undo);
            if i % 32 == 15 {
                for t in 0..4 {
                    let placement = studio.project().tracks[t].placements[1];
                    assert_eq!(placement.at, Quarters::whole(16));
                    let key = format!("placed-{}", placement.id);
                    let ([left, _, w, _], _) = screen.presented(&key).expect("a moving selection");
                    assert!(
                        (left + w / 2.0 - x - 96.0).abs() < 0.1,
                        "drag at {left}, held at {x}"
                    );
                }
            }
        },
    );
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    targets(&desk.screen, 4);
    assert_eq!(desk.screen.state.studio.undo_step(), undo);
    desk.action(
        "edit",
        count,
        |screen, i| {
            let key = if i % 2 == 0 { Key::Right } else { Key::Left };
            screen.key(KeyEvent {
                key,
                mods: Mods::NONE,
            });
        },
        |screen, i| {
            let song = screen.state.studio.project();
            for t in 0..64 {
                let beat = if t < 4 && i % 2 == 0 { 17 } else { 16 };
                assert_eq!(song.tracks[t].placements[1].at, Quarters::whole(beat));
            }
        },
    );
    assert_ne!(desk.screen.state.studio.undo_step(), undo);
    targets(&desk.screen, 4);
}

fn navigate(desk: &mut Desk, count: usize, (x, y): (f32, f32)) {
    let undo = desk.screen.state.studio.undo_step();
    let pinch = |phase, delta| MagnifyEvent::new(delta).at(x, y).phase(phase);
    desk.screen.magnify_event(pinch(GesturePhase::Began, 0.0));
    desk.screen.frame(0.0);
    let factor = libm::powf(2.0, 1.0 / 16.0);
    let mut far = 0.0_f64;
    desk.action(
        "pinch",
        count,
        |screen, i| {
            let change = if i % 32 < 16 { factor } else { factor.recip() };
            screen.magnify_event(pinch(GesturePhase::Moved, change - 1.0));
        },
        |screen, _| {
            let left = screen.scroll_offset_f64("arrangement").expect("scroll").0;
            far = far.max(left);
        },
    );
    assert!((far - 192.0).abs() < 0.1, "anchor moved by {far}");
    desk.screen.magnify_event(pinch(GesturePhase::Ended, 0.0));
    desk.screen.frame(0.0);
    targets(&desk.screen, 4);
    let mut bottom = 0.0_f64;
    desk.action(
        "scroll",
        count,
        |screen, i| {
            screen.wheel_xy(x, y, 0.0, if i % 32 < 16 { -32.0 } else { 32.0 });
        },
        |screen, _| {
            let top = screen.scroll_offset_f64("arrangement").expect("scroll").1;
            bottom = bottom.max(top);
        },
    );
    assert!(bottom > 400.0, "only scrolled {bottom}");
    assert_eq!(desk.screen.state.studio.undo_step(), undo);
    targets(&desk.screen, 4);
}

fn main() {
    let sweeps = std::env::args()
        .nth(1)
        .map_or(3, |n| n.parse().expect("number of sweeps"));
    // Finish before the four-bar gap at beat 32, while all 64 tracks play.
    assert!((1..=4).contains(&sweeps));
    let count = sweeps * 32;
    let mut desk = Desk::new();
    println!("  action     n    p50 ms  p95 ms  max ms  over");
    desk.action("", 16, |_, _| {}, |_, _| {});
    desk.action("play", count, |_, _| {}, |_, _| {});
    let spot = desk.select();
    move_clips(&mut desk, count, spot);
    navigate(&mut desk, count, spot);
    report(
        "block",
        &mut desk.blocks,
        Duration::from_secs_f64(256.0 / 48_000.0),
    );
}
