//! Exports as they end up on disk.
//! `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

mod common;

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use common::{jam, q};
use headless::{Frame, build, export};
use project::{Edit, Project};
use studio::{Command, Rehearsal, Studio};

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("exporting-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }

    fn names(&self) -> Vec<String> {
        names(&self.0)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).expect("a folder").flatten();
    let mut names: Vec<_> = entries
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Two bars of the jam.
fn short() -> Project {
    let mut song = jam();
    for track in song.tracks.iter_mut() {
        track.placements[0].length = q(8, 1);
    }
    song
}

fn exported(song: Project, into: &Path) -> Studio {
    let mut studio = Studio::new(song, Box::new(Rehearsal::default()));
    studio.act(Command::Export(into.to_owned()));
    let began = Instant::now();
    while studio.exporting().is_some() {
        assert!(began.elapsed() < Duration::from_secs(30), "it never ends");
        std::thread::sleep(Duration::from_millis(5));
        studio.look();
    }
    studio
}

/// The sound in a file, read by what the format says and not by how we write it.
fn sound(path: &Path) -> (u32, Vec<Frame>) {
    let bytes = fs::read(path).expect("a file");
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"));
    let half = |at: usize| u16::from_le_bytes(bytes[at..at + 2].try_into().expect("2 bytes"));
    assert_eq!((&bytes[..4], &bytes[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
    assert_eq!(word(4) as usize, bytes.len() - 8);
    let (mut at, mut rate, mut sound) = (12, 0, vec![]);
    while at < bytes.len() {
        let (name, length) = (&bytes[at..at + 4], word(at + 4) as usize);
        let inside = at + 8..at + 8 + length;
        match name {
            b"fmt " => {
                let [form, channels, bits] = [half(at + 8), half(at + 10), half(at + 22)];
                assert_eq!((form, channels, bits), (3, 2, 32), "floating point, stereo");
                rate = word(at + 12);
                assert_eq!((word(at + 16), half(at + 20)), (rate * 8, 8));
            }
            b"data" => {
                let (samples, []) = bytes[inside.clone()].as_chunks() else {
                    unreachable!("whole samples");
                };
                let samples = samples.iter().map(|sample| f32::from_le_bytes(*sample));
                let samples: Vec<_> = samples.collect();
                let (frames, []) = samples.as_chunks() else {
                    unreachable!("both sides");
                };
                sound = frames.to_vec();
            }
            b"fact" => assert_eq!(length, 4),
            other => unreachable!("{other:?}"),
        }
        at = inside.end;
    }
    (rate, sound)
}

#[test]
fn an_export_holds_the_mix_and_every_track() {
    let folder = Folder::new("whole");
    let project = short();
    let studio = exported(project.clone(), &folder.0);
    assert_eq!(studio.problem(), None);
    let into = studio.exported().unwrap();
    assert_eq!(into, folder.0.join("Jam"));
    assert_eq!(names(into), ["1 Drums.wav", "2 Bass.wav", "Mix.wav"]);

    let song = project.song(48_000).unwrap();
    let rig = build(&project, 48_000).unwrap().rig;
    let expected = export(&song, rig, q(8, 1)).unwrap();
    assert!(expected.mix.len() > 192_000, "it rings out");
    assert_eq!(sound(&into.join("Mix.wav")), (48_000, expected.mix));
    for (name, stem) in ["1 Drums.wav", "2 Bass.wav"].iter().zip(expected.stems) {
        assert!(sound(&into.join(name)) == (48_000, stem), "{name}");
    }
}

#[test]
fn an_export_says_how_far_in_the_first_beat_is() {
    let folder = Folder::new("early");
    let mut project = short();
    project.tracks[0].nudge_microseconds = -10_000;
    let studio = exported(project, &folder.0);
    assert_eq!(studio.problem(), None);
    assert_eq!(
        studio.export_notice(),
        Some("Beat 1 at 10 ms (480 frames) · Exported to Jam")
    );
}

#[test]
fn a_group_is_one_stem() {
    let folder = Folder::new("groups");
    let mut song = short();
    song.apply(&Edit::Group(vec![0]));
    let studio = exported(song, &folder.0);
    let made = studio.exported().expect("it is done").to_owned();
    // The drums are the second track, and in the stem of their group.
    assert_eq!(names(&made), ["1 Group 1.wav", "3 Bass.wav", "Mix.wav"]);
}

#[test]
fn nothing_that_is_there_is_written_over() {
    let folder = Folder::new("again");
    fs::create_dir(folder.0.join("Jam")).unwrap();
    fs::write(folder.0.join("Jam/Mix.wav"), "precious").unwrap();
    let studio = exported(short(), &folder.0);
    assert_eq!(studio.exported(), Some(folder.0.join("Jam 2").as_path()));
    let kept = fs::read_to_string(folder.0.join("Jam/Mix.wav")).unwrap();
    assert_eq!(kept, "precious");
}

/// A song can come from anyone, and so can its names.
#[test]
fn names_from_a_song_lead_nowhere_else() {
    let folder = Folder::new("naming");
    let inside = folder.0.join("inside");
    fs::create_dir(&inside).unwrap();
    let mut song = short();
    song.name = "../../out".into();
    song.tracks[0].name = "a/b:c\n".into();
    song.tracks[1].name = "..".into();
    let studio = exported(song, &inside);
    assert_eq!(studio.problem(), None);
    assert_eq!(folder.names(), ["inside"]);
    assert_eq!(names(&inside), ["-..-out"]);
    let expected = ["1 a-b-c-.wav", "2 Track.wav", "Mix.wav"];
    assert_eq!(names(&inside.join("-..-out")), expected);
}

#[test]
fn an_export_that_is_stopped_leaves_nothing_behind() {
    let folder = Folder::new("stopping");
    let mut studio = Studio::new(jam(), Box::new(Rehearsal::default()));
    studio.act(Command::Export(folder.0.clone()));
    let began = Instant::now();
    while folder.names().is_empty() {
        assert!(began.elapsed() < Duration::from_secs(5), "it never began");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(studio.exporting().unwrap() < 100);
    studio.act(Command::StopExport);
    assert_eq!(studio.exporting(), None);
    while !folder.names().is_empty() {
        assert!(began.elapsed() < Duration::from_secs(10), "it goes on");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn an_export_that_cannot_be_made_says_why() {
    let folder = Folder::new("failing");
    let studio = exported(short(), &folder.0.join("missing"));
    let problem = studio.problem().unwrap();
    assert!(problem.starts_with("Nothing was exported: "), "{problem}");
    let mut empty = jam();
    empty
        .tracks
        .iter_mut()
        .for_each(|track| track.placements.clear());
    let studio = exported(empty, &folder.0);
    let nothing = "There is nothing on the Arrangement to export";
    assert_eq!(studio.problem(), Some(nothing));
    assert_eq!(folder.names(), [""; 0]);
}
