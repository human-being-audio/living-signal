//! The Arrangement is still usable while a print is pending.
use rune::{Key, Mods, a11y::Action};

use super::{CMD, Desk, ONE, SHIFT, with_sound};
use crate::until;

const PRINTED: &str = "Voice, Bounce Voice at 1, 1 bar";

fn done(desk: &mut Desk) {
    until(desk, |d| d.screen.state.studio.bouncing().is_none());
    assert_eq!(desk.screen.state.studio.problem(), None);
}

#[test]
fn keyboard_and_menu_follow_one_edit_both_ways() {
    for shortcut in [true, false] {
        let (_folder, mut desk) = with_sound("bounce", 4);
        let old = desk.screen.state.studio.project().clone();
        let room = desk.room.clone();
        let held = room.hold_files();
        if shortcut {
            desk.key(Key::Command('b'), SHIFT);
        } else {
            desk.click("Clip actions");
            assert_eq!(desk.get("Bounce in place").role, "menu-item");
            assert!(!desk.get("Bounce in place").disabled);
            assert!(
                desk.screen
                    .accessibility_action_by_role(
                        "menu-item",
                        "Bounce in place",
                        Action::Click,
                        None
                    )
                    .unwrap()
            );
        }
        desk.wait(0);
        assert_eq!(desk.get("Stop bounce").description, "Bouncing 0%");
        assert_eq!(desk.screen.state.studio.project(), &old);
        drop(held);
        done(&mut desk);
        assert!(desk.get(PRINTED).selected);
        if shortcut {
            assert!(desk.get(PRINTED).focused);
        }
        assert!(desk.find(ONE).is_none());
        assert!(desk.find("Stop bounce").is_none());
        desk.key(Key::Command('z'), CMD);
        assert_eq!(desk.screen.state.studio.project(), &old);
        assert!(desk.get(ONE).selected);
        desk.key(Key::Command('z'), SHIFT);
        assert!(desk.get(PRINTED).selected);
    }
}

#[test]
fn stop_is_an_accessible_button_and_a_later_selection_wins() {
    let (_folder, mut desk) = with_sound("stop-bounce", 4);
    let old = desk.screen.state.studio.project().clone();
    let room = desk.room.clone();
    let held = room.hold_files();
    desk.key(Key::Command('b'), SHIFT);
    desk.wait(0);
    assert!(
        desk.screen
            .accessibility_action_by_role("button", "Stop bounce", Action::Click, None)
            .unwrap()
    );
    desk.wait(0);
    assert!(desk.find("Stop bounce").is_none());
    assert!(desk.get(ONE).selected);
    assert_eq!(desk.screen.state.studio.project(), &old);

    desk.key(Key::Command('b'), SHIFT);
    desk.key(Key::Escape, Mods::NONE);
    assert!(!desk.get(ONE).selected);
    drop(held);
    done(&mut desk);
    assert!(!desk.get(PRINTED).selected);
}
