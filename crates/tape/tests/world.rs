//! A world with two sound cards whose clocks are wrong, and somebody who plays exactly in
//! time with what they hear. `WebAssembly` has neither the files nor the threads for it.
#![cfg(not(target_family = "wasm"))]

use std::{
    f64::consts::TAU,
    fs,
    path::{Path, PathBuf},
};

use sound::{Frame, Recording};
use tape::{Made, Recorder, Shape, Tape, TapeError, Track, ear};

/// Clocks are so many parts in a million too fast.
struct World {
    input: u32,
    fast_in: f64,
    fast_out: f64,
    /// From this second on, everything is heard so many frames later.
    later: (f64, f64),
    /// One callback that never came.
    missing: Option<u32>,
}

const SONG: u32 = 48_000;

/// How many frames a callback has.
const BUFFER: u32 = 256;

const SAME: World = World {
    input: SONG,
    fast_in: 0.0,
    fast_out: 0.0,
    later: (1e9, 0.0),
    missing: None,
};

/// What is played while a frame of the song is heard. A tenth of a frame too early or too
/// late is a difference of 0.01.
fn wave(frame: f64) -> f64 {
    let tone = |pitch: f64| libm::sin(TAU * pitch * frame / f64::from(SONG));
    0.4 * tone(440.0) + 0.2 * tone(3_000.0)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is a few minutes"
)]
impl World {
    /// The frame of the song that is heard at a second of the computer's clock. It starts
    /// a while after the input.
    fn heard(&self, second: f64) -> f64 {
        let late = if second >= self.later.0 {
            self.later.1
        } else {
            0.0
        };
        (second - 0.35) * f64::from(SONG) * (1.0 + self.fast_out / 1e6) - late
    }

    /// Play for so many seconds.
    fn play(&self, recorder: &Recorder, ear: &mut tape::Ear, seconds: u32) {
        let mut dice = 1_u64;
        // No reading is off by more than a third of a frame.
        let mut nanos = |second: f64| {
            dice = dice
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let error = f64::from((dice >> 40) as u32) / f64::from(1 << 24) - 0.5;
            (second * 1e9 + error * 13_000.0) as u64 + 77_000_000_000_000
        };
        let rate = f64::from(self.input) * (1.0 + self.fast_in / 1e6);
        for buffer in 0..seconds * self.input / BUFFER {
            let second = |frame: u32| f64::from(buffer * BUFFER + frame) / rate;
            let now = second(0);
            if buffer % 20 == 0 {
                let whole = self.heard(now).floor();
                let since = (self.heard(now) - whole) / f64::from(SONG);
                recorder.line().heard(whole as i64, nanos(now - since));
            }
            if self.missing != Some(buffer) {
                let sound = |frame| wave(self.heard(second(frame))) as f32;
                let sound: Vec<_> = (0..BUFFER).map(sound).collect();
                ear.hear(&sound, nanos(now));
            }
            if buffer % 1_000 == 0 {
                recorder.settle();
            }
        }
        recorder.settle();
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tape-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).expect("there is room for a folder");
        Self(path)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _it_is_gone = fs::remove_dir_all(&self.0);
    }
}

fn mono(path: PathBuf) -> Track {
    Track {
        path,
        first: 0,
        is_stereo: false,
    }
}

/// Record a world for so many seconds.
fn recorded(world: &World, path: &Path, seconds: u32) -> tape::State {
    let shape = Shape {
        rate: world.input,
        channels: 1,
    };
    let (mut ear, inlet) = ear(shape);
    let recorder = Recorder::new(inlet, |_| None);
    recorder.start(mono(path.into()));
    recorder.settle();
    world.play(&recorder, &mut ear, seconds);
    let state = recorder.state();
    assert_eq!(state.problem, None);
    state
}

fn read(file: &Path) -> Recording {
    Recording::read(&fs::read(file).expect("it is there")).expect("it is a sound")
}

/// Nothing at all.
fn is_silent(sound: &[Frame]) -> bool {
    sound.iter().flatten().all(|side| side.to_bits() == 0)
}

/// What a file that was made has, and how far it is from what was played, at most.
fn apart(made: Made, file: &Path, (from, to): (i64, i64)) -> f64 {
    let sound = read(file);
    assert_eq!(sound.rate, SONG);
    assert_eq!(sound.frames.len() as u64, made.frames);
    let apart = |frame: i64| {
        let at = usize::try_from(frame - made.first).expect("it is in there");
        #[expect(clippy::cast_precision_loss, reason = "it is a few minutes")]
        let played = wave(frame as f64);
        (f64::from(sound.frames[at][0]) - played).abs()
    };
    (from..to).map(apart).fold(0.0, f64::max)
}

const fn second(second: i64) -> i64 {
    second * SONG as i64
}

#[test]
fn two_clocks_that_drift_apart_are_brought_together() {
    // After a minute these are 720 frames apart, which is 15 ms.
    for (fast_in, fast_out) in [(170.0, -80.0), (-30.0, 45.0)] {
        let folder = Folder::new(&format!("drift{fast_in}"));
        let world = World {
            fast_in,
            fast_out,
            ..SAME
        };
        recorded(&world, &folder.at("tape"), 60);
        let tape = Tape::open(&folder.at("tape")).unwrap();
        for part in [(second(1), second(3)), (second(54), second(57))] {
            let clip = folder.at(&format!("clip-{}", part.0));
            let made = tape.make(part, SONG, &clip).unwrap();
            assert!(!made.is_untouched);
            let apart = apart(made, &clip, part);
            assert!(
                apart < 0.01,
                "{apart} in {part:?}, {fast_in} and {fast_out}"
            );
        }
    }
}

#[test]
fn an_input_at_another_rate_is_brought_to_that_of_the_song() {
    let folder = Folder::new("rate");
    let world = World {
        input: 44_100,
        fast_in: 25.0,
        ..SAME
    };
    recorded(&world, &folder.at("tape"), 10);
    let tape = Tape::open(&folder.at("tape")).unwrap();
    let part = (second(4), second(6));
    let made = tape.make(part, SONG, &folder.at("clip")).unwrap();
    let apart = apart(made, &folder.at("clip"), part);
    assert!(apart < 0.01, "{apart}");
}

#[test]
fn with_one_clock_nothing_is_changed_and_there_is_a_little_more() {
    let folder = Folder::new("one");
    recorded(&SAME, &folder.at("tape"), 10);
    let tape = Tape::open(&folder.at("tape")).unwrap();
    let made = tape
        .make((second(4), second(5)), SONG, &folder.at("clip"))
        .unwrap();
    assert!(made.is_untouched);
    assert_eq!(
        (made.first, made.frames, made.channels),
        (second(2), 5 * u64::from(SONG), 1)
    );
    let (tape, clip) = (
        read(&folder.at("tape")).frames,
        read(&folder.at("clip")).frames,
    );
    // The input had begun 350 ms, or 16,800 frames, before the song was heard.
    let ahead = 16_800 + 2 * SONG as usize;
    assert_eq!(clip[..], tape[ahead..ahead + clip.len()]);
}

#[test]
fn what_got_lost_is_silent_and_the_rest_is_in_time() {
    let folder = Folder::new("lost");
    let world = World {
        missing: Some(900),
        ..SAME
    };
    let state = recorded(&world, &folder.at("tape"), 8);
    assert_eq!(state.lost, u64::from(BUFFER));
    let tape = Tape::open(&folder.at("tape")).unwrap();
    let part = (second(0), second(6));
    let made = tape.make(part, SONG, &folder.at("clip")).unwrap();
    // It was the 900th, and the song began 16,800 frames in.
    let hole = i64::from(900 * BUFFER) - 16_800;
    let end = hole + i64::from(BUFFER);
    assert!(apart(made, &folder.at("clip"), (part.0, hole)) < 0.05);
    assert!(apart(made, &folder.at("clip"), (end, part.1)) < 0.05);
    let sound = Recording::read(&fs::read(folder.at("clip")).unwrap()).unwrap();
    let at = usize::try_from(hole - made.first).unwrap();
    assert!(is_silent(&sound.frames[at..at + BUFFER as usize]));
}

#[test]
fn devices_that_take_longer_from_now_on_move_what_comes_after() {
    let folder = Folder::new("later");
    let world = World {
        later: (5.0, 1_800.0),
        fast_in: 60.0,
        ..SAME
    };
    recorded(&world, &folder.at("tape"), 10);
    let tape = Tape::open(&folder.at("tape")).unwrap();
    let part = (second(1), second(8));
    let made = tape.make(part, SONG, &folder.at("clip")).unwrap();
    // It is changed at 4.65 seconds of the song, and the next look at it is 107 ms later.
    let (before, after) = (second(4) + 28_000, second(4) + 36_000);
    assert!(apart(made, &folder.at("clip"), (part.0, before)) < 0.01);
    assert!(apart(made, &folder.at("clip"), (after, part.1)) < 0.01);
}

#[test]
fn a_tape_whose_program_is_gone_can_still_be_used() {
    let folder = Folder::new("gone");
    let shape = Shape {
        rate: SONG,
        channels: 1,
    };
    let (mut ear, inlet) = ear(shape);
    let recorder = Recorder::new(inlet, |_| None);
    recorder.start(mono(folder.at("tape")));
    recorder.settle();
    SAME.play(&recorder, &mut ear, 4);
    // What is there while it still goes on, with a last line that isn't whole.
    fs::copy(folder.at("tape"), folder.at("found")).unwrap();
    let beside = fs::read_to_string(folder.at("tape.moments")).unwrap();
    fs::write(folder.at("found.moments"), beside + "out 9").unwrap();
    let tape = Tape::open(&folder.at("found")).unwrap();
    let part = (second(1), second(3));
    let made = tape.make(part, SONG, &folder.at("clip")).unwrap();
    assert!(apart(made, &folder.at("clip"), part) < 0.05);
    Tape::forget(&folder.at("found")).unwrap();
    assert!(!folder.at("found").exists() && !folder.at("found.moments").exists());
}

#[test]
fn a_clip_that_begins_before_the_tape_is_silent_until_then() {
    let folder = Folder::new("before");
    recorded(&SAME, &folder.at("tape"), 3);
    let tape = Tape::open(&folder.at("tape")).unwrap();
    let part = (second(-1), second(4));
    let made = tape.make(part, SONG, &folder.at("clip")).unwrap();
    assert_eq!((made.first, made.frames), (second(-1), 5 * u64::from(SONG)));
    let sound = Recording::read(&fs::read(folder.at("clip")).unwrap()).unwrap();
    let silent = SONG as usize - 16_800;
    assert!(is_silent(&sound.frames[..silent]));
    assert!(!is_silent(&sound.frames[silent..=silent + 1]));
}

#[test]
fn every_track_gets_its_own_channels() {
    let folder = Folder::new("channels");
    let shape = Shape {
        rate: SONG,
        channels: 4,
    };
    let (mut ear, inlet) = ear(shape);
    let loudest = inlet.loudest();
    let recorder = Recorder::new(inlet, |_| None);
    let both = Track {
        path: folder.at("both"),
        first: 0,
        is_stereo: true,
    };
    let third = Track {
        first: 2,
        ..mono(folder.at("third"))
    };
    recorder.start(both);
    recorder.start(third);
    recorder.settle();
    let frames: Vec<f32> = (0..700_u16)
        .flat_map(|at| [0.0, 0.25, 0.5, -0.75].map(|side| side + f32::from(at) / 8_192.0))
        .collect();
    ear.hear(&frames, 1_000);
    recorder.settle();
    let (both, third) = (read(&folder.at("both")), read(&folder.at("third")));
    assert_eq!((both.channels, third.channels), (2, 1));
    assert_eq!((both.frames.len(), third.frames.len()), (700, 700));
    let grown = 699.0 / 8_192.0;
    assert_eq!(both.frames[699], [grown, 0.25 + grown]);
    assert_eq!(third.frames[699], [0.5 + grown; 2]);
    // The last began the furthest down.
    assert_eq!(loudest.take(), [grown, 0.25 + grown, 0.5 + grown, 0.75]);
    assert_eq!(loudest.take(), [0.0; 4]);
}

#[test]
fn a_disk_that_fills_up_is_said_and_then_ends_it() {
    let folder = Folder::new("full");
    let shape = Shape {
        rate: SONG,
        channels: 1,
    };
    // A second takes 192,000 bytes.
    for (seconds, goes_on) in [(700, true), (500, true), (59, false)] {
        let (mut ear, inlet) = ear(shape);
        let recorder = Recorder::new(inlet, move |_| Some(seconds * 192_000));
        recorder.start(mono(folder.at("tape")));
        recorder.settle();
        ear.hear(&[0.5; 64], 1_000);
        recorder.settle();
        let state = recorder.state();
        assert_eq!(state.room, (seconds < 600).then_some(seconds));
        assert_eq!(state.problem.is_none(), goes_on, "{state:?}");
        assert_eq!(state.seconds.is_some(), goes_on);
        assert!(folder.at("tape").exists());
    }
}

#[test]
fn nothing_to_go_by_is_said() {
    let folder = Folder::new("nothing");
    let nowhere = Tape::open(&folder.at("tape")).unwrap_err();
    assert!(matches!(nowhere, TapeError::File(_)), "{nowhere:?}");
    let shape = Shape {
        rate: SONG,
        channels: 1,
    };
    let (mut ear, inlet) = ear(shape);
    let recorder = Recorder::new(inlet, |_| None);
    recorder.start(mono(folder.at("tape")));
    recorder.settle();
    assert_eq!(
        Tape::open(&folder.at("tape")).unwrap_err(),
        TapeError::Empty
    );
    ear.hear(&[0.5; 64], 1_000);
    recorder.settle();
    let tape = Tape::open(&folder.at("tape")).unwrap();
    let made = tape.make((0, 10), SONG, &folder.at("clip"));
    assert_eq!(made, Err(TapeError::Empty), "nobody heard a song");
    assert!(!folder.at("clip").exists());
}

#[test]
fn one_that_begins_later_leaves_the_others_alone() {
    let folder = Folder::new("later-one");
    let shape = Shape {
        rate: SONG,
        channels: 1,
    };
    let (mut ear, inlet) = ear(shape);
    let recorder = Recorder::new(inlet, |_| None);
    let hundred = |ear: &mut tape::Ear, number: u32| {
        let nanos = u64::from(number) * 100 * 1_000_000_000 / u64::from(SONG);
        ear.hear(&[0.5; 100], nanos);
        recorder.settle();
    };
    recorder.start(mono(folder.at("first")));
    recorder.settle();
    hundred(&mut ear, 0);
    recorder.start(mono(folder.at("second")));
    recorder.settle();
    hundred(&mut ear, 1);
    recorder.end(&folder.at("first"));
    recorder.settle();
    hundred(&mut ear, 2);
    let length = |name: &str| {
        let file = fs::read(folder.at(name)).unwrap();
        Recording::read(&file).unwrap().frames.len()
    };
    // The second has what came in right before it as well.
    assert_eq!((length("first"), length("second")), (200, 300));
    assert!(recorder.state().seconds.is_some());
    recorder.end(&folder.at("second"));
    recorder.settle();
    assert_eq!(recorder.state(), tape::State::default());
}

#[test]
fn it_can_be_closed_while_somebody_still_has_a_line() {
    let folder = Folder::new("line");
    let (_ear, inlet) = ear(Shape {
        rate: SONG,
        channels: 1,
    });
    let recorder = Recorder::new(inlet, |_| None);
    recorder.start(mono(folder.at("tape")));
    let line = recorder.line();
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(recorder);
        tell.send(()).expect("somebody waits");
    });
    let soon = std::time::Duration::from_secs(5);
    assert_eq!(told.recv_timeout(soon), Ok(()));
    line.heard(0, 1);
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_read_any_of_it() {
    use std::os::unix::fs::PermissionsExt;

    let folder = Folder::new("private");
    // Somebody who knows the name can't have it written elsewhere.
    fs::write(folder.at("elsewhere"), "mine").unwrap();
    std::os::unix::fs::symlink(folder.at("elsewhere"), folder.at("tape")).unwrap();
    std::os::unix::fs::symlink(folder.at("elsewhere"), folder.at("clip")).unwrap();
    recorded(&SAME, &folder.at("tape"), 3);
    let tape = Tape::open(&folder.at("tape")).unwrap();
    let clip = folder.at("clip");
    tape.make((0, 100), SONG, &clip).unwrap_err();
    assert!(clip.is_symlink());
    fs::remove_file(&clip).unwrap();
    tape.make((0, 100), SONG, &clip).unwrap();
    assert_eq!(fs::read(folder.at("elsewhere")).unwrap(), b"mine");
    for name in ["tape", "tape.moments", "clip"] {
        let about = fs::symlink_metadata(folder.at(name)).unwrap();
        assert!(about.is_file(), "{name}");
        assert_eq!(about.permissions().mode() & 0o777, 0o600, "{name}");
    }
    let files = fs::read_dir(&folder.0).unwrap().count();
    assert_eq!(files, 4, "nothing is left over");
}

#[test]
fn what_came_in_right_before_it_began_is_there_too() {
    let folder = Folder::new("before-it");
    let (mut ear, inlet) = ear(Shape {
        rate: SONG,
        channels: 1,
    });
    let recorder = Recorder::new(inlet, |_| None);
    // Three seconds in tenths, each with a number of its own.
    for tenth in 0..30_u8 {
        let nanos = u64::from(tenth) * 100_000_000 + 1;
        ear.hear(&vec![f32::from(tenth); 4_800], nanos);
    }
    // The thread that writes hasn't had a chance yet.
    recorder.start(mono(folder.at("tape")));
    ear.hear(&vec![30.0; 4_800], 3_000_000_001);
    recorder.settle();
    let tape = read(&folder.at("tape"));
    let tenths: Vec<_> = tape.frames.iter().map(|frame| frame[0]).collect();
    let (first, last) = (tenths[0], tenths[tenths.len() - 1]);
    assert_eq!(last.to_bits(), 30.0_f32.to_bits());
    assert!((19.0..=20.0).contains(&first), "it begins with {first}");
    assert_eq!(recorder.state().lost, 0);
}

#[test]
fn one_lost_small_callback_counts_even_if_the_next_is_large() {
    let folder = Folder::new("small-gap");
    let (mut ear, inlet) = ear(Shape {
        rate: SONG,
        channels: 1,
    });
    let recorder = Recorder::new(inlet, |_| None);
    recorder.start(mono(folder.at("tape")));
    recorder.settle();
    ear.hear(&[0.5; 32], 1_000);
    ear.hear(
        &[0.25; 1024],
        1_000 + 64 * 1_000_000_000_u64 / u64::from(SONG),
    );
    recorder.settle();
    assert_eq!(recorder.state().lost, 32);
    let tape = read(&folder.at("tape"));
    assert_eq!(tape.frames.len(), 1088);
    assert!(is_silent(&tape.frames[32..64]));
    assert_eq!(tape.frames[64], [0.25; 2]);
}

#[test]
fn making_a_clip_never_replaces_an_existing_file() {
    let folder = Folder::new("no-replacement");
    recorded(&SAME, &folder.at("tape"), 3);
    let tape = Tape::open(&folder.at("tape")).unwrap();
    let file = folder.at("clip");
    let old = b"a recording from an earlier take";
    fs::write(&file, old).unwrap();
    tape.make((0, 100), SONG, &file).unwrap_err();
    assert_eq!(fs::read(&file).unwrap(), old);
}

#[path = "world/gaps.rs"]
mod gaps;

#[path = "world/late.rs"]
mod late;
