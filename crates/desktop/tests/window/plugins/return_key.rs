//! Keyboard and pointer activation should leave the same chain in reach.

use super::{Condition, Desk, Format, Key, Mods, Understudies, plugged};
use rune::{KeyEvent, PhysicalInput, PhysicalKeyCode, a11y::Action};

fn focus(d: &mut Desk, name: &str) {
    assert!(
        d.screen
            .accessibility_action_by_role("button", name, Action::Focus, None)
            .expect("one named action")
    );
    d.screen.frame(0.);
    assert!(d.get(name).focused, "{name}");
}

fn enter(d: &mut Desk, repeat: bool) {
    let mods = Mods::NONE;
    d.screen.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Enter,
            mods,
            pressed: true,
            repeat,
            text: None,
            consumed_mods: Mods::NONE,
        },
        KeyEvent {
            key: Key::Enter,
            mods,
        },
        None,
    );
    d.screen.frame(0.);
}

fn press(d: &mut Desk, name: &str, keyboard: bool) {
    if keyboard {
        focus(d, name);
        enter(d, false);
    } else {
        d.click(name);
    }
    d.screen.frame(0.);
}

fn silk(on: &str) -> (Desk, Understudies) {
    let (mut desk, rack) = plugged();
    desk.click(&format!("Devices of {on}"));
    desk.click("New device");
    desk.click("Silk, Tests");
    (desk, rack)
}

#[test]
fn return_opens_the_editor_once_and_space_stays_on_transport() {
    for keyboard in [true, false] {
        let (mut d, rack) = silk("Bass");
        let song = d.screen.state.studio.project().clone();
        press(&mut d, "Open Silk 7", keyboard);
        if keyboard {
            enter(&mut d, true);
        }
        assert_eq!(rack.shown(), ["Bass, Silk"]);
        assert!(!d.screen.state.studio.is_playing());
        d.key(Key::Text(" ".into()), Mods::NONE);
        d.wait(480);
        assert!(d.screen.state.studio.is_playing());
        assert_eq!(rack.shown(), ["Bass, Silk"]);
        assert_eq!(d.screen.state.studio.project(), &song);
    }
}

#[test]
fn device_pickers_and_controls_return_to_their_own_opener() {
    for (action, shown) in [
        ("New device", "Silver Room, Tests"),
        ("Change Bass 1", "Kick"),
        ("Controls on Drive 2", "Close controls"),
        ("Automate Silk 7", "What to automate"),
        ("Automate mix on Bass", "What to automate in the mix"),
    ] {
        for keyboard in [false, true] {
            let (mut d, _) = silk("Bass");
            let before = d.screen.state.studio.undo_step();
            press(&mut d, action, keyboard);
            assert!(d.find(shown).is_some(), "{action} by keyboard {keyboard}");
            d.key(Key::Escape, Mods::NONE);
            assert!(d.get(action).focused, "{action} by keyboard {keyboard}");
            assert_eq!(d.screen.state.studio.undo_step(), before);
            assert!(!d.screen.state.studio.is_playing());
        }
    }
}

fn stopped(d: &mut Desk, rack: &Understudies) {
    rack.set(
        Format::Clap,
        "Silk",
        &Condition::Stopped("it crashed".into()),
    );
    d.wait(480);
}

#[test]
fn restarting_a_plugin_returns_to_its_named_card_and_cannot_delete_it() {
    for keyboard in [false, true] {
        let (mut d, rack) = silk("Drums");
        stopped(&mut d, &rack);
        let before = d.screen.state.studio.project().clone();
        press(&mut d, "Start Silk 2 again", keyboard);
        d.get("Open Silk 2");
        assert!(d.get("Silk 2").focused);
        assert!(!d.get("Delete Silk 2").focused);
        d.key(Key::Enter, Mods::NONE);
        d.wait(480);
        assert_eq!(d.screen.state.studio.project(), &before);
        assert_eq!(rack.shown(), Vec::<String>::new());
        assert!(!d.screen.state.studio.is_playing());
    }
}

#[test]
fn a_second_failure_keeps_focus_on_the_second_same_named_effect() {
    let (mut d, rack) = silk("Drums");
    d.click("New device");
    d.click("Silk, Tests");
    stopped(&mut d, &rack);
    press(&mut d, "Start Silk 3 again", true);
    d.get("Open Silk 3");
    stopped(&mut d, &rack);
    assert_eq!(d.get("Start Silk 3 again").description, "it crashed");
    assert!(d.get("Silk 3").focused);
    assert!(!d.get("Silk 2").focused);
    assert_eq!(d.get("Devices of Drums").value, "Kick, Silk, Silk");
}

#[test]
fn the_worker_can_change_state_while_its_button_has_the_keys() {
    let (mut d, rack) = silk("Drums");
    focus(&mut d, "Open Silk 2");
    stopped(&mut d, &rack);
    assert!(d.get("Silk 2").focused, "after the worker left");
    focus(&mut d, "Start Silk 2 again");
    rack.set(Format::Clap, "Silk", &Condition::Running);
    d.wait(480);
    assert!(d.get("Silk 2").focused, "after the worker returned");
    assert_eq!(rack.shown(), Vec::<String>::new());
}

#[test]
fn removing_a_card_leaves_focus_on_new_device() {
    let (mut d, rack) = silk("Drums");
    d.click("New device");
    d.click("Silk, Tests");
    stopped(&mut d, &rack);
    focus(&mut d, "Start Silk 3 again");
    d.screen
        .state
        .act(studio::Command::Edit(project::Edit::Chain {
            track: 0,
            change: project::Chain::Remove(2),
        }));
    d.screen.frame(0.);
    assert!(d.find("Silk 3").is_none());
    assert!(d.get("New device").focused);
    let before = d.screen.state.studio.project().clone();
    enter(&mut d, false);
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn a_press_that_outlives_its_track_cannot_open_a_neighbour() {
    let (mut d, rack) = silk("Drums");
    let [x, y, width, height] = d.get("Open Silk 2").bounds;
    let at = (x + width / 2., y + height / 2.);
    d.screen.pointer_down(at.0, at.1);
    d.screen.frame(0.);
    d.screen
        .state
        .act(studio::Command::Edit(project::Edit::RemoveTrack(0)));
    d.screen.frame(0.);
    d.screen.pointer_up(at.0, at.1);
    d.screen.frame(0.);
    assert!(d.find("Drums chain").is_none());
    assert_eq!(d.screen.state.studio.project().tracks.len(), 1);
    assert_eq!(rack.shown(), Vec::<String>::new());
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn a_vst_instrument_can_be_opened_again_on_the_same_track() {
    let instrument = studio::Listed {
        id: "test-keys".into(),
        is_instrument: true,
        ..super::effect(Format::Vst3, "Keys", "Tests")
    };
    let rack = Understudies::having(vec![instrument], vec![]);
    let mut d = super::racked(&rack);
    d.click("Devices of Drums");
    press(&mut d, "Change Kick 1", true);
    d.click("Keys, Tests");
    let step = d.screen.state.studio.undo_step();
    rack.set(
        Format::Vst3,
        "Keys",
        &Condition::Stopped("unavailable".into()),
    );
    d.wait(480);
    press(&mut d, "Start Keys 1 again", true);
    assert!(d.get("Keys 1").focused);
    press(&mut d, "Open Keys 1", true);
    assert_eq!(rack.shown(), ["Drums, Keys"]);
    assert!(d.get("Open Keys 1").focused);
    assert_eq!(d.screen.state.studio.undo_step(), step);
    assert_eq!(d.room.open_inputs(), 0);
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn a_plugin_losing_automation_returns_to_its_card_not_delete() {
    let (mut d, rack) = silk("Drums");
    let song = d.screen.state.studio.project().clone();
    focus(&mut d, "Automate Silk 2");
    stopped(&mut d, &rack);
    assert!(d.find("Automate Silk 2").is_none());
    assert!(d.get("Silk 2").focused);
    enter(&mut d, false);
    assert_eq!(d.screen.state.studio.project(), &song);
}

#[test]
fn removing_the_device_with_automation_focus_skips_the_replacement_at_that_position() {
    let (mut d, _) = silk("Drums");
    d.click("New device");
    d.click("Silver Room, Tests");
    focus(&mut d, "Automate Silk 2");
    d.screen
        .state
        .act(studio::Command::Edit(project::Edit::Chain {
            track: 0,
            change: project::Chain::Remove(1),
        }));
    d.screen.frame(0.);
    d.get("Automate Silver Room 2");
    assert!(d.get("New device").focused);
    enter(&mut d, false);
    assert!(d.find("What to automate").is_none());
    d.get("Silver Room, Tests");
}

#[test]
fn pressing_return_can_close_devices_without_altering_the_song() {
    let (mut d, _) = silk("Drums");
    let song = d.screen.state.studio.project().clone();
    press(&mut d, "Close devices", true);
    assert!(d.find("Close devices").is_none());
    assert_eq!(d.screen.state.studio.project(), &song);
}

#[test]
fn a_plugin_stopping_inside_the_automation_chooser_returns_to_its_card() {
    let (mut d, rack) = silk("Drums");
    press(&mut d, "Automate Silk 2", true);
    d.get("What to automate");
    stopped(&mut d, &rack);
    assert!(d.find("What to automate").is_none());
    assert!(d.get("Silk 2").focused);
}

#[test]
fn an_open_automation_chooser_never_offers_settings_on_a_new_neighbour() {
    let (mut d, _) = silk("Drums");
    d.click("New device");
    d.click("Silver Room, Tests");
    press(&mut d, "Automate Silk 2", true);
    d.get("What to automate");
    d.screen
        .state
        .act(studio::Command::Edit(project::Edit::Chain {
            track: 0,
            change: project::Chain::Remove(1),
        }));
    d.screen.frame(0.);
    d.get("Automate Silver Room 2");
    assert!(d.find("What to automate").is_none());
    assert!(d.get("New device").focused);
}
