//! The editor has the keys. A browser left open in this window does not.

use super::{Desk, Key, Mods, Understudies, plugged};
use studio::Press;

const SEARCH: &str = "Search devices";
const RESULT: &str = "Kick, Built-in, Instrument";

fn opened() -> (Desk, Understudies) {
    let (mut desk, rack) = plugged();
    desk.click("Devices of Bass");
    desk.click("New device");
    desk.click("Silk, Tests");
    desk.click("Open Silk 7");
    assert_eq!(rack.shown(), ["Bass, Silk"]);
    (desk, rack)
}

fn chord(rack: &Understudies, text: &str, command: bool, shift: bool) {
    rack.press_with(Press {
        text: text.into(),
        command,
        shift,
    });
}

#[test]
fn an_editors_space_reaches_the_song_once_while_search_keeps_its_own_spaces() {
    let (mut d, rack) = opened();
    d.click("Device browser");
    d.letters("l 1");
    d.wait(480);
    assert_eq!(d.get(SEARCH).value, "l 1");
    assert!(!d.screen.state.studio.is_playing());
    assert!(!d.get("Loop").checked);
    let song = d.screen.state.studio.project().clone();
    for playing in [true, false] {
        rack.press(" ");
        d.wait(480);
        d.wait(480);
        assert_eq!(d.screen.state.studio.is_playing(), playing);
        assert!(d.get(SEARCH).focused);
        assert_eq!(d.get(SEARCH).value, "l 1");
        assert_eq!(d.screen.state.studio.project(), &song);
    }
    d.letters("m");
    assert_eq!(d.get(SEARCH).value, "l 1m");
    assert!(!d.screen.state.studio.has_metronome());
}

#[test]
fn an_editor_can_loop_and_launch_without_choosing_the_browser_result() {
    let (mut d, rack) = opened();
    d.click("Device browser");
    d.key(Key::Down, Mods::NONE);
    assert!(d.get(RESULT).focused);
    let before = d.screen.state.studio.project().clone();
    for on in [true, false] {
        rack.press("l");
        rack.press("m");
        d.wait(480);
        assert_eq!(d.get("Loop").checked, on);
        assert_eq!(d.screen.state.studio.has_metronome(), on);
        assert!(d.get(RESULT).focused);
    }
    rack.press("1");
    d.wait(480);
    d.wait(480);
    assert_ne!(d.get("Drums, Rolling").value, "");
    assert!(d.get(RESULT).focused);
    assert_eq!(d.screen.state.studio.project().tracks, before.tracks);
    assert_eq!(rack.shown(), ["Bass, Silk"]);
}

#[test]
fn view_shortcuts_from_an_editor_never_turn_into_scene_launches() {
    let (mut d, rack) = opened();
    d.click("Device browser");
    d.letters("silk");
    for (digit, view) in [("2", "Show Arrangement"), ("1", "Show Launcher")] {
        chord(&rack, digit, true, false);
        d.wait(480);
        assert!(d.get(view).checked, "{view}");
        assert!(!d.screen.state.studio.is_playing());
        assert!(d.get(SEARCH).focused);
        assert_eq!(d.get(SEARCH).value, "silk");
    }
}

#[test]
fn a_modified_letter_or_an_invalid_report_never_becomes_a_performance_or_an_edit() {
    let (mut d, rack) = opened();
    let song = d.screen.state.studio.project().clone();
    let step = d.screen.state.studio.undo_step();
    for letter in [
        "1", "2", "m", "l", "b", "a", "0", "n", "s", "o", "z", "v", "4", "k", " ",
    ] {
        chord(&rack, letter, true, true);
        if !matches!(letter, "1" | "2") {
            chord(&rack, letter, true, false);
        }
        if letter != " " {
            chord(&rack, letter, false, true);
        }
    }
    for text in ["", "01", "10", "l1", "1\n", "\r", "\u{1b}"] {
        rack.press(text);
    }
    d.wait(480);
    d.wait(480);
    assert!(d.get("Show Launcher").checked);
    assert!(!d.screen.state.studio.is_playing());
    assert!(!d.screen.state.studio.has_metronome());
    assert!(!d.get("Loop").checked);
    assert_eq!(d.screen.state.studio.project(), &song);
    assert_eq!(d.screen.state.studio.undo_step(), step);
    assert_eq!(d.screen.state.studio.problem(), None);
    assert_eq!(rack.shown(), ["Bass, Silk"]);
}

#[test]
fn a_chooser_does_not_take_an_editor_key_for_a_choice() {
    let (mut d, rack) = opened();
    d.click("New device");
    let before = d.choices();
    let song = d.screen.state.studio.project().clone();
    rack.press("1");
    rack.press("l");
    rack.press("\r");
    chord(&rack, "2", true, false);
    d.wait(480);
    assert_eq!(d.choices(), before);
    assert_eq!(d.screen.state.studio.project(), &song);
    assert!(!d.screen.state.studio.is_playing());
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get("Show Launcher").checked);
}

#[test]
fn an_editor_leaves_a_selected_phrase_alone() {
    let (mut d, rack) = opened();
    d.key(Key::Escape, Mods::NONE);
    d.press("Select Bass, Reese", 32., 2);
    d.key(Key::Command('a'), Mods::CMD);
    let selection = d.notes();
    assert_eq!(selection.len(), 3);
    assert!(selection.iter().all(|s| d.get(s).selected));
    let song = d.screen.state.studio.project().clone();
    let step = d.screen.state.studio.undo_step();
    for text in ["d", "v", "x", "e", "u", "4", "z", "\r", "\u{7f}"] {
        chord(&rack, text, true, false);
        chord(&rack, text, true, true);
    }
    d.wait(480);
    assert_eq!(d.screen.state.studio.undo_step(), step);
    assert_eq!(d.screen.state.studio.project(), &song);
    assert!(selection.iter().all(|s| d.get(s).selected));
}

#[test]
fn a_batch_keeps_each_press_in_order_and_focus_on_the_same_result() {
    let (mut d, rack) = opened();
    d.click("Device browser");
    d.key(Key::Down, Mods::NONE);
    for key in ["l", "m", "l", "l", "m", "m"] {
        rack.press(key);
    }
    d.wait(480);
    assert!(d.get(RESULT).focused);
    assert!(d.get("Loop").checked);
    assert!(d.screen.state.studio.has_metronome());
    d.wait(480);
    assert!(d.get(RESULT).focused);
    assert!(d.get("Loop").checked);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(SEARCH).focused);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.find(SEARCH).is_none());
    for on in [false, true, false] {
        d.key(Key::Command('z'), Mods::CMD);
        assert_eq!(d.get("Loop").checked, on);
    }
}

fn clip_menu() -> (Desk, Understudies) {
    let (mut d, rack) = opened();
    crate::context::secondary(&mut d, "Select Drums, Rolling");
    d.key(Key::Down, Mods::NONE);
    assert!(d.get("Launch clip").focused);
    (d, rack)
}

#[test]
fn an_editors_shortcuts_cannot_get_through_an_action_menu() {
    let (mut d, rack) = clip_menu();
    let song = d.screen.state.studio.project().clone();
    for key in ["l", "m", "1", "x"] {
        rack.press(key);
        d.wait(480);
        assert_eq!(d.screen.state.studio.project(), &song);
        assert!(!d.screen.state.studio.has_metronome());
        assert!(!d.screen.state.studio.is_playing());
        assert!(d.get("Launch clip").focused);
    }
    chord(&rack, "2", true, false);
    d.wait(480);
    assert!(d.get("Launch clip").focused);
    assert_eq!(d.screen.state.studio.project(), &song);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get("Show Launcher").checked);
    assert!(!d.get("Loop").checked);
    rack.press("l");
    d.wait(480);
    assert!(d.get("Loop").checked);
}

#[test]
fn an_editors_space_plays_and_stops_without_moving_the_menu() {
    let (mut d, rack) = clip_menu();
    for playing in [true, false] {
        rack.press(" ");
        rack.press("m");
        d.wait(12_288);
        assert_eq!(d.screen.state.studio.is_playing(), playing);
        assert!(d.get("Launch clip").focused);
        assert!(!d.screen.state.studio.has_metronome());
    }
}

#[test]
fn a_worker_change_can_close_the_menu_without_releasing_blocked_shortcuts() {
    let (mut d, rack) = clip_menu();
    rack.press("l");
    rack.set(super::Format::Clap, "Silk", &super::Condition::Missing);
    d.wait(480);
    assert!(d.find("Launch clip").is_none());
    assert!(!d.get("Loop").checked);
    rack.press("l");
    d.wait(480);
    assert!(d.get("Loop").checked);
}
