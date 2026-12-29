//! Settings of plugins that a song turns: found, drawn, pulled and typed.

use project::{Device, Format, Project};
use rune::{Key, Mods};
use studio::{Rehearsal, Studio, Understudies};

use crate::{Desk, jam, tempos::PLAIN};

/// How wide a beat is at first, and how high a lane.
const BEAT: f32 = 8.0;
const HIGH: f32 = 40.0;

/// The jam with a plugin at the end of the drums, and nothing that is turned yet.
fn song() -> Project {
    let mut song = jam();
    song.controls.clear();
    let sweep = Device::plugin(Format::Clap, "test.Sweep", "Sweep", false);
    song.tracks[0].devices.push(sweep);
    song
}

fn desk() -> (Desk, Understudies) {
    let rack = Understudies::of(&[("Sweep", false)], &[]);
    let room = Rehearsal::default();
    let studio = Studio::new(song(), Box::new(room.clone())).with(Box::new(rack.clone()));
    (Desk::around(studio, room, (1_200.0, 600.0)), rack)
}

impl Desk {
    /// Give a setting of the plugin a lane, by typing part of its name.
    fn automate(&mut self, name: &str) {
        if self.find("Drums chain").is_none() {
            self.click("Show Launcher");
            self.click("Devices of Drums");
        }
        self.click("Automate Sweep 2");
        self.letters(name);
        self.key(Key::Enter, PLAIN);
    }

    /// Every point of a lane as it reads, from left to right, and whether it goes in a
    /// line to the next.
    fn points(&self, lane: &str) -> Vec<String> {
        let all = self.all().into_iter();
        let start = format!("{lane} at ");
        let mut all: Vec<_> = all.filter(|(name, _)| name.starts_with(&start)).collect();
        all.sort_by(|(name, one), (other_name, other)| {
            let by_place = one.bounds[0].total_cmp(&other.bounds[0]);
            by_place.then_with(|| name.cmp(other_name))
        });
        let words = |(name, on): (String, crate::Found)| {
            let place = name.trim_start_matches(&start);
            let goes = self.find(&format!("{lane} line from {place}"));
            let goes = goes.map_or("", |goes| if goes.checked { ", line" } else { ", step" });
            format!("{place}: {}{goes}", on.value)
        };
        all.into_iter().map(words).collect()
    }

    /// Press a place in a lane, as a beat and how far up.
    fn press_in(&mut self, lane: &str, (beat, up): (f32, f32), times: u32) {
        let [x, y, _, height] = self.get(&format!("{lane} points")).bounds;
        assert!((height - HIGH).abs() < 0.01);
        let (x, y) = (x + beat * BEAT, y + 36.0 - up * 32.0);
        for _ in 0..times {
            self.screen.pointer_down(x, y);
            self.screen.pointer_up(x, y);
        }
        self.screen.frame(1.0);
    }
}

const CUTOFF: &str = "Drums, Cutoff";

#[test]
fn a_setting_is_found_by_its_name_or_because_it_was_just_touched() {
    let (mut desk, rack) = desk();
    desk.click("Devices of Drums");
    desk.click("Automate Sweep 2");
    let all = [
        "Mix",
        "Voices",
        "Cutoff, Filter",
        "Resonance, Filter",
        "Attack, Envelope",
        "Release, Envelope",
    ];
    assert_eq!(desk.choices(), all);
    // The group helps as well.
    desk.letters("env re");
    assert_eq!(desk.choices(), ["Release, Envelope"]);
    desk.key(Key::Escape, PLAIN);
    // What somebody has turned in its window is what they mean.
    rack.turn(Format::Clap, "Sweep", 10, 440.0);
    desk.wait(480);
    desk.click("Automate Sweep 2");
    assert_eq!(desk.choices()[..2], ["Cutoff, Filter", "Mix"]);
    desk.key(Key::Enter, PLAIN);
    let cutoff = desk.get(CUTOFF);
    assert_eq!(
        (cutoff.role.as_str(), cutoff.value.as_str()),
        ("slider", "440 Hz")
    );
    desk.click("Automate Sweep 2");
    assert!(desk.get("Cutoff, Filter").checked, "it has one now");
    desk.key(Key::Escape, PLAIN);
    desk.click("Undo");
    assert!(desk.find(CUTOFF).is_none());
}

/// At rest it is an edit, and one step to undo however far it is pulled.
#[test]
fn a_setting_is_turned_under_its_track() {
    let (mut desk, _) = desk();
    desk.automate("cut");
    assert_eq!(desk.get(CUTOFF).value, "1.0 kHz");
    // It is 118 wide, for everything from 20 to 20,000.
    desk.pull(desk.spot(CUTOFF, 20.0), (59.0, 0.0));
    assert_eq!(desk.get(CUTOFF).value, "11.0 kHz");
    desk.click("Undo");
    assert_eq!(desk.get(CUTOFF).value, "1.0 kHz");
    // A press alone changes nothing, not even by a hair.
    desk.press(CUTOFF, 20.0, 1);
    let steps = |desk: &Desk| desk.screen.state.studio.project().controls[0].steps.clone();
    assert_eq!(steps(&desk)[0].value.to_bits(), 1_000.0_f64.to_bits());
    desk.key(Key::Up, PLAIN);
    assert_eq!(desk.get(CUTOFF).value, "1.2 kHz", "a hundredth of the way");
    desk.letters("440");
    assert_eq!(desk.get(CUTOFF).value, "440", "as it is typed");
    desk.key(Key::Enter, PLAIN);
    assert_eq!(desk.get(CUTOFF).value, "440 Hz");
    desk.press(CUTOFF, 20.0, 2);
    assert_eq!(desk.get(CUTOFF).value, "1.0 kHz", "as usual");
    // One that has steps goes from one to the next.
    desk.automate("voi");
    let voices = "Drums, Voices";
    assert_eq!(desk.get(voices).value, "1");
    desk.press(voices, 5.0, 1);
    desk.key(Key::Up, PLAIN);
    assert_eq!(desk.get(voices).value, "2");
    desk.pull(desk.spot(voices, 5.0), (118.0, 0.0));
    assert_eq!(desk.get(voices).value, "8");
}

#[test]
fn a_lane_is_drawn_with_the_mouse() {
    let (mut desk, _) = desk();
    desk.automate("res");
    let lane = "Drums, Resonance";
    desk.click("Show Arrangement");
    assert_eq!(desk.points(lane), ["1: 20%"]);
    desk.press_in(lane, (16.2, 0.75), 1);
    assert_eq!(desk.points(lane).len(), 1, "once is not enough");
    // It goes where the pointer is, and there is a line to it.
    desk.press_in(lane, (16.2, 0.75), 2);
    assert_eq!(desk.points(lane), ["1: 20%, line", "5: 75%"]);
    desk.press_in(lane, (32.0, 0.0), 2);
    assert_eq!(desk.points(lane)[1..], ["5: 75%, line", "9: 0%"]);
    desk.click(&format!("{lane} line from 5"));
    assert_eq!(desk.points(lane)[1..], ["5: 75%, step", "9: 0%"]);
    // All of it is 32 points high, and it goes one way at a time.
    let spot = |desk: &Desk, place: &str| desk.spot(&format!("{lane} at {place}"), 2.0);
    desk.pull(spot(&desk, "9"), (3.0, -16.0));
    assert_eq!(desk.points(lane)[2], "9: 50%");
    desk.pull(spot(&desk, "9"), (-8.0 * BEAT, 6.0));
    assert_eq!(desk.points(lane)[2], "7: 50%");
    desk.pull(spot(&desk, "7"), (-90.0 * BEAT, 0.0));
    let names = |desk: &Desk| desk.points(lane);
    assert_eq!(
        names(&desk)[1..],
        ["5: 75%", "5, 2: 50%"],
        "as far as the one before"
    );
    desk.click("Undo");
    for before in ["9: 50%", "9: 0%"] {
        desk.click("Undo");
        assert_eq!(desk.points(lane)[2], before, "each gesture is one step");
    }
    desk.press(&format!("{lane} at 5"), 2.0, 2);
    assert_eq!(desk.points(lane), ["1: 20%, line", "9: 0%"]);
    // Without any point it is up to the plugin again.
    desk.press(&format!("{lane} at 9"), 2.0, 2);
    desk.press(&format!("{lane} at 1"), 2.0, 2);
    assert_eq!(desk.points(lane), [""; 0]);
    desk.click(&format!("Delete lane of {lane}"));
    assert!(desk.find(&format!("{lane} points")).is_none());
    desk.click("Undo");
    assert!(desk.find(&format!("{lane} points")).is_some());
}

#[test]
fn a_lane_is_edited_from_the_keyboard() {
    let (mut desk, _) = desk();
    desk.automate("cut");
    desk.click("Show Arrangement");
    desk.press("Start", 16.0 * BEAT, 1);
    desk.press_in(CUTOFF, (60.0, 0.5), 1);
    assert!(desk.get("Drums, Cutoff points").focused);
    desk.key(Key::Enter, PLAIN);
    assert_eq!(desk.points(CUTOFF), ["1: 1.0 kHz, line", "5: 1.0 kHz"]);
    assert!(desk.get("Drums, Cutoff at 5").focused);
    desk.letters("2300");
    assert_eq!(
        desk.get("Drums, Cutoff at 5").value,
        "2300",
        "as it is typed"
    );
    desk.key(Key::Enter, PLAIN);
    assert_eq!(desk.points(CUTOFF)[1], "5: 2.3 kHz");
    let shift = Mods {
        shift: true,
        ..PLAIN
    };
    for (key, mods, expected) in [
        (Key::Up, PLAIN, "5: 2.5 kHz"),
        (Key::Down, shift, "5: 2.5 kHz"),
        (Key::Right, PLAIN, "5.2: 2.5 kHz"),
        (Key::Left, shift, "5.1.4: 2.5 kHz"),
    ] {
        desk.key(key, mods);
        assert_eq!(desk.points(CUTOFF)[1], expected);
    }
    desk.key(Key::Delete, PLAIN);
    assert_eq!(desk.points(CUTOFF), ["1: 1.0 kHz"]);
}

#[test]
fn lanes_are_put_away_and_come_back_with_a_new_one() {
    let (mut desk, _) = desk();
    desk.click("Show Arrangement");
    assert!(desk.find("Lanes of Drums").is_none(), "there are none");
    desk.automate("cut");
    desk.click("Show Arrangement");
    assert!(desk.find("Drums, Cutoff points").is_some());
    desk.click("Lanes of Drums");
    assert!(desk.find("Drums, Cutoff points").is_none());
    desk.automate("res");
    desk.click("Show Arrangement");
    assert!(desk.find("Drums, Cutoff points").is_some());
    assert!(desk.find("Drums, Resonance points").is_some());
}

/// What a hand does while the song plays goes into the lane with everything else.
#[test]
fn a_setting_is_played_by_hand_and_captured() {
    let (mut desk, _) = desk();
    desk.automate("res");
    let lane = "Drums, Resonance";
    desk.click("Play");
    for _ in 0..100 {
        desk.wait(480);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    desk.pull(desk.spot(lane, 20.0), (58.0, 0.0));
    desk.wait(24_000);
    assert_eq!(desk.get(lane).value, "69%");
    let steps = |desk: &Desk| desk.screen.state.studio.project().controls[0].steps.clone();
    assert_eq!(steps(&desk).len(), 1, "it is no edit");
    desk.wait(24_000);
    desk.click("Capture");
    desk.wait(480);
    let steps = steps(&desk);
    assert!(steps.len() > 2, "{steps:?}");
    assert!(
        steps.iter().any(|step| (step.value - 0.69).abs() < 0.01),
        "{steps:?}"
    );
}

/// Two plugins can have the same names for things.
#[test]
fn every_lane_has_a_name_of_its_own() {
    let mut song = song();
    let again = song.tracks[0].devices.last().cloned();
    song.tracks[0].devices.extend(again);
    let rack = Understudies::of(&[("Sweep", false)], &[]);
    let room = Rehearsal::default();
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack));
    let mut desk = Desk::around(studio, room, (1_200.0, 600.0));
    desk.click("Devices of Drums");
    for device in ["Automate Sweep 2", "Automate Sweep 3"] {
        desk.click(device);
        desk.letters("cut");
        desk.key(Key::Enter, PLAIN);
    }
    assert!(desk.find("Drums, Cutoff").is_some());
    assert!(desk.find("Drums, Cutoff 2").is_some());
}

#[test]
fn a_dormant_lane_shows_its_number_and_can_be_edited_without_becoming_a_switch() {
    use project::{Address, Control, Step};
    use timing::Quarters;

    let mut song = song();
    song.controls.push(Control {
        name: "Warmth".into(),
        turns: Address::new(song.tracks[0].devices[1].id, "warmth"),
        steps: vec![Step::new(Quarters::ZERO, 0.25)],
        ..Control::default()
    });
    let room = Rehearsal::default();
    let rack = Understudies::of(&[("Sweep", false)], &[]);
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack));
    let mut desk = Desk::around(studio, room, (1_200.0, 600.0));
    let lane = "Drums, Warmth";
    assert_eq!(desk.get(lane).value, "0.25 inactive");
    desk.press(lane, 20.0, 1);
    desk.key(Key::Up, PLAIN);
    assert_eq!(desk.get(lane).value, "0.26 inactive");
    desk.letters("0.625");
    desk.key(Key::Enter, PLAIN);
    assert_eq!(desk.get(lane).value, "0.625 inactive");
    desk.click("Undo");
    assert_eq!(desk.get(lane).value, "0.26 inactive");
    desk.click("Show Arrangement");
    assert!(
        desk.points(lane)
            .iter()
            .any(|point| point.contains("0.26 inactive"))
    );
}

#[test]
fn assigning_plugin_axes_names_the_new_lanes_and_uses_the_current_values() {
    let (mut d, rack) = desk();
    d.click("Devices of Drums");
    rack.turn(Format::Clap, "Sweep", 10, 440.);
    d.wait(480);
    let before = d.screen.state.studio.project().clone();
    d.click("Assign X on Sweep 2");
    d.letters("cut");
    assert_eq!(d.choices(), ["Cutoff, Filter, Add lane"]);
    d.key(Key::Enter, PLAIN);
    assert_eq!(d.get("Sweep 2 X value").value, "440 Hz");
    assert_eq!(d.get(CUTOFF).value, "440 Hz");
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
    d.click("Redo");
    d.click("Assign Y on Sweep 2");
    d.letters("voices");
    d.key(Key::Enter, PLAIN);
    let both = d.screen.state.studio.project().clone();
    assert_eq!(both.controls.len(), 2);
    let pad = "Sweep 2 XY pad";
    let [x, y, width, height] = d.get(pad).bounds;
    d.pull((x + 0.4 * width, y + 0.5 * height), (width, -height));
    assert_eq!(d.get(CUTOFF).value, d.get("Sweep 2 X value").value);
    assert_eq!(d.get("Drums, Voices").value, d.get("Sweep 2 Y value").value);
    assert_ne!(d.screen.state.studio.project(), &both);
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &both);
}

#[test]
fn a_missing_plugin_cannot_offer_axis_assignments_until_it_returns() {
    let (mut desk, rack) = desk();
    desk.click("Devices of Drums");
    let assign = "Assign X on Sweep 2";
    assert!(!desk.get(assign).disabled);
    for condition in [studio::Condition::Starting, studio::Condition::Missing] {
        rack.set(Format::Clap, "Sweep", &condition);
        desk.wait(0);
        assert!(desk.find(assign).is_none(), "{condition:?}");
    }
    rack.set(Format::Clap, "Sweep", &studio::Condition::Running);
    desk.wait(0);
    assert!(!desk.get(assign).disabled);
}

#[test]
fn leaving_a_device_mid_sweep_lets_go_of_both_automation_lanes() {
    let (mut desk, _rack) = desk();
    desk.click("Devices of Drums");
    for (axis, query) in [("X", "cut"), ("Y", "res")] {
        desk.click(&format!("Assign {axis} on Sweep 2"));
        desk.letters(query);
        desk.key(Key::Enter, PLAIN);
    }
    let before = desk.screen.state.studio.project().clone();
    for control in &before.controls {
        desk.screen.state.act(studio::Command::Mode {
            lane: control.id,
            mode: studio::Automation::Touch,
        });
    }
    desk.click("Play");
    super::until(&mut desk, |d| d.screen.state.studio.is_playing());
    desk.wait(4800);
    let [x, y, width, height] = desk.get("Sweep 2 XY pad").bounds;
    let start = (x + width * 0.3, y + height * 0.6);
    desk.screen.pointer_down(start.0, start.1);
    desk.screen
        .pointer_move(start.0 + width * 0.3, start.1 - height * 0.4);
    desk.screen.frame(0.0);
    // Check both hands while the same run is still playing. At
    // the end of the song even a stuck hand would look released.
    let hands = |desk: &Desk| [0, 1].map(|i| desk.screen.state.studio.is_held(i));
    desk.wait(12_288);
    assert_eq!(hands(&desk), [true; 2]);
    desk.screen.state.show_devices(1);
    desk.wait(0);
    desk.wait(12_288);
    assert!(desk.screen.state.studio.is_playing());
    assert_eq!(
        hands(&desk),
        [false; 2],
        "the two hands must have returned together"
    );
    desk.screen.cancel_pointer();
    desk.click("Devices of Drums");
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert_eq!(desk.get("Sweep 2 X value").value, "1.0 kHz");
    assert_eq!(desk.get("Sweep 2 Y value").value, "20%");
}
