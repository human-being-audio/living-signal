//! A control on a device, using the pointer, the keyboard and the accessibility tree.

use project::What;
use rune::{
    Key, Mods,
    a11y::{Action, ActionData},
};

use crate::{Desk, jam};

const CUTOFF: &str = "Bass 1 Cutoff";
const MOVING: &str = "Bass 1 Cutoff, automated";

fn on_bass() -> Desk {
    let mut desk = Desk::with(jam(), (1_180.0, 590.0));
    desk.click("Devices of Bass");
    desk.click("Controls on Bass 1");
    desk
}

pub(crate) fn action(desk: &mut Desk, dial: &str, how: Action, value: Option<f64>) {
    let result = desk.screen.accessibility_action_by_role(
        "slider",
        dial,
        how,
        value.map(ActionData::NumericValue),
    );
    assert!(result.expect("one such control"));
    desk.screen.frame(0.0);
}

#[test]
fn the_value_can_be_typed_adjusted_and_reset_by_name() {
    let mut desk = on_bass();
    assert_eq!(desk.get(CUTOFF).value, "700 Hz");
    assert_eq!(desk.get("Bass 1 Spread").value, "0.7%");
    action(&mut desk, CUTOFF, Action::Focus, None);
    desk.letters("1.2kHz");
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.get(CUTOFF).value, "1200 Hz");
    action(&mut desk, CUTOFF, Action::SetValue, Some(45.0));
    assert_eq!(desk.get(CUTOFF).value, "45 Hz");
    action(&mut desk, CUTOFF, Action::Decrement, None);
    assert_eq!(desk.get(CUTOFF).value, "40 Hz");
    desk.key(Key::End, Mods::NONE);
    assert_eq!(desk.get(CUTOFF).value, "6000 Hz");
    desk.press(CUTOFF, 50.0, 2);
    assert_eq!(desk.get(CUTOFF).value, "700 Hz");
}

#[test]
fn a_mouse_turn_is_one_edit_and_a_cancelled_one_is_none() {
    let mut desk = on_bass();
    let original = desk.screen.state.studio.project().clone();
    let (x, y) = desk.spot(CUTOFF, 15.0);
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_move(x + 113.0, y);
    desk.screen.frame(0.0);
    assert_eq!(desk.get(CUTOFF).value, "3680 Hz");
    assert_eq!(desk.screen.state.studio.project(), &original);
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    assert_eq!(desk.get(CUTOFF).value, "700 Hz");
    assert_eq!(desk.screen.state.studio.undo_name(), None);
    desk.screen.frame(1.0);
    desk.pull((x, y), (113.0, 0.0));
    assert_eq!(desk.get(CUTOFF).value, "3680 Hz");
    assert_eq!(desk.screen.state.studio.undo_name(), Some("Device setting"));
    desk.key(Key::Escape, Mods::NONE);
    desk.key(
        Key::Command('z'),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    assert_eq!(desk.screen.state.studio.project(), &original);
}

#[test]
fn turning_a_device_with_a_lane_changes_the_lane_and_keeps_the_base() {
    let mut desk = on_bass();
    action(&mut desk, CUTOFF, Action::SetValue, Some(310.0));
    desk.click("Automate Bass 1 Cutoff");
    assert_eq!(desk.get(MOVING).value, "310 Hz");
    action(&mut desk, MOVING, Action::SetValue, Some(550.0));
    let studio = &desk.screen.state.studio;
    let lane = studio.project().controls.last().unwrap();
    assert_eq!(lane.turns.what, What::Name("cutoff".to_owned()));
    assert_eq!(lane.steps[0].value, 550.0);
    assert_eq!(
        studio.project().tracks[1].devices[0].settings["cutoff"],
        310.0
    );
    assert_eq!(desk.get(MOVING).value, "550 Hz");
    desk.click("Close controls");
    desk.click("Automate Bass 1");
    assert!(desk.get("Cutoff").checked);
}

#[test]
fn the_drive_switch_and_its_lane_are_the_same_control() {
    let mut desk = Desk::with(jam(), (1_064.0, 320.0));
    desk.click("Devices of Bass");
    desk.click("Controls on Drive 2");
    let name = "Drive 2 Oversampling, automated";
    assert_eq!(desk.get(name).role, "switch");
    let on = desk.get(name).checked;
    desk.click(name);
    assert_eq!(desk.get(name).checked, !on);
    desk.click("Close controls");
    assert_eq!(desk.get("Bass, Oversampling").checked, !on);
}

#[test]
fn fine_keys_stay_on_the_focused_knob_and_do_not_move_a_clip() {
    let mut desk = on_bass();
    let before = desk.screen.state.studio.project().tracks[1]
        .placements
        .clone();
    action(&mut desk, CUTOFF, Action::Focus, None);
    desk.key(
        Key::Up,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    assert_eq!(desk.get(CUTOFF).value, "706 Hz");
    desk.key(Key::Up, Mods::NONE);
    assert_eq!(desk.get(CUTOFF).value, "765.6 Hz");
    desk.letters("240");
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.get(CUTOFF).value, "765.6 Hz");
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.find(CUTOFF).is_none());
    assert_eq!(
        desk.screen.state.studio.project().tracks[1].placements,
        before
    );
}

#[test]
fn the_bottom_row_of_the_ducker_fits_above_its_scope() {
    let mut desk = Desk::with(jam(), (1_280.0, 640.0));
    desk.click("Devices of Bass");
    let [_, top, _, height] = desk.get("Ducker 6").bounds;
    for label in ["Controls on Ducker 6", "Automate Ducker 6"] {
        let [_, y, _, h] = desk.get(label).bounds;
        assert!(
            y + h <= top + height,
            "{label} runs past the bottom of the device"
        );
    }
    desk.click("Controls on Ducker 6");
    assert_eq!(desk.get("Ducker 6 Strength").value, "5×");
}

#[test]
fn typing_cannot_take_over_a_drag_that_escape_can_still_cancel() {
    let mut desk = on_bass();
    let (x, y) = desk.spot(CUTOFF, 15.0);
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_move(x + 113.0, y);
    desk.screen.frame(0.0);
    desk.letters("4");
    desk.key(Key::Up, Mods::NONE);
    assert_eq!(desk.get(CUTOFF).value, "3680 Hz");
    desk.key(Key::Escape, Mods::NONE);
    // Escape cancels the active drag before it closes any panels.
    assert_eq!(desk.get(CUTOFF).value, "700 Hz");
    assert_eq!(desk.screen.state.studio.undo_name(), None);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.find(CUTOFF).is_none());
}

#[test]
fn undo_and_redo_reach_a_knob_in_one_keypress_from_the_open_panel() {
    let mut desk = on_bass();
    let before = desk.screen.state.studio.project().clone();
    action(&mut desk, CUTOFF, Action::SetValue, Some(1200.0));
    let after = desk.screen.state.studio.project().clone();
    assert_ne!(before, after);
    desk.key(Key::Command('z'), Mods::CMD);
    assert!(desk.find(CUTOFF).is_none());
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.click("Controls on Bass 1");
    desk.key(
        Key::Command('z'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    assert_eq!(desk.screen.state.studio.project(), &after);
}
