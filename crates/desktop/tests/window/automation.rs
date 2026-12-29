//! The lift comes from the actual fader, including when the lane is
//! moving under it or the pointer is taken away.

use project::{Address, Edit, What};
use rune::{Key, Mods, a11y::Action};
use studio::Automation;

use crate::{Desk, jam};

const VOLUME: &str = "Bass volume, automated";
const TOUCH: &str = "Touch on Bass, Volume";
const LATCH: &str = "Latch on Bass, Volume";
const WRITE: &str = "Write on Bass, Volume";
const RETURN: &str = "Return Bass, Volume to automation";

fn desk() -> Desk {
    let mut jam = jam();
    jam.controls.clear();
    let id = jam.tracks[1].id;
    for (key, name, value) in [(What::VOLUME, "Volume", -8.0), (What::PAN, "Pan", 0.0)] {
        jam.apply(&Edit::Automate {
            at: Address::new(id, key),
            name: name.into(),
            value,
            line: false,
        });
    }
    Desk::with(jam, (1_112.0, 548.0))
}

fn shortcut(desk: &mut Desk) {
    desk.key(
        Key::Command('a'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
}

fn drag(desk: &mut Desk) -> (f32, f32) {
    let (x, y) = desk.spot(VOLUME, 12.0);
    let by = (desk.get(VOLUME).bounds[3] - 14.0) / 3.0;
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_move(x, y + by);
    desk.screen.frame(0.0);
    desk.wait(12_288);
    assert_eq!(desk.get(VOLUME).value, "−30.0 dB");
    assert_eq!(
        desk.get(VOLUME).description,
        "Held",
        "{:?} {:?}",
        desk.get(VOLUME),
        desk.screen.state.studio.now().map(|now| &now.held)
    );
    (x, y + by)
}

#[test]
fn choose_by_keyboard_and_touch_the_meter_then_release() {
    let mut desk = desk();
    shortcut(&mut desk);
    assert_eq!(desk.get("Automation").role, "dialog");
    assert!(desk.get(LATCH).checked);
    assert!(desk.get(LATCH).focused);
    assert!(desk.get(RETURN).disabled);
    desk.key(Key::Left, Mods::NONE);
    assert!(desk.get(TOUCH).focused);
    desk.key(Key::Enter, Mods::NONE);
    assert!(
        desk.get(TOUCH).checked,
        "{:?} {:?}",
        desk.get(TOUCH),
        desk.screen.state.studio.automation(0)
    );
    desk.key(Key::Escape, Mods::NONE);
    desk.click("Play");
    desk.wait(12_288);
    let (x, y) = drag(&mut desk);
    desk.screen.pointer_up(x, y);
    desk.screen.frame(0.0);
    desk.wait(12_288);
    assert_eq!(desk.get(VOLUME).value, "−8.0 dB");
    assert_eq!(desk.get(VOLUME).description, "");
    assert!(!desk.get("Capture").disabled);
    desk.click("Capture");
    desk.wait(12_288);
    let song = desk.screen.state.studio.project();
    let points = &song.controls[0].steps;
    assert_eq!(points.len(), 3);
    assert!((points[1].value + 30.0).abs() < 0.001);
    assert_eq!(points[2].value.to_bits(), (-8.0_f64).to_bits());
    assert_eq!(song.controls[1].steps.len(), 1);
}

#[test]
fn a_latched_drag_can_be_returned_from_its_lane_or_the_keyboard() {
    let mut desk = desk();
    desk.click("Play");
    desk.wait(12_288);
    let (x, y) = drag(&mut desk);
    desk.screen.pointer_up(x, y);
    desk.screen.frame(0.0);
    desk.wait(12_288);
    assert_eq!(
        desk.get(VOLUME).description,
        "Held",
        "{:?} {:?}",
        desk.get(VOLUME),
        desk.screen.state.studio.now().map(|now| &now.held)
    );
    desk.click("Show Arrangement");
    assert_eq!(desk.get(RETURN).value, "Held");
    desk.click(RETURN);
    desk.wait(12_288);
    let label = "Automation for Bass, Volume";
    assert_eq!(desk.get(label).value, "Latch");
    desk.click(label);
    assert!(desk.get(LATCH).focused);
    desk.click(WRITE);
    desk.wait(12_288);
    assert!(desk.get(WRITE).checked);
    assert!(!desk.get(RETURN).disabled);
    desk.key(Key::Escape, Mods::NONE);
    desk.letter("a");
    desk.wait(12_288);
    assert_eq!(desk.get(label).value, "Latch");
    assert!(!desk.screen.state.studio.is_held(0));
}

#[test]
fn write_is_explicit_and_one_return_gives_every_lane_back() {
    let mut desk = desk();
    desk.click("Project");
    desk.click("Automation");
    desk.click(WRITE);
    assert!(desk.get(WRITE).checked);
    assert!(!desk.get("Return all to automation").disabled);
    desk.letter(" ");
    desk.wait(12_288);
    assert!(desk.screen.state.studio.is_playing());
    assert!(desk.screen.state.studio.is_held(0));
    assert!(!desk.screen.state.studio.is_held(1));
    desk.click("Write on Bass, Pan");
    desk.wait(12_288);
    assert!(desk.screen.state.studio.is_held(1));
    desk.click("Return all to automation");
    desk.wait(12_288);
    assert!(desk.get(LATCH).checked);
    assert!(desk.get("Latch on Bass, Pan").checked);
    assert!(desk.get("Return all to automation").disabled);
    desk.click("Close automation");
    assert_eq!(desk.get(VOLUME).description, "");
}

#[test]
fn the_player_can_cancel_a_touch_then_keep_turning_with_keys() {
    let mut desk = desk();
    shortcut(&mut desk);
    desk.click(TOUCH);
    desk.key(Key::Escape, Mods::NONE);
    desk.click("Play");
    desk.wait(12_288);
    drag(&mut desk);
    desk.key(Key::Up, Mods::NONE);
    desk.key(Key::Escape, Mods::NONE);
    desk.wait(12_288);
    assert_eq!(desk.get(VOLUME).value, "−8.0 dB");
    assert_eq!(desk.get(VOLUME).description, "");
    let used = desk
        .screen
        .accessibility_action_by_role("slider", VOLUME, Action::Increment, None);
    assert!(used.unwrap());
    desk.screen.frame(0.0);
    desk.wait(12_288);
    assert_eq!(desk.get(VOLUME).value, "−7.0 dB");
    assert_eq!(
        desk.get(VOLUME).description,
        "Held",
        "{:?} {:?}",
        desk.get(VOLUME),
        desk.screen.state.studio.now().map(|now| &now.held)
    );
    desk.letter("a");
    desk.wait(12_288);
    assert_eq!(desk.get(VOLUME).value, "−8.0 dB");
    assert_eq!(desk.screen.state.studio.automation(0), Automation::Touch);
}

#[test]
fn a_device_knob_can_choose_touch_and_return_to_the_same_panel() {
    let mut desk = desk();
    desk.click("Devices of Bass");
    desk.click("Controls on Bass 1");
    desk.click("Automate Bass 1 Cutoff");
    let action = "Automation for Bass, Cutoff";
    let knob = "Bass 1 Cutoff, automated";
    assert_eq!(desk.get(action).value, "Latch");
    desk.click(action);
    assert!(desk.get("Latch on Bass, Cutoff").focused);
    desk.click("Touch on Bass, Cutoff");
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.get(action).value, "Touch");
    desk.letter(" ");
    desk.wait(12_288);
    assert!(desk.screen.state.studio.is_playing());
    let original = desk.screen.state.studio.project().clone();
    let (x, y) = desk.spot(knob, 15.0);
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_move(x + 113.0, y);
    desk.screen.frame(0.0);
    desk.wait(12_288);
    assert_eq!(desk.get(knob).value, "3680 Hz");
    assert_eq!(desk.get(knob).description, "Held");
    desk.screen.pointer_up(x + 113.0, y);
    desk.screen.frame(0.0);
    desk.wait(12_288);
    assert_eq!(desk.get(knob).value, "700 Hz");
    assert_eq!(desk.get(knob).description, "");
    assert_eq!(desk.get(action).value, "Touch");
    assert_eq!(desk.screen.state.studio.project(), &original);
}

#[test]
fn a_pointer_that_lifts_after_stop_cannot_make_a_stopped_edit() {
    let mut desk = desk();
    let original = desk.screen.state.studio.project().clone();
    desk.click("Play");
    desk.wait(12_288);
    let (x, y) = drag(&mut desk);
    desk.letter(" ");
    desk.wait(12_288);
    assert!(!desk.screen.state.studio.is_playing());
    desk.screen.pointer_move(x, y - 12.0);
    desk.screen.pointer_up(x, y - 12.0);
    desk.screen.frame(0.0);
    desk.wait(12_288);
    assert_eq!(desk.screen.state.studio.project(), &original);
    assert_eq!(desk.get(VOLUME).value, "−8.0 dB");
}

#[test]
fn tab_reaches_each_lane_and_scrolls_the_last_into_the_smallest_window() {
    let mut song = jam();
    song.controls.clear();
    for strip in [song.tracks[0].id, song.tracks[1].id, song.master.id] {
        for (key, name) in [
            (What::VOLUME, "Volume"),
            (What::PAN, "Pan"),
            (What::MUTED, "Mute"),
        ] {
            song.apply(&Edit::Automate {
                at: Address::new(strip, key),
                name: name.into(),
                value: 0.0,
                line: false,
            });
        }
    }
    let mut desk = Desk::with(song, (1_064.0, 320.0));
    shortcut(&mut desk);
    let last = "Latch on Mix, Mute";
    assert!(desk.get("Latch on Drums, Volume").focused);
    for _ in 0..8 {
        desk.key(Key::Tab, Mods::NONE);
    }
    for _ in 0..24 {
        desk.screen.frame(1.0 / 60.0);
    }
    let found = desk.get(last);
    assert!(found.focused, "{found:?}");
    let [_, y, _, height] = found.bounds;
    assert!(y >= 72.0 && y + height <= 320.0, "{found:?}");
    desk.key(Key::Left, Mods::NONE);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get("Touch on Mix, Mute").checked);
    assert!(desk.get(LATCH).checked);
}
