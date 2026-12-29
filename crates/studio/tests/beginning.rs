//! Beginning a song with nothing in it, while another one is open.
//! `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

mod common;

use std::{
    fs,
    path::{Path, PathBuf},
};

use common::{jam, q};
use project::{Chain, Edit, Unsaved, Vault};
use studio::{Command, Gesture, Rehearsal, Studio, Understudies};

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("beginning-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn vault(&self) -> Vault {
        Vault::open(&self.at("vault")).expect("a folder")
    }

    /// What someone who starts the program again would find.
    fn lost(&self) -> Option<Unsaved> {
        let lost = self.vault().lost().into_iter().next()?;
        Some(lost.read().expect("it can be read"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

fn studio() -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    (Studio::new(jam(), Box::new(room.clone())), room)
}

/// It is called nothing, has nothing in it, and there is nothing to save or undo.
#[track_caller]
fn is_new(studio: &Studio) {
    let song = studio.project();
    let parts = [
        song.tracks.len(),
        song.scenes.len(),
        song.clips.len(),
        song.sounds.len(),
        song.controls.len(),
        song.mappings.len(),
        song.master.devices.len(),
    ];
    assert_eq!(parts, [0; 7]);
    assert_eq!((song.speed, song.tempos.len()), (q(120, 1), 0));
    assert_eq!((song.meters.len(), song.region.on), (0, false));
    assert_eq!((studio.path(), studio.name()), (None, "Untitled".into()));
    assert_eq!((studio.undo_name(), studio.redo_name()), (None, None));
    assert!(!studio.is_unsaved() && !studio.can_capture());
    assert_eq!(studio.position(), q(0, 1));
}

/// How many tracks and scenes a song has on disk.
fn sizes(path: &Path) -> (usize, usize) {
    let song = project::open(path).expect("a song").project;
    (song.tracks.len(), song.scenes.len())
}

#[test]
fn a_new_song_is_made_and_saved_beside_the_last_one() {
    let folder = Folder::new("saved");
    let (first, second) = (folder.at("First.song"), folder.at("Second.song"));
    let (mut studio, room) = studio();
    studio.act(Command::SaveAs(first.clone()));
    let before = fs::read(&first).unwrap();
    studio.act(Command::StartAt(q(8, 1)));
    studio.act(Command::PlayOn(Some(1)));
    studio.act(Command::New);
    is_new(&studio);
    assert_eq!((studio.problem(), studio.plays_on()), (None, None));

    // It has no place yet, least of all that of the last one.
    studio.act(Command::Edit(Edit::AddTrack));
    studio.act(Command::Save);
    assert!(studio.is_unsaved() && studio.path().is_none());
    assert_eq!(fs::read(&first).unwrap(), before);
    studio.act(Command::Edit(Edit::AddScene));
    studio.act(Command::SaveAs(second.clone()));
    assert_eq!((studio.problem(), studio.is_unsaved()), (None, false));
    assert_eq!((sizes(&first), sizes(&second)), ((2, 2), (1, 1)));

    studio.act(Command::New);
    is_new(&studio);
    studio.act(Command::Open(second));
    let song = studio.project();
    assert_eq!((song.tracks.len(), song.scenes.len()), (1, 1));
    studio.act(Command::Play);
    room.wait(9_600);
    studio.look();
    assert!(studio.is_playing());
}

#[test]
fn a_new_song_waits_for_capture_then_save_or_undo() {
    for save in [false, true] {
        let folder = Folder::new(if save { "save-take" } else { "undo-take" });
        let path = folder.at("First.song");
        let (mut studio, room) = studio();
        studio.keep_in(folder.vault());
        studio.act(Command::SaveAs(path.clone()));
        studio.act(Command::Perform(Gesture::LaunchScene(0)));
        room.wait(96_000);
        studio.look();
        studio.act(Command::New);
        assert_eq!(studio.problem(), Some("Stop and capture your take first"));
        assert!(studio.is_playing() && studio.can_capture());
        studio.act(Command::Stop);
        // It can arrive before the performance has been handed back.
        if save {
            studio.act(Command::New);
        }
        room.wait(9_600);
        studio.look();
        if !save {
            studio.act(Command::New);
        }
        assert_eq!(studio.problem(), Some("Capture your take first"));
        assert_eq!(studio.path(), Some(&*path));
        assert!(studio.can_capture());
        assert!(studio.settle(), "it is still kept");
        studio.act(Command::Capture);
        assert_eq!(studio.undo_name(), Some("Capture"));
        studio.act(Command::New);
        assert_eq!(studio.problem(), Some("Save or undo your changes first"));
        assert_eq!(studio.undo_name(), Some("Capture"));
        studio.act(if save { Command::Save } else { Command::Undo });
        assert_eq!(studio.problem(), None, "that has been done");
        studio.act(Command::New);
        is_new(&studio);
        assert_eq!(studio.problem(), None);
        let kept = project::open(&path).unwrap().project;
        let first = kept.tracks[1].placements[0].clip;
        assert_eq!(first, if save { 3 } else { 1 });
    }
}

#[test]
fn a_new_song_waits_for_the_last_one_to_stop() {
    let (mut studio, room) = studio();
    studio.act(Command::Play);
    room.wait(48_000);
    studio.look();
    studio.act(Command::New);
    assert!(!studio.is_playing());
    assert_eq!(studio.project().tracks.len(), 2, "it still fades out");
    room.wait(9_600);
    studio.look();
    is_new(&studio);
    assert_eq!(studio.problem(), None);
    // Somebody who plays on meanwhile stays.
    let (mut studio, room) = self::studio();
    studio.act(Command::Play);
    room.wait(48_000);
    studio.act(Command::New);
    studio.act(Command::Play);
    room.wait(9_600);
    studio.look();
    assert!(studio.is_playing());
    assert_eq!(studio.project().tracks.len(), 2);
}

/// Whoever starts the program again finds the new song, and nothing of the last one.
#[test]
fn what_was_kept_of_the_last_song_does_not_come_back_in_a_new_one() {
    let folder = Folder::new("kept");
    let path = folder.at("First.song");
    let (mut studio, room) = studio();
    studio.keep_in(folder.vault());
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    room.wait(96_000);
    studio.act(Command::Stop);
    room.wait(9_600);
    studio.look();
    studio.act(Command::Capture);
    assert!(
        studio.settle(),
        "the last one is kept while it is not saved"
    );
    studio.act(Command::SaveAs(path));
    studio.act(Command::New);
    assert!(!studio.settle(), "there is nothing to keep");
    studio.act(Command::Edit(Edit::AddTrack));
    assert!(studio.settle());
    studio.close();
    drop(studio);

    let lost = folder.lost().expect("the track is not saved");
    assert_eq!((&lost.path, lost.project.tracks.len()), (&None, 1));
    assert!(lost.take.is_none() && lost.before.is_none());
    assert!(lost.sounds.is_empty() && lost.tapes.is_empty());
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(lost).expect("fresh studio");
    assert_eq!((next.path(), next.name()), (None, "Untitled".into()));
    assert_eq!(next.project().tracks.len(), 1);
    assert!(next.is_unsaved() && !next.can_capture());
}

#[test]
fn a_new_song_has_none_of_the_plugins_and_inputs_of_the_last_one() {
    let room = Rehearsal::default();
    let rack = Understudies::of(&[("Echo", false)], &[]);
    let mut song = jam();
    let echo = Studio::new(jam(), Box::new(room.clone())).with(Box::new(rack.clone()));
    let device = echo.plugins()[0].device();
    drop(echo);
    let (at, control) = (0, None);
    let change = Chain::Add {
        at,
        device,
        control,
    };
    song.apply(&Edit::Chain { track: 0, change });
    let mut studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack));
    let choice = studio.choices().into_iter().next();
    studio.act(Command::Listen { track: 1, choice });
    studio.look();
    assert!(studio.has_plugins() && studio.is_listening());
    assert_eq!(room.open_inputs(), 1);

    studio.act(Command::New);
    studio.look();
    is_new(&studio);
    assert!(!studio.has_plugins() && !studio.is_listening());
    assert_eq!(room.open_inputs(), 0);
    studio.act(Command::Edit(Edit::AddTrack));
    studio.act(Command::Edit(Edit::AddTrack));
    assert!(studio.listens_to(1).is_none());
}
