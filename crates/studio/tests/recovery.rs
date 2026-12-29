//! What is left when the program stops without warning.
//! `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

mod common;

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use common::{jam, q};
use project::{Edit, Unsaved, Vault};
use studio::{Command, Gesture, Midi, Rehearsal, Studio};
use touch::Velocity;

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("studio-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    fn vault(&self) -> Vault {
        Vault::open(&self.0).expect("a folder")
    }

    /// What someone who starts the program again would find.
    fn lost(&self) -> Option<Unsaved> {
        let lost = self.vault().lost().into_iter().next()?;
        Some(lost.read().expect("it can be read"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

fn studio(folder: &Folder) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    let mut studio = Studio::new(jam(), Box::new(room.clone()));
    studio.keep_in(folder.vault());
    (studio, room)
}

/// Read what is kept while the program still runs, once it says what it should.
fn eventually(folder: &Folder, is_right: impl Fn(&str) -> bool) {
    let began = Instant::now();
    loop {
        let files = std::fs::read_dir(&folder.0).expect("a folder").flatten();
        let mut texts = files.filter_map(|file| std::fs::read_to_string(file.path()).ok());
        if texts.any(|text| is_right(&text)) {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(5), "never kept");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn an_edit_is_kept_until_it_is_saved_or_undone() {
    let folder = Folder::new("edits");
    let (mut studio, _room) = studio(&folder);
    studio.act(Command::Tempo(q(150, 1)));
    eventually(&folder, |text| text.contains("\"speed\":\"150\""));
    studio.act(Command::Undo);
    drop(studio);
    assert_eq!(folder.lost(), None);
}

/// Nothing asks whether to save. It is all still there the next time.
#[test]
fn work_is_there_again_the_next_time() {
    let folder = Folder::new("quitting");
    let path = folder.0.join("jam.song");
    let (mut studio, _room) = studio(&folder);
    studio.act(Command::SaveAs(path.clone()));
    studio.act(Command::Tempo(q(150, 1)));
    studio.close();
    drop(studio);

    let vault = folder.vault();
    let lost = vault.lost().into_iter().next().unwrap();
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.resume(lost, vault);
    assert!(folder.lost().is_none(), "only the live copy is left");
    assert_eq!(next.project().speed, q(150, 1));
    assert_eq!(next.path(), Some(path.as_path()));
    assert!(next.is_unsaved());
    // It is kept again, in case this one stops as well.
    eventually(&folder, |text| text.contains("\"speed\":\"150\""));
    next.act(Command::Undo);
    assert_eq!(next.project().speed, q(120, 1), "as it was saved");
    assert!(!next.is_unsaved());
}

#[test]
fn a_failed_copy_leaves_the_old_recovery_file_in_place() {
    let original = Folder::new("original");
    let (mut first, _room) = studio(&original);
    first.act(Command::Tempo(q(150, 1)));
    drop(first);
    let lost = original.vault().lost().into_iter().next().unwrap();
    let destination = Folder::new("unavailable");
    let vault = destination.vault();
    std::fs::remove_dir_all(&destination.0).unwrap();

    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.resume(lost, vault);
    assert_eq!(next.project().speed, q(150, 1));
    assert!(
        next.problem()
            .unwrap()
            .starts_with("Unsaved work can't be kept: ")
    );
    drop(next);
    std::fs::create_dir_all(&destination.0).unwrap();
    assert_eq!(original.lost().unwrap().project.speed, q(150, 1));
}

#[test]
fn a_jam_survives_while_it_is_still_being_played() {
    let folder = Folder::new("jamming");
    let (mut studio, room) = studio(&folder);
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    // Nobody has to look at the window for this.
    room.wait(200_000);
    eventually(&folder, |text| text.contains("\"take\":{"));
    // It goes on being kept: this is played in the fourth bar.
    studio.act(Command::Perform(Gesture::StopAll));
    room.wait(400_000);
    let stopped = |text: &str| {
        let kept: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        kept["take"]["tracks"][1]["placements"][0]["length"] == "12"
    };
    eventually(&folder, stopped);
    studio.look();
    studio.close();
    drop(studio);

    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(folder.lost().unwrap()).expect("fresh studio");
    assert!(next.can_capture());
    assert!(next.is_unsaved(), "it never was saved");
    assert_eq!(next.undo_name(), None, "and there is nothing to go back to");
    let before = next.project().clone();
    next.act(Command::Capture);
    let bass = &next.project().tracks[1].placements;
    assert_eq!((bass[0].clip, bass[0].at), (3, q(0, 1)));
    next.act(Command::Undo);
    assert_eq!(next.project(), &before);
}

#[test]
fn a_recording_survives_a_new_clip_and_a_restart_before_capture() {
    let folder = Folder::new("played");
    let (mut studio, room) = studio(&folder);
    studio.act(Command::PlayOn(Some(1)));
    studio.act(Command::Play);
    room.wait(24_000);
    studio.controller().say(Midi::NoteOn {
        channel: 0,
        key: 57,
        velocity: Velocity::USUAL,
    });
    room.wait(24_000);
    studio.act(Command::Stop);
    room.wait(9_600);
    studio.look();
    assert!(studio.can_capture());
    studio.act(Command::Edit(Edit::NewClip { track: 0, row: 1 }));
    assert_eq!(studio.project().clips.len(), 5);
    drop(studio);

    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(folder.lost().unwrap()).expect("fresh studio");
    next.act(Command::Capture);
    let project = next.project();
    assert_eq!(project.clips[4].notes, []);
    assert_eq!(project.tracks[1].placements[0].clip, 5);
    assert!(project.clips[5].notes.iter().any(|note| note.key == 57));
    next.act(Command::Undo);
    assert_eq!(next.project().clips.len(), 5);
}

#[test]
fn opening_another_song_waits_for_capture_then_save_or_undo() {
    for save in [false, true] {
        let folder = Folder::new(if save { "save-take" } else { "undo-take" });
        let (mut studio, room) = studio(&folder);
        let path = folder.0.join("first.song");
        let other = folder.0.join("other.song");
        studio.act(Command::SaveAs(path.clone()));
        project::save(&other, &jam()).unwrap();
        studio.act(Command::Perform(Gesture::LaunchScene(0)));
        room.wait(96_000);
        studio.look();
        studio.act(Command::Open(other.clone()));
        assert_eq!(studio.path(), Some(path.as_path()));
        assert!(studio.is_playing());
        assert!(studio.can_capture());
        studio.act(Command::Stop);
        // Open can arrive before the performance has been handed back.
        if save {
            studio.act(Command::Open(other.clone()));
        }
        room.wait(9_600);
        studio.look();
        if !save {
            studio.act(Command::Open(other.clone()));
        }
        assert_eq!(studio.problem(), Some("Capture your take first"));
        assert_eq!(studio.path(), Some(path.as_path()));
        assert!(studio.can_capture());
        assert!(studio.settle());
        studio.act(Command::Capture);
        assert_eq!(studio.undo_name(), Some("Capture"));
        studio.act(Command::Open(other.clone()));
        assert_eq!(studio.problem(), Some("Save or undo your changes first"));
        assert_eq!(studio.path(), Some(path.as_path()));
        studio.act(if save { Command::Save } else { Command::Undo });
        studio.act(Command::Open(other.clone()));
        assert_eq!(studio.path(), Some(other.as_path()));
        assert_eq!(studio.problem(), None);
        let original = project::open(&path).unwrap().project;
        let first = original.tracks[1].placements[0].clip;
        assert_eq!(first, if save { 3 } else { 1 });
    }
}

#[test]
fn a_blocked_open_keeps_the_first_songs_take_after_restart() {
    let folder = Folder::new("blocked-open");
    let path = folder.0.join("first.song");
    let other = folder.0.join("other.song");
    let (mut first, room) = studio(&folder);
    first.act(Command::SaveAs(path.clone()));
    project::save(&other, &jam()).unwrap();
    first.act(Command::Perform(Gesture::LaunchScene(0)));
    room.wait(96_000);
    first.act(Command::Stop);
    room.wait(9_600);
    first.look();
    assert!(first.settle());
    first.act(Command::Open(other));
    first.close();
    drop(first);

    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(folder.lost().expect("the take survived Open"))
        .expect("fresh studio");
    assert_eq!(next.path(), Some(path.as_path()));
    assert!(next.can_capture());
    next.act(Command::Capture);
    assert_eq!(next.project().tracks[1].placements[0].clip, 3);
    assert_eq!(next.undo_name(), Some("Capture"));
}

#[test]
fn an_untouched_song_can_still_be_opened_over_playback() {
    let folder = Folder::new("open-playing");
    let (mut studio, room) = studio(&folder);
    let other = folder.0.join("other.song");
    project::save(&other, &jam()).unwrap();
    studio.act(Command::Play);
    room.wait(48_000);
    studio.act(Command::Open(other.clone()));
    room.wait(9_600);
    studio.look();
    assert_eq!(studio.path(), Some(other.as_path()));
    assert_eq!(studio.problem(), None);
}

#[test]
fn a_capture_leaves_nothing_else_to_keep() {
    let folder = Folder::new("capturing");
    let (mut studio, room) = studio(&folder);
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    room.wait(96_000);
    studio.act(Command::Stop);
    room.wait(9_600);
    studio.look();
    studio.act(Command::Capture);
    studio.act(Command::SaveAs(folder.0.join("jam.song")));
    drop(studio);
    assert_eq!(folder.lost(), None);
}

#[test]
fn it_can_be_waited_for() {
    let folder = Folder::new("settling");
    let (mut studio, _room) = studio(&folder);
    studio.act(Command::Tempo(q(150, 1)));
    studio.settle();
    let kept = || {
        let files = std::fs::read_dir(&folder.0).unwrap().flatten();
        let mut texts = files.filter_map(|file| std::fs::read_to_string(file.path()).ok());
        texts.any(|text| text.contains("\"speed\":\"150\""))
    };
    assert!(kept());
}

/// Someone who thinks their work is safe has to know when it isn't.
#[test]
fn work_that_cannot_be_kept_is_a_problem() {
    let folder = Folder::new("failing");
    let (mut studio, _room) = studio(&folder);
    studio.settle();
    assert_eq!(studio.problem(), None);
    std::fs::remove_dir_all(&folder.0).unwrap();
    studio.act(Command::Tempo(q(150, 1)));
    studio.settle();
    studio.look();
    let problem = studio.problem().unwrap();
    assert!(
        problem.starts_with("Unsaved work can't be kept: "),
        "{problem}"
    );
    std::fs::create_dir_all(&folder.0).unwrap();
}

/// A four-beat overdub of a 256th-note loop would repeat its project
/// fields 256 times. Keep both the live take and the last durable song.
#[test]
fn a_take_that_would_expand_too_far_cannot_replace_the_recovery_file() {
    let folder = Folder::new("bounded-fields");
    let room = Rehearsal::default();
    let mut project = jam();
    let clip = &mut project.clips[1];
    clip.length = q(1, 64);
    clip.notes.truncate(1);
    clip.notes[0].length = q(1, 128);
    let mut map = serde_json::Map::new();
    map.insert("unknown".into(), serde_json::json!(vec![1; 1025]));
    clip.notes[0]
        .extra
        .get_or_insert_with(Default::default)
        .unknown = map;
    let mut studio = Studio::new(project, Box::new(room.clone()));
    studio.keep_in(folder.vault());
    studio.act(Command::Tempo(q(121, 1)));
    assert!(studio.settle());
    let original = studio.project().clone();
    let step = studio.undo_step();
    studio.act(Command::PlayOn(Some(1)));
    studio.act(Command::Play);
    room.wait(24_000);
    studio.controller().say(Midi::NoteOn {
        channel: 0,
        key: 57,
        velocity: Velocity::USUAL,
    });
    room.wait(24_000);
    studio.act(Command::Stop);
    room.wait(9_600);
    studio.look();
    assert!(studio.can_capture());
    studio.act(Command::Capture);
    assert!(studio.can_capture());
    assert_eq!(studio.undo_step(), step);
    assert_eq!(studio.project(), &original);
    assert!(!studio.settle(), "the old copy should still be there");
    studio.look();
    assert!(
        studio.problem().is_some_and(|s| s.contains("extra fields")),
        "{:?}",
        studio.problem()
    );
    drop(studio);
    let left = folder.lost().unwrap();
    assert_eq!(left.project, original);
    assert!(left.take.is_none());
}

#[test]
fn the_pending_performance_protects_a_later_edit_through_a_restart_and_one_more_edit() {
    let folder = Folder::new("pending-after-stop");
    let (mut first, room) = studio(&folder);
    first.act(Command::Perform(Gesture::LaunchSlot { track: 0, row: 0 }));
    room.wait(96_000);
    first.act(Command::Stop);
    room.wait(25_600);
    first.look();
    assert!(first.can_capture());
    let place = |at| Edit::Place {
        remove: vec![],
        add: vec![(
            1,
            project::Placement {
                clip: 3,
                at: q(at, 1),
                length: q(4, 1),
                ..project::Placement::default()
            },
        )],
    };
    first.act(Command::Edit(place(260)));
    first.close();
    drop(first);
    let lost = folder.lost().expect("a current checkpoint");
    assert_eq!(lost.project.tracks[1].placements.len(), 2);
    let take = lost.take.as_ref().expect("a pending take");
    assert_eq!(take.tracks[1].placements.len(), 2);
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(lost).expect("fresh studio");
    next.act(Command::Edit(place(264)));
    next.act(Command::Capture);
    assert_eq!(next.problem(), None);
    assert_eq!(next.project().tracks[0].placements[0].clip, 2);
    assert_eq!(next.project().tracks[1].placements.len(), 3);
}

#[test]
fn a_pending_take_and_an_overlapping_edit_can_both_be_recovered() {
    let folder = Folder::new("pending-conflict");
    let (mut first, room) = studio(&folder);
    first.act(Command::Perform(Gesture::LaunchSlot { track: 0, row: 0 }));
    room.wait(96_000);
    first.act(Command::Stop);
    room.wait(25_600);
    first.look();
    assert!(first.can_capture());
    let place = |at| Edit::Place {
        remove: vec![],
        add: vec![(
            0,
            project::Placement {
                clip: 3,
                at: q(at, 1),
                length: q(4, 1),
                ..project::Placement::default()
            },
        )],
    };
    first.act(Command::Edit(place(260)));
    first.act(Command::Edit(place(0)));
    assert_eq!(first.project().tracks[0].placements[0].clip, 3);
    assert!(first.settle(), "{:?}", first.problem());
    first.close();
    drop(first);
    let lost = folder.lost().expect("a complete checkpoint");
    assert_eq!(lost.project.tracks[0].placements[0].clip, 3);
    assert_eq!(lost.take.as_ref().unwrap().tracks[0].placements[0].clip, 2);
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(lost).expect("fresh studio");
    next.act(Command::Capture);
    assert!(next.problem().is_some_and(|p| p.contains("Undo")));
    assert_eq!(next.project().tracks[0].placements[0].clip, 3);
    next.act(Command::Undo);
    assert_eq!(next.project().tracks[0].placements[0].clip, 0);
    next.act(Command::Capture);
    assert_eq!(next.problem(), None);
    assert_eq!(next.project().tracks[0].placements[0].clip, 2);
    assert_eq!(
        next.project().tracks[0].placements.last().unwrap().at,
        q(260, 1)
    );
    assert!(!next.can_capture());
}

#[path = "recovery/removed.rs"]
mod removed;

#[path = "recovery/long.rs"]
mod long;

#[path = "recovery/late.rs"]
mod late;

#[test]
fn a_stopped_take_keeps_the_draws_through_an_edit_and_a_restart() {
    let folder = Folder::new("chance");
    let room = Rehearsal::default();
    let mut project = jam();
    project.tracks[0].placements[0].id = project::Id::numbered(42);
    let source = &mut project.clips[0];
    source.notes.truncate(1);
    source.notes[0].at = q(1, 1);
    source.notes[0].number = 17;
    source.notes[0].chance = 400;
    let mut studio = Studio::new(project, Box::new(room.clone()));
    studio.keep_in(folder.vault());
    studio.act(Command::Perform(Gesture::LaunchScene(1)));
    room.wait(3 * 96_000);
    studio.look();
    studio.act(Command::Stop);
    room.wait(24_000);
    studio.look();
    assert!(studio.can_capture());
    let clip = &studio.project().clips[0];
    let hit = project::Hit {
        clip: clip.id,
        note: clip.notes[0].clone(),
    };
    let edit = studio
        .project()
        .chord(&[hit], project::Chord::Chance(0))
        .unwrap();
    studio.act(Command::Edit(edit));
    assert_eq!(studio.project().clips[0].notes[0].chance, 0);
    assert!(studio.settle());
    studio.close();
    drop(studio);

    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(folder.lost().unwrap()).expect("fresh studio");
    assert!(next.can_capture());
    let before = next.project().clone();
    next.act(Command::Capture);
    assert_eq!(next.problem(), None);
    assert_eq!(next.undo_name(), Some("Capture"));
    let after = next.project();
    let on = |bar: i64| {
        let at = q(4 * bar + 1, 1);
        after.tracks[0]
            .placements
            .iter()
            .find(|p| p.at <= at && p.at.plus(p.length).unwrap() > at)
            .and_then(|p| after.clips[p.clip as usize].notes.first())
            .map(|note| note.chance)
    };
    // Draws 368, 455, 14. The unseen fourth bar remains linked to the edit.
    assert_eq!(
        [on(0), on(1), on(2), on(3)],
        [Some(1000), None, Some(1000), Some(0)]
    );
    next.act(Command::Undo);
    assert_eq!(next.project(), &before);
    assert_eq!(next.project().clips[0].notes[0].chance, 0);
}

#[test]
fn a_missing_or_bad_revision_cannot_turn_an_old_record_into_permission_to_overwrite() {
    use std::fs;

    let folder = Folder::new("unverified-version");
    let (mut s, _) = studio(&folder);
    let path = folder.0.join("Dusk.song");
    s.act(Command::SaveAs(path.clone()));
    s.act(Command::Tempo(q(129, 1)));
    s.close();
    let before = fs::read(&path).unwrap();
    let mut entries = fs::read_dir(&folder.0).unwrap().flatten();
    let record = entries
        .find(|entry| entry.path().extension().is_some_and(|e| e == "kept"))
        .unwrap()
        .path();
    let envelope = fs::read_to_string(&record).unwrap();
    let field = format!("\"revision\":\"{}\",", sound::hash(&before));
    assert!(envelope.contains(&field), "the bytes of the saved song");
    for instead in ["", "\"revision\":123,", "\"revision\":\"bad\","] {
        fs::write(&record, envelope.replace(&field, instead)).unwrap();
        let incoming = folder.lost().unwrap();
        assert!(incoming.revision.is_none());
        let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
        next.recover(incoming).unwrap();
        assert_eq!(next.name(), "Dusk (copy)");
        assert_eq!(next.path(), None);
        assert!(next.is_unsaved());
        assert!(next.problems().any(|p| p.contains("Save As")));
        next.act(Command::Save);
        assert_eq!(fs::read(&path).unwrap(), before);
        next.act(Command::Undo);
        assert_eq!(next.project().speed, q(129, 1));
        let invalid = folder.0.join("missing").join("Elsewhere.song");
        next.act(Command::SaveAs(invalid));
        assert!(next.is_unsaved());
        assert_eq!(next.path(), None);
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

#[test]
fn a_failed_save_as_still_allows_an_unchanged_original_to_be_saved() {
    let folder = Folder::new("retry-save-as");
    let (mut s, _) = studio(&folder);
    let path = folder.0.join("Unchanged.song");
    s.act(Command::SaveAs(path.clone()));
    s.act(Command::Tempo(q(123, 1)));
    s.act(Command::SaveAs(
        folder.0.join("missing").join("elsewhere.song"),
    ));
    assert_eq!(s.path(), Some(&*path));
    assert!(s.is_unsaved());
    s.act(Command::Save);
    assert_eq!(s.problem(), None);
    assert!(!s.is_unsaved());
    assert_eq!(project::open(&path).unwrap().project.speed, q(123, 1));
}
