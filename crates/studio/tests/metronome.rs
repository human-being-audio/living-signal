//! The click along with the song belongs to whoever plays, and not to the music.
//! `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

mod common;
#[path = "common/search.rs"]
mod search;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use common::{jam, q};
use headless::{FADE, Frame};
use project::Project;
use studio::{Buffer, Command, Gesture, Rehearsal, Studio};

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("metronome-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

/// Somebody who does the same things with it and without it.
struct Player {
    studio: Studio,
    room: Rehearsal,
}

impl Player {
    fn new(song: &Project, is_on: bool) -> Self {
        let room = Rehearsal::default();
        let mut studio = Studio::new(song.clone(), Box::new(room.clone()));
        assert!(!studio.has_metronome(), "nobody has asked for it");
        if is_on {
            studio.act(Command::Metronome(true));
        }
        assert_eq!(studio.has_metronome(), is_on);
        studio.look();
        Self { studio, room }
    }

    fn act(&mut self, command: Command) {
        self.studio.act(command);
        assert_eq!(self.studio.problem(), None);
    }

    /// Returns what was heard meanwhile.
    fn wait(&mut self, frames: usize) -> Vec<Frame> {
        for _ in 0..frames.div_ceil(4_800) {
            self.room.wait(4_800);
            self.studio.look();
        }
        self.room.heard()
    }
}

/// Where the one begins to differ from the other after it hasn't for a while.
fn clicks(with: &[Frame], without: &[Frame]) -> Vec<usize> {
    assert_eq!(with.len(), without.len());
    let (mut same, mut found) = (1_000, vec![]);
    for (at, (with, without)) in with.iter().zip(without).enumerate() {
        if with.map(f32::to_bits) == without.map(f32::to_bits) {
            same += 1;
        } else {
            if same > 500 {
                found.push(at);
            }
            same = 0;
        }
    }
    found
}

fn is_heard(frame: Frame) -> bool {
    frame.iter().any(|side| side.abs() > 0.0)
}

/// The first frame that isn't silent.
fn begins(heard: &[Frame]) -> usize {
    let loud = heard.iter().position(|&frame| is_heard(frame));
    loud.expect("there is something to hear")
}

/// At 120 a beat lasts 24,000 frames. There is a kick on the first of every bar, so the
/// song itself says when that is heard. All of it is 6,144 frames late.
#[test]
fn it_goes_with_every_run_and_every_jump() {
    let song = jam();
    let mut both = [true, false].map(|is_on| Player::new(&song, is_on));
    let mut section = |command: &Command, frames: usize| {
        let [with, without] = both.each_mut().map(|player| {
            player.act(command.clone());
            player.wait(frames)
        });
        (clicks(&with, &without), without)
    };
    let on = |from: usize, count: usize| (0..count).map(move |beat| from + beat * 24_000);
    let nothing: Vec<usize> = vec![];
    // It is silent until somebody plays, and after the song has rung out.
    assert_eq!(section(&Command::StartAt(q(4, 1)), 96_000).0, nothing);
    let (found, song) = section(&Command::Play, 100_800);
    let first = begins(&song);
    assert!(first >= 6_144);
    assert_eq!(found, on(first, 4).collect::<Vec<_>>());
    // Jump to the third beat of another bar. What played before is let go first, and then
    // it takes as long as it did from rest.
    let (found, _) = section(&Command::PlayFrom(q(10, 1)), 100_800);
    let after: Vec<_> = found
        .into_iter()
        .filter(|&at| at >= FADE as usize)
        .collect();
    assert_eq!(after, on(first + FADE as usize, 4).collect::<Vec<_>>());
    let (found, _) = section(&Command::Stop, 96_000);
    assert!(
        found.len() <= 1,
        "at most one that was on its way: {found:?}"
    );
    assert_eq!(
        section(&Command::Buffer(Buffer::Frames64), 96_000).0,
        nothing
    );
    // The sound card is another one, and nobody had to turn it on again.
    let (found, song) = section(&Command::PlayFrom(q(0, 1)), 100_800);
    assert_eq!(found, on(begins(&song), 4).collect::<Vec<_>>());
}

/// Turn it on and off while the song plays. The devices are not made again, and what is
/// heard differs in the clicks alone.
#[test]
fn it_is_turned_on_and_off_while_the_song_plays() {
    let song = jam();
    let mut both = [true, false].map(|turns| {
        let mut player = Player::new(&song, false);
        player.act(Command::Play);
        let mut heard = player.wait(48_000);
        for is_on in [true, false] {
            if turns {
                player.act(Command::Metronome(is_on));
                assert!(player.studio.now().is_some_and(|now| !now.changing));
            }
            heard.extend(player.wait(72_000));
        }
        heard
    });
    let first = begins(&both[1]);
    let [with, without] = both.each_mut();
    let found = clicks(with, without);
    // It is on from 48,000 to 120,000.
    let beats = (0..8).map(|beat| first + beat * 24_000);
    let expected = beats.filter(|at| (48_000..120_000).contains(at));
    assert_eq!(found, expected.collect::<Vec<_>>());
}

fn files(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(folder).expect("a folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            let inside = files(&path).into_iter();
            let folder = PathBuf::from(entry.file_name());
            all.extend(inside.map(|(name, bytes)| (folder.join(name), bytes)));
        } else {
            all.insert(entry.file_name().into(), fs::read(path).expect("a file"));
        }
    }
    all
}

/// Neither the take, nor the song and its steps, nor an export, nor what is shown of the
/// sound knows that it was on.
#[test]
fn nothing_but_the_speakers_ever_gets_it() {
    check_speakers(false);
}

#[test]
fn an_audition_during_a_queued_launch_never_reaches_capture_the_meters_or_the_export() {
    check_speakers(true);
}

fn check_speakers(audition: bool) {
    let mut song = jam();
    for track in song.tracks.iter_mut() {
        track.placements[0].length = q(8, 1);
    }
    let folder = Folder::new(if audition { "audition" } else { "nothing" });
    let [with, without] = [true, false].map(|is_on| {
        let mut player = Player::new(&song, is_on && !audition);
        let held = (is_on && audition).then(|| search::held(&mut player.studio, "launch"));
        assert!(!player.studio.is_unsaved() && player.studio.undo_name().is_none());
        player.act(Command::Play);
        let (mut levels, mut traces, mut heard) = (vec![], vec![], vec![]);
        for part in 0..30 {
            if part == 3 {
                player.act(Command::Perform(Gesture::LaunchScene(0)));
            }
            if let Some((_, file)) = &held {
                if part == 4 {
                    assert!(matches!(
                        player.studio.mark(0, 0),
                        studio::Mark::Queued { .. }
                    ));
                    search::play(&mut player.studio, *file, 0);
                }
                if part == 7 {
                    player.act(Command::StopAudition);
                }
            }
            heard.extend(player.wait(4_800));
            levels.push(player.studio.take_levels());
            traces.push(format!("{:?}", player.studio.traces().of(None)));
        }
        player.act(Command::Stop);
        player.wait(48_000);
        player.act(Command::Capture);
        player.wait(48_000);
        assert_eq!(player.studio.undo_name(), Some("Capture"));
        let into = folder.0.join(if is_on { "with" } else { "without" });
        fs::create_dir(&into).expect("a folder");
        player.act(Command::SaveAs(into.join("Song.lsp")));
        player.act(Command::Export(into.clone()));
        let began = Instant::now();
        while player.studio.exporting().is_some() {
            assert!(began.elapsed() < Duration::from_secs(30), "it never ends");
            std::thread::sleep(Duration::from_millis(5));
            player.studio.look();
        }
        // Another song is open now, and it is still the same player.
        player.act(Command::Open(into.join("Song.lsp")));
        assert_eq!(player.studio.has_metronome(), is_on && !audition);
        (
            heard,
            levels,
            traces,
            player.studio.project().clone(),
            files(&into),
        )
    });
    assert!(!clicks(&with.0, &without.0).is_empty(), "it was heard");
    assert!(with.1.iter().flatten().any(|&level| is_heard(level)));
    assert_eq!(with.1, without.1, "levels");
    assert!(with.2[0] != with.2[29], "the scope moves");
    assert!(with.2 == without.2, "what is drawn");
    assert_eq!(with.3, without.3, "the song");
    let names = |files: &BTreeMap<PathBuf, Vec<u8>>| files.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(&with.4), names(&without.4));
    assert!(with.4.len() > 3, "the song, the mix and both tracks");
    for (name, bytes) in &with.4 {
        let other = &without.4[name];
        if name.ends_with("Song.lsp") {
            assert_eq!(but_ids(bytes), but_ids(other));
        } else {
            assert!(bytes == other, "every byte of {}", name.display());
        }
    }
}

/// What a song file says, but for what tells its parts from all others. Capture draws
/// those by lot.
fn but_ids(song: &[u8]) -> Vec<&str> {
    let lines = std::str::from_utf8(song).expect("a song is text").lines();
    lines
        .filter(|line| !line.trim().starts_with("\"id\": "))
        .collect()
}
