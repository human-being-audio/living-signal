//! The window, including Rune's folder picker and accessibility actions.
use std::{
    fs,
    time::{Duration, Instant},
};

use project::Project;
use rune::{
    Key, Mods,
    a11y::{Action, ActionData},
};
use studio::Studio;

use super::{CMD, Desk, Folder};

pub(super) fn until(desk: &mut Desk, ready: impl Fn(&Studio) -> bool) {
    let now = Instant::now();
    loop {
        desk.screen.frame(0.04);
        if ready(&desk.screen.state.studio) {
            break;
        }
        assert!(
            now.elapsed() < Duration::from_secs(20),
            "the worker did not answer"
        );
        std::thread::yield_now();
    }
    desk.screen.frame(0.02);
}

pub(super) fn choose(desk: &mut Desk, name: &str) -> Folder {
    let folder = Folder::new(name);
    for part in ["Blue", "Green"] {
        fs::create_dir_all(folder.0.join(part)).expect("test folder");
        for file in ["Kick", "Snare", "Hat", "Shaker", "Rim"] {
            folder.sound(&format!("{part}/{file}.wav"), 4);
        }
    }
    desk.click("Choose folder");
    desk.screen
        .resolve_file_dialog(Some(folder.0.clone()))
        .expect("choosing a folder");
    until(desk, |s| s.found().is_some());
    assert_eq!(desk.screen.state.studio.audition_problem(), None);
    folder
}

fn prepared(desk: &mut Desk) {
    until(desk, |s| !matches!(s.auditioning(), Some((_, None))));
    assert_eq!(desk.screen.state.studio.audition_problem(), None);
    assert!(desk.screen.state.studio.auditioned().is_some());
    assert!(!desk.get("Stop audition").disabled);
}

#[test]
fn search_stays_quiet_until_return_and_escape_leaves_the_song_alone() {
    let mut desk = Desk::for_sounds((840.0, 320.0));
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('f'), CMD);
    assert_eq!(desk.get("Find sounds").role, "dialog");
    assert!(desk.get("Choose folder").focused);
    let _folder = choose(&mut desk, "find-keys");
    assert!(desk.get("Search sounds").focused);
    desk.letters("KicK  wav");
    assert!(
        !desk.screen.state.studio.is_playing(),
        "spaces belong to Search"
    );
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get("1 · Blue/Kick.wav").focused);
    desk.key(Key::Down, Mods::NONE);
    assert!(desk.get("2 · Green/Kick.wav").focused);
    assert_eq!(desk.screen.state.studio.auditioning(), None);
    desk.wait(480);
    assert_eq!(desk.room.heard(), [[0.0; 2]; 480]);
    desk.key(Key::Enter, Mods::NONE);
    prepared(&mut desk);
    desk.wait(480);
    assert_eq!(desk.room.heard(), [[0.125, -0.125]; 480]);
    assert!(desk.get("Audition start").bounds[3] > 20.0);
    desk.key(Key::Up, Mods::NONE);
    assert!(desk.get("1 · Blue/Kick.wav").checked);
    assert_eq!(desk.screen.state.studio.auditioning(), None);
    desk.key(Key::Enter, Mods::NONE);
    prepared(&mut desk);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.find("Close Find sounds").is_none());
    assert_eq!(desk.screen.state.studio.auditioning(), None);
    assert_eq!(*desk.screen.state.studio.project(), before);
    assert_eq!(desk.screen.state.studio.undo_name(), None);
}

#[test]
fn a_reader_can_seek_and_add_the_whole_file_to_an_empty_song() {
    let mut desk = Desk::with(Project::default(), (1_180.0, 630.0));
    desk.click("Project");
    desk.click("Find sounds");
    let _folder = choose(&mut desk, "find-reader");
    desk.click("2 · Blue/Kick.wav");
    assert!(
        desk.screen
            .accessibility_action_by_role("button", "Audition", Action::Click, None)
            .unwrap()
    );
    prepared(&mut desk);
    assert_eq!(desk.get("Audition start").value, "0.000 s");
    assert!(
        desk.screen
            .accessibility_action_by_role(
                "slider",
                "Audition start",
                Action::SetValue,
                Some(ActionData::NumericValue(500.0))
            )
            .unwrap()
    );
    desk.screen.frame(0.02);
    assert_eq!(desk.get("Audition start").value, "1.000 s");
    assert_eq!(desk.screen.state.studio.auditioning(), None);
    desk.click("Audition");
    desk.wait(480);
    prepared(&mut desk);
    assert_eq!(desk.screen.state.studio.auditioned().unwrap().start, 48_000);
    assert!(
        desk.screen
            .accessibility_action_by_role(
                "button",
                "Add to new track at 1.1.1",
                Action::Click,
                None
            )
            .unwrap()
    );
    desk.read();
    assert!(desk.find("Find sounds").is_none());
    assert_eq!(desk.screen.state.studio.auditioning(), None);
    let song = desk.screen.state.studio.project();
    assert_eq!(song.tracks[0].name, "Kick");
    assert_eq!(song.sounds[0].frames, 96_000);
    assert_eq!(song.tracks[0].placements.len(), 1);
    assert!(desk.find("Mute Kick").is_some());
    assert!(
        desk.all()
            .iter()
            .any(|(name, item)| name.contains("Kick") && item.selected && item.focused),
        "reached the new clip"
    );
    desk.key(Key::Command('z'), CMD);
    assert!(desk.screen.state.studio.project().tracks.is_empty());
    assert!(desk.screen.state.studio.project().sounds.is_empty());
}

#[test]
fn compact_pages_and_pointer_actions_leave_space_for_play_and_stop() {
    let mut desk = Desk::for_sounds((840.0, 320.0));
    desk.key(Key::Command('f'), CMD);
    let _folder = choose(&mut desk, "find-compact");
    desk.click("Next sounds");
    assert!(desk.get("6 · Green/Hat.wav").checked);
    desk.click("Previous sounds");
    desk.click("2 · Blue/Kick.wav");
    desk.click("Audition");
    prepared(&mut desk);
    desk.click("Audition start");
    assert_eq!(desk.get("Audition start").value, "1.000 s");
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get("Audition start").value, "1.020 s");
    desk.letter(" ");
    assert!(desk.screen.state.studio.is_playing());
    desk.letter(" ");
    assert!(!desk.screen.state.studio.is_playing());
    for label in [
        "Add to new track at 1.1.1",
        "Next sounds",
        "Audition",
        "Choose folder",
    ] {
        let [x, y, w, h] = desk.get(label).bounds;
        assert!(
            x >= 0.0 && y >= 0.0 && x + w <= 840.0 && y + h <= 320.0 && h >= 20.0,
            "{label}: {x} {y} {w} {h}"
        );
    }
}

#[test]
fn add_reveals_the_sixty_fifth_track_and_keeps_its_selection_through_redo() {
    let mut desk = Desk::with(desktop::crowd(), (1000.0, 400.0));
    desk.key(Key::Command('f'), CMD);
    let _folder = choose(&mut desk, "find-65");
    desk.click("2 · Blue/Kick.wav");
    desk.click("Add to new track at 1.1.1");
    desk.read();
    desk.screen.frame(0.1);
    let all = desk.all();
    let (name, item) = all
        .iter()
        .find(|(name, item)| name.contains("Kick") && item.selected)
        .expect("the new clip");
    let [_, y, _, height] = item.bounds;
    assert!(
        item.focused && y >= 0.0 && y + height <= 400.0,
        "{name} at {y}"
    );
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project().tracks.len(), 64);
    desk.key(Key::Command('z'), super::SHIFT);
    assert_eq!(desk.screen.state.studio.project().tracks.len(), 65);
    assert!(desk.get(name).selected);
}

#[test]
fn changing_a_choice_after_a_damaged_file_clears_its_problem() {
    let mut desk = Desk::for_sounds((960.0, 480.0));
    desk.key(Key::Command('f'), CMD);
    let folder = choose(&mut desk, "find-wrong");
    fs::write(folder.0.join("Blue/Hat.wav"), b"damaged").unwrap();
    desk.click("Audition");
    until(&mut desk, |s| !s.browsing());
    assert!(desk.screen.state.studio.audition_problem().is_some());
    desk.click("2 · Blue/Kick.wav");
    assert_eq!(desk.screen.state.studio.audition_problem(), None);
    desk.click("Audition");
    prepared(&mut desk);
    desk.wait(480);
    let before = desk.screen.stats.commits;
    for _ in 0..5 {
        desk.wait(480);
    }
    assert_eq!(desk.screen.stats.commits, before, "only the playhead moves");
    desk.click("Search sounds");
    desk.letters("absent");
    assert!(desk.find("No matches").is_some());
    assert_eq!(desk.screen.state.studio.auditioning(), None);
}
