//! Enter an exact speed and check the project, not just the label.

use super::{CMD, Desk, Folder, ONE, SHIFT, lasts, with_sound};
use model::Speed;
use rune::{Key, Mods, a11y::Action};
use studio::Command;
use timing::Quarters;

fn to_speed(desk: &mut Desk) {
    desk.key(Key::Tab, Mods::NONE);
    desk.key(Key::Tab, Mods::NONE);
    assert!(desk.get("Speed").focused);
}

#[test]
fn speed_fades_and_reverse_are_one_edit_with_one_selection() {
    let (_folder, mut desk) = with_sound("speed-and-fades", 2);
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('r'), SHIFT);
    desk.letters("23");
    to_speed(&mut desk);
    let control = desk.get("Speed");
    assert_eq!(control.role, "slider");
    assert_eq!(control.value, "100%");
    assert!(control.description.contains("pitch"));
    desk.letters("3/2");
    assert_eq!(desk.get("Speed").value, "150%");
    desk.click("Reverse");
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(!desk.get("Apply sound edits").disabled);
    desk.click("Apply sound edits");
    assert!(desk.find("Sound edits").is_none());
    let after = desk.screen.state.studio.project().clone();
    let edit = &after.clips[0].sounds[0].reading;
    assert_eq!(edit.speed.ratio(), (3, 2));
    assert!(edit.backwards);
    assert_eq!(edit.fade_in, lasts(1104));
    assert_eq!(after.tracks[1].placements, before.tracks[1].placements);
    assert!(desk.get(ONE).selected);
    assert!(desk.get(ONE).description.contains("150%"));
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Command('z'), SHIFT);
    assert_eq!(desk.screen.state.studio.project(), &after);
}

#[test]
fn presets_percent_and_increment_have_the_same_exact_scale() {
    let (_folder, mut desk) = with_sound("presets", 1);
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Enter, Mods::NONE);
    desk.click("Edit sound of One");
    desk.click("Half speed");
    assert_eq!(desk.get("Speed").value, "50%");
    assert!(desk.get("Half speed").checked);
    desk.click("Double speed");
    assert_eq!(desk.get("Speed").value, "200%");
    desk.click("Original speed");
    assert_eq!(desk.get("Speed").value, "100%");
    assert!(desk.get("Apply sound edits").disabled);
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", "Speed", Action::Increment, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Speed").value, "101%");
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.click("Edit sound of One");
    to_speed(&mut desk);
    desk.letters("87.5");
    desk.key(
        Key::Right,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    assert_eq!(desk.get("Speed").value, "87.51%");
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get("Edit sound of One").focused);
    let w = &desk.screen.state.studio.project().clips[0].sounds[0].reading;
    assert_eq!(w.speed.ratio(), (8751, 10000));
    desk.click("Edit sound of One");
    desk.click("Original speed");
    desk.click("Apply sound edits");
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn impossible_speed_or_short_fades_cannot_be_committed_by_a_different_control() {
    let (_folder, mut desk) = with_sound("invalid-speed", 1);
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('r'), SHIFT);
    desk.letters("360");
    to_speed(&mut desk);
    desk.letters("1/0");
    assert!(desk.get("Apply sound edits").disabled);
    assert!(desk.get("Speed").value.contains("Invalid"));
    desk.click("Reverse");
    assert!(desk.get("Apply sound edits").disabled);
    desk.click("Double speed");
    assert!(desk.get("Apply sound edits").disabled);
    desk.click("Half speed");
    assert!(!desk.get("Apply sound edits").disabled);
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn all_cuts_keeps_mixed_speeds_until_the_control_is_touched() {
    let (_folder, mut desk) = super::edits::two_sounds("speed-mixed");
    desk.key(Key::Command('r'), SHIFT);
    desk.click("All cuts");
    desk.click("Half speed");
    desk.click("Apply sound edits");
    desk.key(Key::Command('r'), SHIFT);
    assert_eq!(desk.get("Speed").value, "Mixed");
    desk.key(Key::Tab, Mods::NONE);
    desk.letters("4");
    desk.click("Apply sound edits");
    let pitches = |desk: &Desk| {
        let song = desk.screen.state.studio.project();
        [0, 1].map(|i| song.clips[i].sounds[0].reading.speed.ratio())
    };
    assert_eq!(pitches(&desk), [(1, 2), (1, 1)]);
    desk.key(Key::Command('r'), SHIFT);
    desk.click("Double speed");
    desk.click("Apply sound edits");
    assert_eq!(pitches(&desk), [(2, 1), (2, 1)]);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(pitches(&desk), [(1, 2), (1, 1)]);
}

fn foreign_file(name: &str) -> (Folder, Desk, std::path::PathBuf) {
    let folder = Folder::new(name);
    let mut desk = Desk::for_sounds((840.0, 320.0));
    desk.click("Show Arrangement");
    let path = folder.0.join("Source.wav");
    let payload = sound::write(96_000, &vec![[0.25, -0.25]; 96_000]);
    std::fs::write(&path, payload).expect("an original");
    desk.screen.state.act(Command::AddSound {
        path: path.clone(),
        onto: project::Onto::At {
            track: 1,
            at: Quarters::ZERO,
        },
    });
    desk.read();
    desk.key(Key::Command('a'), CMD);
    desk.key(Key::Command('r'), SHIFT);
    (folder, desk, path)
}

#[test]
fn at_a_different_rate_the_preview_waits_for_the_original_and_knows_when_it_is_ready() {
    let (_folder, mut desk, _) = foreign_file("speed-source");
    let before = desk.screen.state.studio.project().clone();
    desk.click("Half speed");
    desk.read();
    assert_eq!(desk.get("Speed").value, "50%");
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(!desk.get("Apply sound edits").disabled);
    desk.click("Apply sound edits");
    let w = &desk.screen.state.studio.project().clips[0].sounds[0].reading;
    assert_eq!(Some(w.speed), Speed::new(1, 2));
}

#[test]
fn a_vanished_original_refuses_the_new_speed_but_leaves_the_playing_buffer_alone() {
    let (_folder, mut desk, path) = foreign_file("speed-gone");
    let before = desk.screen.state.studio.project().clone();
    std::fs::remove_file(path).unwrap();
    desk.click("Half speed");
    desk.read();
    assert!(desk.get("Apply sound edits").disabled);
    assert!(desk.find("Sound edits").is_some());
    let (name, error) = desk
        .all()
        .into_iter()
        .find(|(name, found)| found.role == "status" && name.contains("Cannot change speed"))
        .expect("the reason is spoken");
    assert!(name.contains("Source") && name.contains("isn't there"));
    let title = desk.get("Sound edits").bounds;
    let reverse = desk.get("Reverse").bounds;
    assert!(error.bounds[1] >= title[1] + 36.0);
    assert!(error.bounds[1] + error.bounds[3] <= reverse[1]);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.click("Original speed");
    desk.click("Reverse");
    assert!(!desk.get("Apply sound edits").disabled);
    desk.click("Apply sound edits");
    assert!(
        desk.screen.state.studio.project().clips[0].sounds[0]
            .reading
            .backwards
    );
}

#[test]
fn a_pull_changes_the_ratio_from_its_start_and_cancel_restores_every_bit() {
    let (_folder, mut desk) = with_sound("speed-pull", 1);
    desk.key(Key::Command('r'), SHIFT);
    to_speed(&mut desk);
    desk.letters("2/3");
    let [x, y, w, h] = desk.get("Speed").bounds;
    let (left, top) = (x + w * 0.25, y + h * 0.5);
    desk.screen.pointer_down(left, top);
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Speed").value, "2/3");
    desk.screen.pointer_move(left + w / 3.0, top);
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Speed").value, "7/6");
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Speed").value, "2/3");
    desk.screen.frame(1.0);
    desk.press("Speed", w / 2.0, 2);
    assert_eq!(desk.get("Speed").value, "100%");
    desk.hold(Mods::SHIFT);
    desk.pull((left, top), (w / 3.0, 0.0));
    desk.hold(Mods::NONE);
    assert_eq!(desk.get("Speed").value, "105%");
    desk.screen.frame(1.0);
    desk.press("Speed", w / 2.0, 1);
    assert_eq!(desk.get("Speed").value, "125%");
}

#[test]
fn cancelling_a_pull_restores_mixed_speeds_without_an_undo_step() {
    let (_folder, mut desk) = super::edits::two_sounds("speed-cancel");
    desk.key(Key::Command('r'), SHIFT);
    desk.click("All cuts");
    desk.click("Half speed");
    desk.click("Apply sound edits");
    desk.key(Key::Command('r'), SHIFT);
    let [x, y, w, h] = desk.get("Speed").bounds;
    desk.screen.pointer_down(x + w / 5.0, y + h / 2.0);
    desk.screen.pointer_move(x + 2.0 * w / 5.0, y + h / 2.0);
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Speed").value, "130%");
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Speed").value, "Mixed");
    assert!(desk.get("Apply sound edits").disabled);
}
