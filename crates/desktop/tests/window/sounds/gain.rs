//! Gain is one setting of a source cut, before any devices.

use super::{CMD, ONE, SHIFT, with_sound};
use rune::{
    Key, Mods,
    a11y::{Action, ActionData},
};

#[test]
fn setting_gain_changes_neither_the_file_nor_the_length_of_a_plain_cut() {
    let (_folder, mut desk) = with_sound("set-gain", 2);
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('r'), SHIFT);
    let control = desk.get("Gain");
    assert_eq!(control.role, "slider");
    assert_eq!(control.value, "0.0 dB");
    desk.screen.focus_by_role("slider", "Gain");
    desk.letters("-9.5");
    assert_eq!(desk.get("Gain").value, "−9.5 dB");
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.click("Apply sound edits");
    let after = desk.screen.state.studio.project();
    assert_eq!(after.sounds, before.sounds);
    assert_eq!(after.tracks, before.tracks);
    let quieter = project::Reading {
        gain: model::ClipGain::from_tenths(-95).unwrap(),
        ..project::Reading::new(before.sounds[0].id, 0)
    };
    assert_eq!(after.clips[0].sounds[0].reading, quieter);
    let doc: serde_json::Value = serde_json::from_str(&after.to_text()).unwrap();
    assert_eq!(doc["clips"][0]["sounds"][0]["reading"]["gain_tenths"], -95);
    assert!(desk.get(ONE).description.contains("Gain −9.5 dB"));
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn gain_uses_the_same_steps_with_keys_and_accessibility_actions() {
    let (_folder, mut desk) = with_sound("gain-steps", 2);
    desk.key(Key::Command('r'), SHIFT);
    desk.screen.focus_by_role("slider", "Gain");
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", "Gain", Action::Decrement, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Gain").value, "−1.0 dB");
    desk.key(Key::Right, Mods::SHIFT);
    assert_eq!(desk.get("Gain").value, "−0.9 dB");
    assert!(
        desk.screen
            .accessibility_action_by_role(
                "slider",
                "Gain",
                Action::SetValue,
                Some(ActionData::NumericValue(-2.25))
            )
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Gain").value, "−2.3 dB");
    desk.key(Key::End, Mods::NONE);
    assert_eq!(desk.get("Gain").value, "+6.0 dB");
    desk.key(Key::Home, Mods::NONE);
    assert_eq!(desk.get("Gain").value, "−∞ dB");
    assert!(desk.get("Silence this sound").checked);
    desk.click("Reset gain");
    assert!(desk.get("Apply sound edits").disabled);
}

#[test]
fn bad_gain_cannot_be_applied_by_moving_another_control() {
    let (_folder, mut desk) = with_sound("invalid-gain", 2);
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('r'), SHIFT);
    for raw in ["6.1", "-60.1", "1.01", "--5", "-", "0000000010"] {
        desk.screen.focus_by_role("slider", "Gain");
        desk.letters(raw);
        assert!(desk.get("Gain").value.contains("Invalid"), "{raw}");
        desk.click("Reverse");
        assert!(desk.get("Apply sound edits").disabled, "{raw}");
        desk.click("Reset gain");
    }
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn gain_pull_is_relative_and_a_cancel_restores_the_unfinished_entry() {
    let (_folder, mut desk) = with_sound("gain-pull", 2);
    desk.key(Key::Command('r'), SHIFT);
    desk.screen.focus_by_role("slider", "Gain");
    desk.letters("-12");
    let [x, y, w, h] = desk.get("Gain").bounds;
    let (left, top) = (x + w * 0.25, y + h * 0.5);
    desk.pull((left, top), (w / 6.0, 0.0));
    assert_eq!(desk.get("Gain").value, "−1.0 dB");
    desk.hold(Mods::SHIFT);
    desk.pull((left, top), (-w / 6.0, 0.0));
    desk.hold(Mods::NONE);
    assert_eq!(desk.get("Gain").value, "−2.1 dB");
    desk.letters("-");
    desk.screen.pointer_down(left, top);
    desk.screen.pointer_move(left + w * 0.5, top);
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Gain").value, "+6.0 dB");
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    assert!(desk.get("Gain").value.contains("Invalid"));
    desk.screen.frame(1.0);
    desk.press("Gain", w * 0.25, 2);
    assert_eq!(desk.get("Gain").value, "0.0 dB");
    assert!(desk.get("Apply sound edits").disabled);
}

#[test]
fn editing_mixed_cuts_changes_only_the_controls_that_were_touched() {
    let (_folder, mut desk) = super::edits::two_sounds("gain-mixed");
    desk.key(Key::Command('r'), SHIFT);
    desk.click("All cuts");
    desk.click("Set gain to minus 6 dB");
    desk.click("Apply sound edits");
    desk.key(Key::Command('r'), SHIFT);
    assert_eq!(desk.get("Gain").value, "Mixed");
    desk.click("Reverse");
    desk.click("Apply sound edits");
    let state = desk.screen.state.studio.project().clone();
    let levels: Vec<_> = state
        .clips
        .iter()
        .flat_map(|c| c.sounds.iter().map(|cut| cut.reading.gain.tenths()))
        .collect();
    assert_eq!(levels, [-60, 0]);
    desk.key(Key::Command('r'), SHIFT);
    desk.click("Silence this sound");
    desk.click("Half speed");
    desk.click("Apply sound edits");
    for c in &desk.screen.state.studio.project().clips {
        for cut in &c.sounds {
            assert_eq!(cut.reading.gain, model::ClipGain::SILENT);
            assert!(cut.reading.backwards);
            assert_eq!(cut.reading.speed.ratio(), (1, 2));
        }
    }
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &state);
}
