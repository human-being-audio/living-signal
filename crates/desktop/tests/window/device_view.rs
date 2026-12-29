//! The chain and the full controls panel act on the same device.
use super::{Desk, controls::action, jam};
use project::{Address, Device, Edit, Settings};
use rune::{Key, Mods, a11y::Action};
use studio::Command;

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

const RETURN_X: &str = "Return Bass, Cutoff to automation";
const RETURN_Y: &str = "Return Bass, Spread to automation";

/// Bass is playing, with a lane for both of the pad's controls.
fn automated() -> Desk {
    let mut song = jam();
    song.controls.clear();
    let mut d = Desk::with(song, (1280., 760.));
    for setting in [0, 1] {
        d.screen.state.studio.act(Command::Automate {
            track: 1,
            device: 0,
            setting,
        });
    }
    d.click("Devices of Bass");
    d.click("Play");
    d.wait(24_000);
    d
}

/// Pull the pad a quarter of its size to the right and up, and let go.
fn sweep(d: &mut Desk) {
    let [x, y, width, height] = d.get(PAD).bounds;
    d.pull(
        (x + 0.5 * width, y + 0.5 * height),
        (width / 4., -height / 4.),
    );
    d.wait(9_600);
}

#[test]
fn a_latched_sweep_shows_both_hands_and_each_axis_returns_on_its_own() {
    let mut d = automated();
    let before = d.screen.state.studio.project().clone();
    assert_eq!(d.get("Automation for Bass, Cutoff").value, "Latch");
    assert_eq!(d.get("Automation for Bass, Spread").value, "Latch");
    assert_eq!(
        d.get(PAD).value,
        "X Cutoff 700 Hz, automated, Y Spread 0.7%, automated"
    );
    assert!(d.get(X).description.starts_with("Automated. Cutoff."));
    sweep(&mut d);
    assert_eq!(
        (d.get(X).value, d.get(Y).value),
        ("2190 Hz".into(), "1.45%".into())
    );
    assert_eq!(
        (d.get(RETURN_X).value, d.get(RETURN_Y).value),
        ("Held".into(), "Held".into())
    );
    assert!(d.get(X).description.starts_with("Held. Cutoff."));
    assert!(d.get(Y).description.starts_with("Held. Spread."));
    assert_eq!(
        d.get(PAD).value,
        "X Cutoff 2190 Hz, held, Y Spread 1.45%, held"
    );
    d.click(RETURN_X);
    d.wait(9_600);
    assert_eq!(
        (d.get(X).value, d.get(Y).value),
        ("700 Hz".into(), "1.45%".into())
    );
    assert!(d.find(RETURN_X).is_none());
    d.screen
        .accessibility_action_by_role("button", RETURN_Y, Action::Focus, None)
        .unwrap();
    d.screen.frame(0.);
    d.key(Key::Enter, Mods::NONE);
    d.wait(9_600);
    assert_eq!(d.get(Y).value, "0.7%");
    // The keyboard is still there, on the way to Touch, Latch and Write.
    assert!(d.get("Automation for Bass, Spread").focused);
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn touch_gives_one_axis_back_on_lifting_while_latch_keeps_the_other() {
    let mut d = automated();
    d.click("Automation for Bass, Cutoff");
    assert!(d.get("Latch on Bass, Cutoff").focused);
    d.key(Key::Left, Mods::NONE);
    d.key(Key::Enter, Mods::NONE);
    d.key(Key::Escape, Mods::NONE);
    assert_eq!(d.get("Automation for Bass, Cutoff").value, "Touch");
    let [x, y, width, height] = d.get(PAD).bounds;
    let (x, y) = (x + 0.5 * width, y + 0.5 * height);
    d.screen.pointer_down(x, y);
    d.screen.pointer_move(x + width / 4., y - height / 4.);
    d.screen.frame(0.);
    d.wait(9_600);
    assert_eq!(d.get(RETURN_X).value, "Held");
    assert_eq!(d.get(RETURN_Y).value, "Held");
    d.screen.pointer_up(x + width / 4., y - height / 4.);
    d.screen.frame(0.);
    d.wait(9_600);
    assert_eq!(d.get(X).value, "700 Hz");
    assert_eq!(d.get("Automation for Bass, Cutoff").value, "Touch");
    assert_eq!(d.get(Y).value, "1.45%");
    assert_eq!(d.get(RETURN_Y).value, "Held");
    // A key has no lift, so it holds even in Touch.
    action(&mut d, X, Action::Focus, None);
    d.key(Key::Right, Mods::NONE);
    d.wait(9_600);
    assert_ne!(d.get(X).value, "700 Hz");
    assert_eq!(d.get(RETURN_X).value, "Held");
    d.letter("a");
    d.wait(9_600);
    assert_eq!(d.get(X).value, "700 Hz");
    assert_eq!(d.get(Y).value, "0.7%");
    assert!(d.find(RETURN_X).is_none() && d.find(RETURN_Y).is_none());
}

#[test]
fn only_an_axis_with_a_lane_shows_automation_and_nothing_moves_when_it_is_held() {
    let d = on_bass();
    assert!(d.find("Automation for Bass, Cutoff").is_none());
    assert_eq!(d.get(PAD).value, "X Cutoff 700 Hz, Y Spread 0.7%");
    assert!(d.get(X).description.starts_with("Cutoff."));
    let mut d = automated();
    let places = |d: &Desk| [PAD, X, Y, "Assign X on Bass 1", "Drive 2"].map(|n| d.get(n).bounds);
    let before = places(&d);
    let chip = d.get("Automation for Bass, Cutoff").bounds;
    sweep(&mut d);
    assert_eq!(places(&d), before);
    assert_eq!(d.get(RETURN_X).bounds, chip);
    let part = d.screen.state.studio.project().tracks[1].devices[0].id;
    let cut: Vec<_> = d
        .screen
        .elements()
        .iter()
        .filter(|e| e.path.contains(&format!("pad-{}", part.get())) || e.path.contains("pad-how"))
        .filter(|e| e.text_cut)
        .map(|e| e.text.clone())
        .collect();
    assert_eq!(cut, [], "the values and Return fit");
}

#[test]
fn a_device_with_one_control_returns_from_its_dial_without_turning_it() {
    let mut song = jam();
    song.controls.clear();
    let mut d = Desk::with(song, (1500., 760.));
    d.screen.state.studio.act(Command::Automate {
        track: 1,
        device: 5,
        setting: 0,
    });
    d.click("Devices of Bass");
    d.click("Play");
    d.wait(24_000);
    let dial = "Ducker 6 X value";
    let start = d.get(dial).value;
    assert!(d.get(dial).description.starts_with("Automated. Strength."));
    action(&mut d, dial, Action::Focus, None);
    d.key(Key::Home, Mods::NONE);
    d.wait(9_600);
    assert_ne!(d.get(dial).value, start);
    assert!(d.get(dial).description.starts_with("Held. Strength."));
    d.click("Return Bass, Strength to automation");
    d.wait(9_600);
    assert_eq!(d.get(dial).value, start);
    assert_eq!(d.get("Automation for Bass, Strength").value, "Latch");
}

#[test]
fn the_longest_value_fits_beside_return() {
    let mut song = jam();
    song.controls.clear();
    let sampler = Device::new("sampler", Settings::new());
    let part = sampler.id;
    song.tracks[1].devices = vec![sampler];
    song.apply(&Edit::Automate {
        at: Address::new(part, "tune"),
        name: "Tune".into(),
        value: 0.,
        line: false,
    });
    let mut d = Desk::with(song, (1280., 760.));
    d.click("Devices of Bass");
    d.click("Play");
    d.wait(24_000);
    action(&mut d, "Sampler 1 Y value", Action::Focus, None);
    d.key(Key::Home, Mods::NONE);
    d.wait(9_600);
    assert_eq!(d.get("Return Bass, Tune to automation").value, "Held");
    let words = d.get("Sampler 1 Y value").value;
    assert_eq!(words, "-1200 cents");
    let shown = d.screen.elements();
    let mut shown = shown
        .iter()
        .filter(|e| e.text.as_deref() == Some(words.as_str()) && e.path.contains("pad-"));
    assert!(shown.next().is_some_and(|e| !e.text_cut));
}
