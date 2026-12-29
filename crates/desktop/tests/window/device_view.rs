//! The chain and the full controls panel act on the same device.
use super::{Desk, controls::action, jam};
use rune::{Key, Mods, a11y::Action};

const PAD: &str = "Bass 1 XY pad";
const X: &str = "Bass 1 X value";
const Y: &str = "Bass 1 Y value";

fn on_bass() -> Desk {
    let mut d = Desk::with(jam(), (1280., 760.));
    d.click("Devices of Bass");
    d
}

#[test]
fn a_sweep_moves_both_controls_from_where_they_are_and_undoes_once() {
    let mut d = on_bass();
    let before = d.screen.state.studio.project().clone();
    let [x, y, width, height] = d.get(PAD).bounds;
    assert!(width >= 80. && height >= 70.);
    assert_eq!(d.get(X).value, "700 Hz");
    assert_eq!(d.get(Y).value, "0.7%");
    let from = (x + 0.5 * width, y + 0.5 * height);
    d.screen.pointer_down(from.0, from.1);
    d.screen
        .pointer_move(from.0 + width / 4., from.1 - height / 4.);
    d.screen.frame(0.);
    assert_eq!(d.get(X).value, "2190 Hz");
    assert_eq!(d.get(Y).value, "1.45%");
    assert_eq!(d.screen.state.studio.project(), &before);
    d.screen.cancel_pointer();
    d.screen.frame(1.);
    assert_eq!(d.get(X).value, "700 Hz");
    assert_eq!(d.get(Y).value, "0.7%");
    assert_eq!(d.screen.state.studio.undo_name(), None);
    d.pull(from, (width / 4., -height / 4.));
    assert_eq!(d.get(X).value, "2190 Hz");
    assert_eq!(d.get(Y).value, "1.45%");
    d.key(
        Key::Command('z'),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn swapping_the_axes_keeps_the_sound_and_the_full_panel_agrees() {
    let mut d = on_bass();
    let before = d.screen.state.studio.project().tracks[1].devices[0]
        .settings
        .clone();
    d.click("Assign X on Bass 1");
    d.click("Spread");
    assert_eq!(d.get(X).value, "0.7%");
    assert_eq!(d.get(Y).value, "700 Hz");
    assert_eq!(
        d.screen.state.studio.project().tracks[1].devices[0].settings,
        before
    );
    action(&mut d, Y, Action::Focus, None);
    d.letters("1.2kHz");
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.get(Y).value, "1200 Hz");
    action(&mut d, X, Action::SetValue, Some(2.25));
    d.click("Controls on Bass 1");
    assert_eq!(d.get("Bass 1 Cutoff").value, "1200 Hz");
    assert_eq!(d.get("Bass 1 Spread").value, "2.25%");
}

#[test]
fn the_keyboard_can_play_the_pad_or_adjust_one_axis() {
    let mut d = on_bass();
    d.click(PAD);
    d.key(Key::Right, Mods::NONE);
    assert_ne!(d.get(X).value, "700 Hz");
    assert_eq!(d.get(Y).value, "0.7%");
    d.key(Key::Up, Mods::NONE);
    assert_ne!(d.get(Y).value, "0.7%");
    d.screen.frame(1.);
    d.press(PAD, 38., 2);
    assert_eq!(d.get(X).value, "700 Hz");
    assert_eq!(d.get(Y).value, "0.7%");
    action(&mut d, X, Action::Focus, None);
    d.key(Key::End, Mods::NONE);
    assert_eq!(d.get(X).value, "6000 Hz");
    assert_eq!(d.get(Y).value, "0.7%");
}
