//! A new song, begun while another one is open.

mod first;

use desktop::jam;
use project::Project;
use rune::{Key, Mods};
use studio::Command;

use crate::Desk;

const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};

const UNSAVED: Option<&str> = Some("Save or undo your changes first");

impl Desk {
    /// Press the shortcut for a new song.
    fn begin_anew(&mut self) {
        self.key(Key::Command('n'), CMD);
    }

    fn current(&self) -> &Project {
        self.screen.state.studio.project()
    }

    fn first_problem(&self) -> Option<&str> {
        self.screen.state.studio.problem()
    }
}

#[test]
fn a_new_song_is_begun_from_the_menu_or_the_keyboard() {
    for from_menu in [true, false] {
        let mut desk = Desk::new();
        assert!(desk.find("Launch Drop").is_some());
        if from_menu {
            desk.click("Project");
            assert_eq!(desk.get("New").role, "menu-item");
            desk.click("New");
        } else {
            desk.begin_anew();
        }
        assert_eq!(desk.first_problem(), None);
        assert!(desk.find("New").is_none(), "the menu is closed");
        assert_eq!(desk.get("Project").description, "Untitled");
        assert!(desk.find("Launch Drop").is_none());
        assert!(desk.find("Keys play Drums").is_none());
        assert!(desk.get("Undo").disabled && desk.get("Capture").disabled);
        assert_eq!(desk.get("Tempo").value, "120 BPM");
        // From here on it is made like any other, and is as safe.
        desk.click("Edit");
        desk.click("New track");
        desk.click("New scene");
        desk.click("New clip on Track 1 in Scene 1");
        assert!(desk.find("Track 1, Clip 1").is_some());
        desk.begin_anew();
        assert_eq!(desk.first_problem(), UNSAVED);
        assert!(desk.find("Track 1, Clip 1").is_some());
    }
}

/// The names in it say what is there and nothing else, in both views.
#[test]
fn a_new_song_has_nothing_in_either_view() {
    let mut desk = Desk::with(jam(), (1_200.0, 500.0));
    desk.click("Show Arrangement");
    assert!(desk.all().iter().any(|(name, _)| name.contains("Drums")));
    desk.begin_anew();
    for view in ["Show Arrangement", "Show Launcher"] {
        desk.click(view);
        for (name, _) in desk.all() {
            for old in ["Drums", "Bass", "Drop", "Break", "Oversampling"] {
                assert!(!name.contains(old), "{name}");
            }
        }
    }
}

#[test]
fn a_new_song_from_the_menu_or_the_keyboard_keeps_the_take() {
    let mut desk = Desk::new();
    desk.click("Launch Drop");
    desk.wait(96_000);
    desk.begin_anew();
    assert_eq!(
        desk.first_problem(),
        Some("Stop and capture your take first")
    );
    assert!(desk.screen.state.studio.is_playing(), "nothing stops it");
    desk.click("Stop");
    desk.wait(9_600);
    desk.click("Project");
    desk.click("New");
    let why = "Capture your take first";
    assert_eq!(desk.first_problem(), Some(why));
    desk.screen.state.act(Command::Dismiss);
    desk.begin_anew();
    assert_eq!(desk.first_problem(), Some(why));
    assert_eq!(desk.get("Problem").description, why);
    desk.click("Capture");
    desk.wait(480);
    desk.begin_anew();
    assert_eq!(desk.first_problem(), UNSAVED);
    assert!(desk.find("Jam (unsaved)").is_some());
    desk.click("Undo");
    desk.begin_anew();
    assert_eq!(desk.first_problem(), None);
    assert_eq!(desk.get("Project").description, "Untitled");
}

#[test]
fn a_new_song_comes_once_the_last_one_has_stopped() {
    let mut desk = Desk::new();
    desk.click("Play");
    desk.wait(48_000);
    desk.begin_anew();
    assert!(desk.find("Play").is_some(), "it stops at once");
    assert_eq!(desk.current().tracks.len(), jam().tracks.len());
    desk.wait(9_600);
    assert_eq!(desk.get("Project").description, "Untitled");
    assert!(desk.current().tracks.is_empty());
    desk.letter(" ");
    desk.wait(9_600);
    assert!(desk.screen.state.studio.is_playing());
    assert_eq!(desk.first_problem(), None);
}

/// Going on with anything else keeps a name that somebody has typed.
#[test]
fn a_name_that_is_being_typed_is_not_lost_to_a_new_song() {
    let mut desk = Desk::new();
    desk.click("Edit");
    desk.click("Rename Drop");
    desk.letters("Intro");
    desk.begin_anew();
    assert_eq!(desk.first_problem(), UNSAVED);
    assert_eq!(desk.current().scenes[0].name, "Intro");
    assert!(desk.find("Rename Intro").is_some());
}

#[test]
fn what_was_open_goes_with_the_song_that_it_was_about() {
    let mut desk = Desk::with(jam(), (1_200.0, 700.0));
    desk.click("Devices of Bass");
    assert!(desk.find("Bass chain").is_some());
    desk.click("Project");
    desk.begin_anew();
    assert!(desk.find("Bass chain").is_none());
    assert!(desk.find("Project menu").is_none());
    assert_eq!(desk.get("Project").description, "Untitled");

    // The same with the notes of a clip.
    let mut desk = Desk::with(jam(), (1_200.0, 700.0));
    desk.screen.update(|window, _| window.show_notes(3, true));
    desk.screen.frame(0.1);
    assert!(desk.find("Note cursor").is_some());
    desk.begin_anew();
    assert!(desk.find("Note cursor").is_none());
    assert_eq!(desk.get("Project").description, "Untitled");
}

/// `WebAssembly` has no files to try this on.
#[cfg(not(target_family = "wasm"))]
#[test]
fn saving_a_new_song_asks_where_and_leaves_the_last_one_alone() {
    let folder = std::env::temp_dir().join(format!("window-new-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (first, second) = (folder.join("First.song"), folder.join("Second.song"));
    let mut desk = Desk::new();
    let save = Command::SaveAs(first.clone());
    desk.screen.update(|window, _| window.act(save));
    desk.screen.frame(0.1);
    assert_eq!(desk.get("Project").description, "First");
    let before = std::fs::read(&first).unwrap();

    desk.begin_anew();
    desk.click("Edit");
    desk.click("New track");
    desk.key(Key::Command('s'), CMD);
    assert!(desk.find("Untitled (unsaved)").is_some(), "it asks first");
    let answer = desk.screen.resolve_file_dialog(Some(second.clone()));
    answer.expect("it asks where");
    desk.screen.frame(0.1);
    assert_eq!(desk.get("Project").description, "Second");
    assert_eq!(desk.first_problem(), None);
    assert_eq!(std::fs::read(&first).unwrap(), before);

    desk.begin_anew();
    assert!(desk.current().tracks.is_empty());
    let open = Command::Open(second);
    desk.screen.update(|window, _| window.act(open));
    desk.screen.frame(0.1);
    assert_eq!(desk.current().tracks.len(), 1);
    assert_eq!(desk.current().tracks[0].name, "Track 1");
    assert!(!desk.get("Edit").checked);
    desk.click("Edit");
    assert!(desk.find("Rename Track 1").is_some());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_player_can_enter_and_edit_the_first_note_without_leaving_the_keyboard() {
    let mut desk = Desk::with(jam(), (1_100.0, 640.0));
    desk.begin_anew();
    assert!(desk.current().can_begin_clip());
    let button = desk.get("New clip");
    assert_eq!(button.role, "button");
    assert!(button.focused);
    assert!(button.description.contains("Bass"));
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.first_problem(), None);
    assert_eq!(desk.screen.state.studio.undo_name(), Some("New clip"));
    assert_eq!(desk.screen.state.studio.slot(0, 0), project::Slot::Clip(0));
    assert_eq!(desk.current().tracks[0].devices[0].kind, "bass");
    assert_eq!(desk.current().tracks[0].placements, []);
    assert_eq!(desk.current().clips[0].notes, []);
    assert!(!desk.screen.state.studio.is_playing());
    let roll = desk.get("Notes of Clip 1");
    assert!(roll.focused);
    assert!(roll.description.contains("Enter"));
    for _ in 0..4 {
        desk.key(Key::Right, Mods::NONE);
    }
    desk.key(Key::Up, Mods::NONE);
    desk.key(Key::Enter, Mods::NONE);
    let notes = &desk.current().clips[0].notes;
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].at.ratio(), (1, 1));
    assert_eq!(notes[0].length.ratio(), (1, 4));
    assert_eq!(notes[0].key, 61);
    desk.key(Key::Up, Mods::NONE);
    desk.key(
        Key::Right,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    let edited = &desk.current().clips[0].notes[0];
    assert_eq!(edited.key, 62);
    assert_eq!(edited.length.ratio(), (1, 2));
    for _ in 0..3 {
        desk.key(Key::Command('z'), CMD);
    }
    assert_eq!(desk.current().clips[0].notes, []);
    desk.key(Key::Command('z'), CMD);
    assert!(desk.current().can_begin_clip());
    assert!(desk.find("Notes of Clip 1").is_none());
    assert!(desk.get("Undo").disabled);
    assert!(desk.get("New clip").focused);
}

/// A copy cannot get back to a known version on disk by undoing edits.
#[cfg(not(target_family = "wasm"))]
#[track_caller]
fn ask_to_keep_the_copy(d: &mut Desk) {
    let why = "Use Save As to keep this copy.";
    for open in [true, false] {
        if open {
            d.click("Project");
            d.click("Open");
        } else {
            d.begin_anew();
        }
        assert!(d.screen.file_dialog().is_none());
        assert_eq!(d.get("Project").description, "Mist (copy)");
        assert_eq!(d.first_problem(), Some(why));
        assert_eq!(d.get("Problem").description, why);
        d.click("Problem");
        assert!(d.find(why).is_some());
        d.click("Dismiss");
    }
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn undoing_the_only_edit_after_a_refused_save_still_leaves_a_copy() {
    use std::fs;
    use studio::{Rehearsal, Studio};

    let folder = std::env::temp_dir().join(format!("stale-window-{}", project::Id::new()));
    fs::create_dir(&folder).unwrap();
    let file = folder.join("Mist.song");
    let backup = folder.join("Mist.song.bak");
    let copy = folder.join("Rain.song");
    let room = Rehearsal::default();
    let mut old = Studio::new(jam(), Box::new(room.clone()));
    old.act(Command::SaveAs(file.clone()));
    let initial = old.project().speed;
    let original = fs::read(&file).unwrap();
    old.act(Command::Tempo(timing::Quarters::whole(143)));
    project::save(&file, &Project::default()).unwrap();
    let newer = fs::read(&file).unwrap();

    let mut d = Desk::around(old, room, (1_064., 500.));
    d.key(Key::Command('s'), CMD);
    assert!(d.get("Problem").description.contains("Save As"));
    d.click("Problem");
    d.click("Dismiss");
    d.key(Key::Command('z'), CMD);
    assert!(d.get("Undo").disabled);
    assert_eq!(d.current().speed, initial);
    ask_to_keep_the_copy(&mut d);
    d.click("Project");
    d.click("Save As");
    d.screen.resolve_file_dialog(Some(copy.clone())).unwrap();
    d.screen.frame(0.1);
    assert_eq!(d.get("Project").description, "Rain");
    d.begin_anew();
    assert_eq!(d.get("Project").description, "Untitled");
    assert_eq!(project::open(&copy).unwrap().project.speed, initial);
    assert_eq!(fs::read(&file).unwrap(), newer);
    assert_eq!(fs::read(&backup).unwrap(), original);
    drop(d);
    fs::remove_dir_all(folder).unwrap();
}

/// The recovery prompt has to work in the window as well as in a studio.
#[cfg(not(target_family = "wasm"))]
#[test]
fn a_recovered_copy_asks_for_a_name_and_keeps_the_other_song_even_on_cancel() {
    use std::fs;
    use studio::{Rehearsal, Studio};

    let folder = std::env::temp_dir().join(format!("window-revision-{}", project::Id::new()));
    fs::create_dir(&folder).unwrap();
    let file = folder.join("Mist.song");
    let backup = folder.join("Mist.song.bak");
    let copy = folder.join("Morning.song");
    let vault = || project::Vault::open(&folder.join("vault")).expect("vault");
    let room = Rehearsal::default();
    let mut old = Studio::new(jam(), Box::new(room.clone()));
    old.keep_in(vault());
    old.act(Command::SaveAs(file.clone()));
    assert_eq!(old.path(), Some(file.as_path()));
    old.act(Command::Tempo(timing::Quarters::whole(143)));
    old.close();
    let original = fs::read(&file).unwrap();
    project::save(&file, &Project::default()).unwrap();
    let newer = fs::read(&file).unwrap();
    let mut resumed = Studio::new(jam(), Box::new(room.clone()));
    let lost = vault().lost().pop().unwrap();
    resumed.resume(lost, vault());
    let mut d = Desk::around(resumed, room, (1_064., 500.));
    assert_eq!(d.get("Project").description, "Mist (copy)");
    let why = "Recovered a copy. The original can't be verified. Use Save As to keep this song.";
    assert_eq!(d.get("Problem").description, why);
    d.click("Problem");
    assert!(d.find(why).is_some());
    d.click("Dismiss");
    for choice in [None, Some(copy.clone())] {
        ask_to_keep_the_copy(&mut d);
        d.key(Key::Command('s'), CMD);
        let (_, options) = d.screen.file_dialog().expect("ask for a copy");
        assert_eq!(options.file_name.as_deref(), Some("Mist (copy).song"));
        d.screen.resolve_file_dialog(choice).expect("choose");
        d.screen.frame(0.1);
        assert_eq!(fs::read(&file).unwrap(), newer);
        assert_eq!(fs::read(&backup).unwrap(), original);
    }
    assert_eq!(d.get("Project").description, "Morning");
    assert_eq!(
        project::open(&copy).unwrap().project.speed,
        timing::Quarters::whole(143)
    );
    assert!(!d.screen.state.studio.is_unsaved());
    d.screen.state.studio.close();
    drop(d);
    assert!(vault().lost().is_empty());
    fs::remove_dir_all(folder).unwrap();
}

/// A skipped record and a changed Save destination each need their own warning.
#[cfg(not(target_family = "wasm"))]
#[test]
fn a_newer_unreadable_record_is_announced_alongside_the_recovered_copy() {
    use std::{fs, time::Duration};
    use studio::{Rehearsal, Studio};

    let folder = std::env::temp_dir().join(format!("window-startup-{}", project::Id::new()));
    fs::create_dir(&folder).unwrap();
    let file = folder.join("Mist.song");
    let vault = || project::Vault::open(&folder.join("vault")).expect("vault");
    let room = Rehearsal::default();
    let mut old = Studio::new(jam(), Box::new(room.clone()));
    old.keep_in(vault());
    old.act(Command::SaveAs(file.clone()));
    old.act(Command::Tempo(timing::Quarters::whole(143)));
    old.close();
    project::save(&file, &Project::default()).unwrap();
    let newer = fs::read(&file).unwrap();
    let stamp = vault().lost()[0].written().unwrap() + Duration::from_secs(30);
    let broken = folder.join("vault/bad.kept");
    fs::write(&broken, b"{").unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&broken)
        .unwrap()
        .set_modified(stamp)
        .unwrap();

    let mut next = Studio::new(jam(), Box::new(room.clone()));
    next.resume_latest(vault());
    let mut d = Desk::around(next, room, (1_064., 500.));
    assert_eq!(d.current().speed, timing::Quarters::whole(143));
    assert_eq!(d.get("Project").description, "Mist (copy)");
    let why = "Opened earlier work. A newer recovery record can't be read and is still on disk.";
    let copy = "Recovered a copy. The original can't be verified. Use Save As to keep this song.";
    assert_eq!(d.get("Problem").description, format!("2 problems: {why}"));
    d.click("Problem");
    assert!(d.find(why).is_some());
    assert!(d.find(copy).is_some());
    d.click("Dismiss");
    d.key(Key::Command('s'), CMD);
    let (_, options) = d.screen.file_dialog().expect("Save As");
    assert_eq!(options.file_name.as_deref(), Some("Mist (copy).song"));
    d.screen.resolve_file_dialog(None).expect("cancel");
    drop(d);
    assert_eq!(fs::read(&file).unwrap(), newer);
    assert_eq!(fs::read(&broken).unwrap(), b"{");
    fs::remove_dir_all(folder).unwrap();
}
