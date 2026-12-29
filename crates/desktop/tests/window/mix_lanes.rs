//! The same fader in the mixer, its lane and a screen reader.

use desktop::jam;
use project::{Send, Track};
use rune::{
    Key, Mods,
    a11y::{Action, ActionData},
};

use crate::Desk;

fn set(desk: &mut Desk, name: &str, value: f64) {
    let used = desk.screen.accessibility_action_by_role(
        "slider",
        name,
        Action::SetValue,
        Some(ActionData::NumericValue(value)),
    );
    assert!(used.expect("one such fader"));
    desk.screen.frame(0.0);
}

fn choose(desk: &mut Desk, what: &str) {
    desk.click("Automate mix on Bass");
    assert!(desk.find("Find plugins again").is_none());
    desk.click(what);
}

#[test]
fn volume_pan_and_mute_are_the_same_thing_on_a_lane_and_under_the_track() {
    let mut desk = Desk::with(jam(), (1_150.0, 690.0));
    desk.click("Devices of Bass");
    desk.click("Automate mix on Bass");
    assert!(desk.find("Find plugins again").is_none());
    assert_eq!(desk.choices(), ["Volume", "Pan", "Mute"]);
    desk.click("Volume");
    choose(&mut desk, "Pan");
    choose(&mut desk, "Mute");
    let db = "Bass volume, automated";
    let pan = "Bass pan, automated";
    let mute = "Mute Bass, automated";
    assert_eq!(desk.get(db).value, "0.0 dB");
    set(&mut desk, db, -8.0);
    set(&mut desk, pan, 35.0);
    assert_eq!(desk.get(pan).value, "35 R");
    assert!(!desk.get(mute).checked);
    desk.click(mute);
    assert!(desk.get(mute).checked);
    assert_eq!(desk.get(db).value, "−8.0 dB");
    let song = desk.screen.state.studio.project();
    let mix = song.tracks[1].mix;
    assert_eq!(mix.volume, 0.0);
    assert_eq!(mix.pan, 0.0);
    assert!(!mix.muted);
    let length = song.controls.len();
    desk.click("Automate mix on Bass");
    assert!(desk.find("Find plugins again").is_none());
    assert!(desk.get("Volume").checked);
    desk.click("Volume");
    assert_eq!(desk.screen.state.studio.project().controls.len(), length);
    desk.click("Undo");
    assert!(!desk.get(mute).checked);
    desk.click("Show Arrangement");
    assert!(desk.find("Delete lane of Bass, Volume").is_some());
}

#[test]
fn a_drag_and_typing_on_an_automated_fader_each_make_one_edit() {
    let mut desk = Desk::with(jam(), (1_100.0, 570.0));
    desk.click("Devices of Bass");
    choose(&mut desk, "Volume");
    let db = "Bass volume, automated";
    let height = desk.get(db).bounds[3] - 14.0;
    let spot = desk.spot(db, 10.0);
    desk.pull(spot, (0.0, height / 3.0));
    assert_eq!(desk.get(db).value, "−22.0 dB");
    desk.letters("−8.5 dB");
    assert!(!desk.screen.state.studio.is_playing());
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.get(db).value, "−8.5 dB");
    desk.click("Undo");
    assert_eq!(desk.get(db).value, "−22.0 dB");
    desk.click("Undo");
    assert_eq!(desk.get(db).value, "0.0 dB");
    desk.click("Undo");
    assert_eq!(desk.get("Bass volume").value, "0.0 dB");
}

#[test]
fn a_pan_fader_takes_sides_and_gives_the_space_bar_back() {
    let mut desk = Desk::with(jam(), (1_150.0, 700.0));
    desk.click("Devices of Bass");
    choose(&mut desk, "Pan");
    let fader = "Bass pan, automated";
    desk.click(fader);
    desk.letters("25 L");
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.get(fader).value, "25 L");
    desk.key(Key::Up, Mods::NONE);
    assert_eq!(desk.get(fader).value, "24 L");
    desk.letters("C");
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.get(fader).value, "C");
    desk.letters("41 R");
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.get(fader).value, "C");
    desk.letters("30");
    desk.click("Bass volume");
    assert_eq!(desk.get(fader).value, "C");
    desk.letter(" ");
    assert!(desk.screen.state.studio.is_playing());
}

fn two_sends() -> Desk {
    let mut song = jam();
    song.tracks.push(Track {
        name: "Room".into(),
        ..Track::default()
    });
    song.tracks[1].sends = vec![
        Send {
            to: 2,
            volume: -6.0,
            ..Send::default()
        },
        Send {
            to: 2,
            volume: -15.0,
            before_volume: true,
            ..Send::default()
        },
    ];
    let mut desk = Desk::with(song, (1_128.0, 650.0));
    desk.click("Devices of Bass");
    desk
}

#[test]
fn turning_down_a_send_keeps_the_second_send_and_its_automation() {
    let mut desk = two_sends();
    choose(&mut desk, "Send 2 to Room, before volume");
    let sends = desk.screen.state.studio.project().tracks[1].sends.clone();
    set(&mut desk, "Bass to Room", -60.0);
    let song = desk.screen.state.studio.project();
    assert_eq!(song.tracks[1].sends.len(), 2);
    assert_eq!(song.tracks[1].sends[0].id, sends[0].id);
    assert_eq!(song.tracks[1].sends[0].volume, -60.0);
    assert_eq!(song.tracks[1].sends[1], sends[1]);
    assert_eq!(
        desk.get("Bass, Send 2 to Room, before volume").value,
        "−15.0 dB"
    );
    set(&mut desk, "Bass to Room", -6.0);
    assert_eq!(desk.screen.state.studio.project().tracks[1].sends, sends);
}

#[test]
fn duplicate_sends_have_separate_names_and_a_silent_one_can_return() {
    let mut desk = two_sends();
    choose(&mut desk, "Send 1 to Room");
    choose(&mut desk, "Send 2 to Room, before volume");
    let fader = "Bass to Room, automated";
    assert_eq!(desk.get(fader).value, "−6.0 dB");
    set(&mut desk, fader, -60.0);
    assert_eq!(desk.screen.state.studio.project().tracks[1].sends.len(), 2);
    assert_eq!(
        desk.get("Bass, Send 2 to Room, before volume").value,
        "−15.0 dB"
    );
    set(&mut desk, fader, -12.0);
    assert_eq!(desk.get(fader).value, "−12.0 dB");
    let song = desk.screen.state.studio.project();
    assert_eq!(song.tracks[1].sends[0].volume, -6.0);
    assert_eq!(song.tracks[1].sends[1].volume, -15.0);
}

#[test]
fn pressing_and_releasing_a_moving_fader_does_not_record_a_turn() {
    let mut song = jam();
    song.apply(&project::Edit::Automate {
        at: project::Address::new(song.tracks[1].id, project::What::VOLUME),
        name: "Volume".into(),
        value: -30.0,
        line: true,
    });
    song.controls
        .last_mut()
        .unwrap()
        .steps
        .push(project::Step::new(timing::Quarters::whole(8), 0.0));
    let mut desk = Desk::with(song, (1_150.0, 690.0));
    desk.click("Play");
    desk.wait(24_000);
    let (x, y) = desk.spot("Bass volume, automated", 9.0);
    let before = desk.screen.state.studio.control_value(1);
    desk.screen.pointer_down(x, y);
    desk.wait(24_000);
    desk.wait(24_000);
    let moved = desk.screen.state.studio.control_value(1);
    assert!(moved > before);
    desk.screen.pointer_up(x, y);
    desk.wait(24_000);
    assert!(!desk.screen.state.studio.can_capture());
    assert!(desk.screen.state.studio.control_value(1) > moved);
}
