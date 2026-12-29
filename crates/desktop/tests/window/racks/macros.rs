//! Build, play and undo a rack mapping from what the window offers.
use project::{Device, Macro, Push};
use rune::{Key, Mods, a11y::Action};

use super::{devices, keyboard, open, pair};
use crate::{Desk, controls::action};

const KNOB: &str = "Macro 1 Dirt";
const SECOND: &str = "Map to Cutoff in Instrument rack 1 / 2 Attack / Bass 3";
const ROUTE: &str = "Cutoff · 0 to +600 Hz in Instrument rack 1 / 2 Attack / Bass 3";

fn low(d: &mut Desk) {
    d.click("Chains of Instrument rack 1");
    d.click("Macros");
}

fn source(d: &Desk) -> &Macro {
    &devices(d)[0].macros()[0]
}

fn bass() -> Vec<Device> {
    let mut list = pair();
    let mut knob = Macro::new("Dirt");
    knob.value = 0.5;
    knob.routes
        .push(Push::new(list[2].id, "cutoff", 0.0, 600.0));
    list[0].rack.as_mut().expect("rack").macros.push(knob);
    list
}

#[test]
fn map_only_the_second_cutoff_type_a_percent_and_keep_the_held_frequency() {
    let mut d = open(pair(), (1150., 643.));
    low(&mut d);
    assert!(d.get("Add macro").focused);
    keyboard(&mut d, Key::Enter);
    d.letters("Dirt");
    keyboard(&mut d, Key::Enter);
    assert!(d.get("Map").focused);
    keyboard(&mut d, Key::Enter);
    assert!(
        d.find("Map to Cutoff in Instrument rack 1 / 1 Main / Bass 2")
            .is_some()
    );
    d.click(SECOND);
    assert!(d.get("Push on Cutoff, At 100%, Hz").focused);
    d.letters("+0.6 kHz");
    keyboard(&mut d, Key::Enter);
    assert!(d.get(&format!("Edit mapping {ROUTE}")).focused);
    assert_eq!(source(&d).routes.len(), 1);
    let push = &source(&d).routes[0];
    assert_eq!(push.part, devices(&d)[2].id);
    assert_eq!(push.high.to_bits(), 600.0_f64.to_bits());
    keyboard(&mut d, Key::Escape);
    assert!(d.get("Map macro 1 Dirt").focused);
    action(&mut d, KNOB, Action::Focus, None);
    d.letters("50%");
    keyboard(&mut d, Key::Enter);
    assert_eq!(d.get(KNOB).value, "50%");
    assert_eq!(source(&d).value.to_bits(), 0.5_f64.to_bits());
    d.click("Close racks");
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 2 · Attack");
    d.click("Controls on Bass 3");
    let target = "Bass 3 Cutoff";
    assert_eq!(d.get(target).value, "700 Hz, Heard 1000 Hz");
    action(&mut d, target, Action::SetValue, Some(1200.));
    assert_eq!(d.get(target).value, "1200 Hz, Heard 1500 Hz");
    d.click("Automate Bass 3 Cutoff");
    let lane = &d.screen.state.studio.project().controls[0];
    assert_eq!(lane.steps[0].value.to_bits(), 1200.0_f64.to_bits());
    assert_eq!(devices(&d)[2].settings["cutoff"], 1200.0);
    assert!(!devices(&d)[1].settings.contains_key("cutoff"));
}

#[test]
fn moving_a_pushed_knob_previews_both_numbers_and_escape_restores_them() {
    let mut d = open(bass(), (1150., 643.));
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 2 · Attack");
    d.click("Controls on Bass 3");
    let target = "Bass 3 Cutoff";
    let before = d.screen.state.studio.project().clone();
    let (x, y) = d.spot(target, 15.0);
    d.screen.pointer_down(x, y);
    d.screen.pointer_move(x + 113.0, y);
    d.screen.frame(0.0);
    assert_eq!(d.get(target).value, "3680 Hz, Heard 3980 Hz");
    assert_eq!(d.screen.state.studio.project(), &before);
    d.screen.cancel_pointer();
    d.screen.frame(0.0);
    assert_eq!(d.get(target).value, "700 Hz, Heard 1000 Hz");
    assert_eq!(d.screen.state.studio.undo_name(), None);
}

#[test]
fn editing_both_mapping_ends_is_one_undo_and_a_bad_number_or_escape_changes_neither() {
    let mut d = open(bass(), (1100., 640.));
    low(&mut d);
    d.click("Map macro 1 Dirt");
    let button = format!("Edit mapping {ROUTE}");
    d.click(&button);
    d.letters("NaN");
    assert!(d.get("Apply").disabled);
    keyboard(&mut d, Key::Escape);
    assert_eq!(d.screen.state.studio.undo_name(), None);
    d.click(&button);
    d.letters("+450");
    keyboard(&mut d, Key::Enter);
    d.key(Key::Command('a'), Mods::CMD);
    d.letters("−210");
    keyboard(&mut d, Key::Enter);
    let push = &source(&d).routes[0];
    assert_eq!(push.low.to_bits(), 450.0_f64.to_bits());
    assert_eq!(push.high.to_bits(), (-210.0_f64).to_bits());
    assert_eq!(d.screen.state.studio.undo_name(), Some("Map macro"));
    d.key(Key::Command('z'), Mods::CMD);
    let push = &source(&d).routes[0];
    assert_eq!(push.low.to_bits(), 0.0_f64.to_bits());
    assert_eq!(push.high.to_bits(), 600.0_f64.to_bits());
}
#[test]
fn a_macro_drag_under_touch_returns_to_its_lane_and_keeps_the_panel_open() {
    let mut d = open(bass(), (1150., 643.));
    d.click("Controls on Instrument rack 1");
    d.click("Macros");
    let dial = "Macro 1 Dirt, automated";
    d.click("Automate Macro 1 Dirt");
    let at = "Automation for Low, Dirt";
    assert_eq!(d.get(at).value, "Latch");
    d.click(at);
    assert!(d.get("Latch on Low, Dirt").focused);
    d.click("Touch on Low, Dirt");
    keyboard(&mut d, Key::Escape);
    assert_eq!(d.get(at).value, "Touch");
    d.letter(" ");
    d.wait(12_288);
    assert!(d.screen.state.studio.is_playing());
    let original = d.screen.state.studio.project().clone();
    let (x, y) = d.spot(dial, 20.);
    d.screen.pointer_down(x, y);
    d.screen.pointer_move(x + 56.5, y);
    d.screen.frame(0.);
    d.wait(12_288);
    assert_eq!(d.get(dial).value, "75%");
    assert_eq!(d.get(dial).description, "Held");
    d.screen.pointer_up(x + 56.5, y);
    d.screen.frame(0.);
    d.wait(12_288);
    assert_eq!(d.get(dial).description, "");
    assert_eq!(d.get(dial).value, "50%");
    assert_eq!(d.screen.state.studio.project(), &original);
}

#[test]
fn the_last_knob_is_reachable_by_keyboard_in_the_smallest_window() {
    let mut list = bass();
    let knobs = &mut list[0].rack.as_mut().unwrap().macros;
    for i in 2..=8 {
        knobs.push(Macro::new(&format!("Dirt {i}")));
    }
    let mut d = open(list, (1064., 320.));
    low(&mut d);
    assert!(d.get("Add macro").disabled);
    assert!(d.get(KNOB).focused);
    for _ in 0..21 {
        keyboard(&mut d, Key::Tab);
    }
    for _ in 0..24 {
        d.screen.frame(1. / 60.);
    }
    let eighth = "Macro 8 Dirt 8";
    let found = d.get(eighth);
    assert!(found.focused, "{found:?}");
    let [_, y, _, h] = found.bounds;
    assert!(y >= 37.0 && y + h <= 196.0, "{found:?}");
    keyboard(&mut d, Key::End);
    assert_eq!(d.get(eighth).value, "100%");
    keyboard(&mut d, Key::Down);
    assert_eq!(d.get(eighth).value, "99%");
    assert_eq!(d.get(KNOB).value, "50%");
}

#[test]
fn a_missing_mapping_can_be_removed_and_undone_on_its_own() {
    let mut list = bass();
    let knob = &mut list[0].rack.as_mut().unwrap().macros[0];
    let absent = Push::new(project::Id::new(), "brightness", 0., 1.);
    knob.routes.push(absent.clone());
    let mut d = open(list, (1120., 674.));
    low(&mut d);
    d.click("Map macro 1 Dirt");
    d.click("Remove mapping Missing brightness in Mapping 2");
    assert_eq!(source(&d).routes.len(), 1);
    assert_eq!(source(&d).routes[0].part, devices(&d)[2].id);
    d.key(Key::Command('z'), Mods::CMD);
    assert_eq!(source(&d).routes[1], absent);
}

#[test]
fn a_lane_follows_the_macro_name_and_returns_with_the_macro_on_undo() {
    let mut d = open(bass(), (1120., 674.));
    low(&mut d);
    d.click("Automate Macro 1 Dirt");
    d.click("Map macro 1 Dirt");
    d.click("Rename macro");
    d.letters("Air");
    keyboard(&mut d, Key::Enter);
    keyboard(&mut d, Key::Escape);
    assert_eq!(source(&d).name, "Air");
    assert!(d.find("Automation for Low, Air").is_some());
    let before = d.screen.state.studio.project().clone();
    d.click("Map macro 1 Air");
    d.click("Delete macro");
    assert_eq!(devices(&d)[0].macros(), []);
    assert_eq!(d.screen.state.studio.project().controls, []);
    d.key(Key::Command('z'), Mods::CMD);
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn a_midi_knob_turns_the_macro_and_capture_records_its_fraction_only() {
    use studio::{Command, Midi};

    let mut d = open(bass(), (1160., 652.));
    low(&mut d);
    d.click("Automate Macro 1 Dirt");
    let id = source(&d).id;
    let midi = d.screen.state.studio.controller();
    let cc = |value| Midi::Control {
        channel: 1,
        number: 19,
        value,
    };
    d.screen
        .state
        .act(Command::Learn(Some(project::Does::Turn(0))));
    midi.say(cc(0));
    d.wait(0);
    d.letter(" ");
    d.wait(12_288);
    assert!(d.screen.state.studio.is_playing());
    for v in [4, 64, 127] {
        midi.say(cc(v));
        d.wait(6144);
        d.wait(6144);
    }
    assert_eq!(d.get("Macro 1 Dirt, automated").value, "100%");
    d.click("Close racks");
    d.click("Stop");
    d.wait(12_288);
    d.click("Capture");
    let studio = &d.screen.state.studio;
    assert_eq!(studio.undo_name(), Some("Capture"));
    let saved = project::Project::from_text(&studio.project().to_text()).unwrap();
    assert_eq!(saved.controls.len(), 1);
    assert_eq!(saved.controls[0].turns, project::Address::new(id, "amount"));
    // A latch belongs to the hand until Stop. The point closing
    // the take puts the old lane back, also when saved and opened.
    let steps = &saved.controls[0].steps;
    let points: Vec<_> = steps.iter().map(|s| s.value.to_bits()).collect();
    assert_eq!(
        points,
        [0.5_f64, 0.5, 4.0 / 127.0, 64.0 / 127.0, 1.0, 0.5].map(f64::to_bits)
    );
    assert!(steps[4].at < steps[5].at);
    assert_eq!(
        saved.macro_knob(id).unwrap().routes[0].part,
        devices(&d)[2].id
    );
    assert!(!saved.tracks[0].devices[2].settings.contains_key("cutoff"));
}

#[test]
fn from_an_outer_knob_to_an_inner_one_to_bass_in_percent_and_hertz() {
    let mut list = bass();
    let layer = project::Layer::new("Pair");
    list[0].layer = Some(layer.id);
    let child = list[0].macros()[0].id;
    let mut parent = Device::rack(project::racks::INSTRUMENT, vec![layer]);
    let mut power = Macro::new("Power");
    power.value = 0.5;
    parent.rack.as_mut().unwrap().macros.push(power);
    list.insert(0, parent);
    let mut d = open(list, (1220., 810.));
    low(&mut d);
    d.click("Map macro 1 Power");
    d.click("Map");
    assert!(
        d.find("Map to Macro 1 Power in Instrument rack 1")
            .is_none()
    );
    d.click("Map to Macro 1 Dirt in Instrument rack 1 / 1 Pair / Instrument rack 2");
    d.letters("+50%");
    keyboard(&mut d, Key::Enter);
    let push = &source(&d).routes[0];
    assert_eq!(push.part, child);
    assert_eq!(push.high.to_bits(), 0.5_f64.to_bits());
    d.click("Close racks");
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 1 · Pair");
    d.click("Chains of Instrument rack 2");
    d.click("Macros");
    assert_eq!(d.get(KNOB).value, "50%, Heard 75%");
    d.click("Automate Macro 1 Dirt");
    let dial = "Macro 1 Dirt, automated";
    assert_eq!(d.get(dial).value, "50%, Heard 75%");
    let lane = &d.screen.state.studio.project().controls[0];
    assert_eq!(lane.turns.part, child);
    assert_eq!(lane.steps[0].value.to_bits(), 0.5_f64.to_bits());
    d.click("Back");
    d.click("Devices in chain 2 · Attack");
    d.click("Controls on Bass 4");
    assert_eq!(d.get("Bass 4 Cutoff").value, "700 Hz, Heard 1150 Hz");
}

#[test]
fn a_held_switch_can_be_off_and_the_sound_on_at_the_same_time() {
    let mut list = bass();
    let hard = &list[0].rack.as_deref().unwrap().layers[1];
    let effect = super::voice("drive").inside(hard);
    let switch = Push::new(effect.id, "oversampling", 0., 1.);
    list[0].rack.as_mut().unwrap().macros[0].routes.push(switch);
    list.push(effect);
    let mut d = open(list, (1150., 643.));
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 2 · Attack");
    d.click("Controls on Drive 4");
    let dial = "Drive 4 Oversampling";
    let before = d.get(dial);
    assert!(!before.checked);
    assert_eq!(before.value, "Off, Heard On");
    d.click(dial);
    let after = d.get(dial);
    assert!(after.checked);
    assert_eq!(after.value, "On, Heard On");
    assert_eq!(devices(&d)[3].settings["oversampling"], 1.0);
}

#[test]
fn removing_a_mapping_leaves_the_cutoff_and_its_lane_alone() {
    let mut list = bass();
    list[2].settings.insert("cutoff".into(), 1200.0.into());
    let mut d = open(list, (1150., 643.));
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 2 · Attack");
    d.click("Controls on Bass 3");
    d.click("Automate Bass 3 Cutoff");
    d.click("Close controls");
    let lane = d.screen.state.studio.project().controls[0].clone();
    d.click("Back to rack");
    d.click("Macros");
    d.click("Map macro 1 Dirt");
    d.click(&format!("Remove mapping {ROUTE}"));
    assert_eq!(source(&d).routes, []);
    assert_eq!(devices(&d)[2].settings["cutoff"], 1200.0);
    assert_eq!(d.screen.state.studio.project().controls, [lane]);
    d.click("Back");
    d.click("Back");
    d.click("Devices in chain 2 · Attack");
    d.click("Controls on Bass 3");
    assert_eq!(d.get("Bass 3 Cutoff, automated").value, "1200 Hz");
}
