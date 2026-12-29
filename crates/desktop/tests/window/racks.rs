//! Work only through the window. Check the song and the labels
//! that tell a player where the selected chain sits.

mod macros;
#[cfg(not(target_family = "wasm"))]
mod presets;
use crate::Desk;
use project::{
    Device, Layer, Project, Track,
    racks::{EFFECT, INSTRUMENT, NOTES},
};
use rune::{Key, Mods};

fn voice(kind: &str) -> Device {
    studio::KNOWN
        .iter()
        .find(|k| k.kind == kind)
        .expect("known")
        .device()
}

fn open(devices: Vec<Device>, size: (f32, f32)) -> Desk {
    let project = Project {
        tracks: vec![Track {
            name: "Low".into(),
            devices,
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    };
    let mut d = Desk::with(project, size);
    d.click("Devices of Low");
    d
}

fn keyboard(d: &mut Desk, key: Key) {
    d.key(key, Mods::NONE);
}

fn apply(d: &mut Desk, field: &str, text: &str) {
    d.click(field);
    d.letters(text);
    keyboard(d, Key::Enter);
    let returned = d.get(field);
    assert!(returned.focused, "{field} {returned:?}");
}

fn devices(d: &Desk) -> &[Device] {
    &d.screen.state.studio.project().tracks[0].devices
}

fn order(d: &Desk) -> Vec<&str> {
    devices(d).iter().map(|d| d.kind.as_str()).collect()
}

fn layers(d: &Desk, at: usize) -> &[Layer] {
    &devices(d)[at].rack.as_deref().expect("a rack").layers
}

#[test]
fn a_two_layer_bass_from_the_strip_has_a_quiet_voice_and_a_second_attack() {
    let mut d = open(vec![], (1050., 714.));
    d.click("Instrument");
    d.click("Bass");
    let id = devices(&d)[0].id;
    d.click("Racks");
    assert!(d.get("Group Bass 1 in rack").focused);
    keyboard(&mut d, Key::Enter);
    assert_eq!(order(&d), [INSTRUMENT, "bass"]);
    assert_eq!(devices(&d)[1].id, id);
    d.click("Add instrument chain");
    d.letters("kick");
    keyboard(&mut d, Key::Enter);
    assert_eq!(order(&d), [INSTRUMENT, "bass", "kick"]);
    apply(&mut d, "Chain name", "Hard attack");
    apply(&mut d, "Lowest velocity", "50");
    apply(&mut d, "Highest key", "72");
    apply(&mut d, "Selector start", "24");
    let layer = &layers(&d, 0)[1];
    assert_eq!(layer.velocity, [32768, 65535]);
    assert_eq!(layer.keys, [0, 72]);
    assert_eq!(layer.selector, [24, 127]);
    assert_eq!(layer.name, "Hard attack");
    let id = layer.id;
    d.click("Devices in this chain");
    assert!(d.find("Change Bass 2").is_none());
    assert!(d.find("Change Kick 3").is_some());
    d.click("New device");
    d.click("Drive");
    d.click("New device");
    d.click("Echo");
    assert_eq!(order(&d), [INSTRUMENT, "bass", "kick", "drive", "echo"]);
    assert!(
        devices(&d)[2..]
            .iter()
            .all(|device| device.layer == Some(id))
    );
    assert!(d.get("Move back Drive 4").disabled);
    d.click("Back to rack");
    d.click("Devices in chain 1 · Chain 1");
    assert!(d.find("Change Bass 2").is_some());
    assert!(d.find("Change Kick 3").is_none());
    d.click("Back to rack");
    d.click("Close racks");
    assert!(d.find("Chains of Instrument rack 1").is_some());
    let song = d.screen.state.studio.project();
    assert_eq!(
        Project::from_text(&song.to_text()).unwrap().to_text(),
        song.to_text()
    );
}

#[test]
fn an_effect_can_pass_a_whole_rack_without_becoming_its_child() {
    let a = Layer::new("Wet");
    let b = Layer::new("Room");
    let delay = voice("echo").inside(&a);
    let gate = voice("gate").inside(&b);
    let rack = Device::rack(EFFECT, vec![a, b]);
    let mut d = open(
        vec![voice("kick"), voice("drive"), rack, delay, gate],
        (1100., 702.),
    );
    assert!(d.find("Delete Echo 4").is_none());
    d.click("Move on Drive 2");
    assert_eq!(order(&d), ["kick", EFFECT, "echo", "gate", "drive"]);
    assert!(devices(&d)[4].layer.is_none());
    d.click("Move back Drive 5");
    assert_eq!(order(&d), ["kick", "drive", EFFECT, "echo", "gate"]);
    d.click("Chains of Effect rack 3");
    d.click("Devices in chain 1 · Wet");
    assert!(d.get("Move back Echo 4").disabled);
    assert!(d.get("Move on Echo 4").disabled);
    d.click("Delete Echo 4");
    assert_eq!(order(&d), ["kick", "drive", EFFECT, "gate"]);
    d.click("Add effect");
    d.click("Drive");
    assert_eq!(order(&d), ["kick", "drive", EFFECT, "drive", "gate"]);
    assert_eq!(devices(&d)[3].layer, Some(layers(&d, 2)[0].id));
}

#[test]
fn a_note_chain_can_add_a_fifth_and_leave_a_later_instrument_replaceable() {
    let mut d = open(vec![voice("bass")], (960., 650.));
    d.click("Racks");
    keyboard(&mut d, Key::Down);
    assert!(d.get("Add note rack before Bass 1").focused);
    keyboard(&mut d, Key::Enter);
    d.click("Add note chain");
    apply(&mut d, "Transpose", "7");
    assert_eq!(order(&d), [NOTES, "bass"]);
    assert_eq!(layers(&d, 0)[1].transpose, 7);
    d.click("Close racks");
    d.click("Change Bass 2");
    d.click("Kick");
    assert_eq!(order(&d), [NOTES, "kick"]);
    assert_eq!(layers(&d, 0)[1].transpose, 7);
}

fn pair() -> Vec<Device> {
    let first = Layer::new("Main");
    let second = Layer {
        keys: [42, 88],
        velocity: [32_768, u16::MAX],
        selector: [64, 127],
        ..Layer::new("Attack")
    };
    vec![
        Device::rack(INSTRUMENT, vec![first.clone(), second.clone()]),
        voice("bass").inside(&first),
        voice("bass").inside(&second),
    ]
}

#[test]
fn crossed_ranges_and_escape_keep_the_last_end_and_the_focus() {
    let mut d = open(pair(), (1064., 658.));
    d.click("Chains of Instrument rack 1");
    assert_eq!(
        d.get("Devices in chain 2 · Attack").value,
        "Keys 42–88 · Velocity 50–100% · Selector 64–127"
    );
    d.click("Edit chain 2 · Attack");
    assert_eq!(d.get("Lowest velocity").value, "50%");
    d.click("Highest key");
    d.letters("40");
    let problem = "The start cannot be higher than the end.";
    assert_eq!(d.get(problem).role, "status");
    assert!(d.get("Apply").disabled);
    keyboard(&mut d, Key::Enter);
    assert_eq!(layers(&d, 0)[1].keys, [42, 88]);
    keyboard(&mut d, Key::Escape);
    assert!(d.get("Highest key").focused);
    apply(&mut d, "Highest key", "74");
    assert_eq!(layers(&d, 0)[1].keys, [42, 74]);
    keyboard(&mut d, Key::Escape);
    assert!(d.get("Edit chain 2 · Attack").focused);
    d.key(Key::Command('z'), Mods::CMD);
    assert_eq!(layers(&d, 0)[1].keys, [42, 88]);
    assert!(d.get("Racks").focused);
    d.click("Redo");
    assert_eq!(layers(&d, 0)[1].keys, [42, 74]);
}

#[test]
fn a_chain_can_move_be_deleted_and_return_with_its_devices() {
    let mut d = open(pair(), (1064., 658.));
    d.click("Chains of Instrument rack 1");
    d.click("Edit chain 2 · Attack");
    let id = devices(&d)[2].id;
    d.click("Move back");
    assert_eq!(devices(&d)[1].id, id);
    assert_eq!(layers(&d, 0)[0].name, "Attack");
    assert!(d.get("Move back").disabled);
    d.click("Delete chain");
    assert_eq!(order(&d), [INSTRUMENT, "bass"]);
    assert_ne!(devices(&d)[1].id, id);
    assert!(d.find("Ungroup rack").is_some());
    d.key(Key::Command('z'), Mods::CMD);
    assert_eq!(devices(&d)[1].id, id);
    assert_eq!(layers(&d, 0)[0].name, "Attack");
    d.click("Redo");
    d.click("Chains of Instrument rack 1");
    d.click("Ungroup rack");
    assert_eq!(order(&d), ["bass"]);
    assert!(devices(&d)[0].layer.is_none());
}

#[test]
fn an_empty_note_path_has_no_audio_effects_and_can_grow_another_split() {
    let mut d = open(vec![voice("bass")], (1064., 640.));
    d.click("Racks");
    d.click("Add note rack before Bass 1");
    d.click("Devices in chain 1 · Chain 1");
    assert!(d.find("New device").is_none());
    assert!(d.find("Instrument").is_none());
    d.click("Add note rack");
    assert_eq!(order(&d), [NOTES, NOTES, "bass"]);
    assert_eq!(devices(&d)[1].layer, Some(layers(&d, 0)[0].id));
    d.click("Devices in chain 1 · Chain 1");
    assert!(
        d.find("Low chain · Note rack 1 · 1 Chain 1 · Note rack 2 · 1 Chain 1")
            .is_some()
    );
    d.click("Back to rack");
    d.click("Close racks");
    assert!(d.find("Chains of Note rack 2").is_some());
    assert!(d.find("Chains of Note rack 1").is_none());
    d.click("Back to rack");
    d.click("Close racks");
    assert!(d.find("Chains of Note rack 1").is_some());
    assert!(d.find("Chains of Note rack 2").is_none());
}

#[test]
fn the_sixteenth_chain_can_be_seen_edited_and_undone_in_the_smallest_window() {
    let layers: Vec<_> = (1..=16).map(|_| Layer::new("Echo")).collect();
    let rack = Device::rack(EFFECT, layers);
    let mut d = open(vec![rack], (1064., 320.));
    d.click("Chains of Effect rack 1");
    assert!(d.get("Add effect chain").disabled);
    keyboard(&mut d, Key::End);
    let last = d.get("Edit chain 16 · Echo");
    assert!(last.focused, "{last:?}");
    let [_, y, _, h] = last.bounds;
    assert!(y >= 40.0 && y + h <= 196.0, "{last:?}");
    keyboard(&mut d, Key::Enter);
    assert!(d.find("Lowest velocity").is_none());
    assert!(d.find("Highest key").is_none());
    assert!(d.find("Transpose").is_none());
    keyboard(&mut d, Key::Down);
    assert!(d.get("Chain name").focused);
    keyboard(&mut d, Key::Enter);
    d.letters("Rear echo");
    keyboard(&mut d, Key::Enter);
    assert_eq!(d.get("Chain name").value, "Rear echo");
    keyboard(&mut d, Key::Escape);
    assert!(d.get("Edit chain 16 · Rear echo").focused);
    d.key(Key::Command('z'), Mods::CMD);
    assert_eq!(
        d.screen.state.studio.project().tracks[0].devices[0]
            .rack
            .as_ref()
            .unwrap()
            .layers[15]
            .name,
        "Echo"
    );
}

#[test]
fn a_reader_turns_the_second_bass_then_the_selector_and_keeps_both_when_it_moves() {
    use crate::controls::action;
    use rune::a11y::Action;

    let mut d = open(pair(), (1160., 632.));
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 2 · Attack");
    d.click("Controls on Bass 3");
    action(&mut d, "Bass 3 Cutoff", Action::SetValue, Some(220.));
    d.click("Automate Bass 3 Cutoff");
    d.click("Close controls");
    let second = devices(&d)[2].id;
    assert_eq!(devices(&d)[2].settings["cutoff"], 220.);
    assert!(!devices(&d)[1].settings.contains_key("cutoff"));
    d.click("Back to rack");
    d.click("Close racks");
    d.click("Controls on Instrument rack 1");
    let dial = "Instrument rack 1 Selector";
    action(&mut d, dial, Action::SetValue, Some(75.));
    d.click("Automate Instrument rack 1 Selector");
    d.click("Close controls");
    d.click("Chains of Instrument rack 1");
    d.click("Edit chain 2 · Attack");
    d.click("Move back");
    d.click("Close racks");
    let steps = &d.screen.state.studio.project().controls;
    assert_eq!(devices(&d)[1].id, second);
    assert_eq!(devices(&d)[1].settings["cutoff"], 220.);
    assert_eq!(devices(&d)[0].settings["selector"], 75.);
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].turns.part, second);
    assert_eq!(steps[1].turns.part, devices(&d)[0].id);
}

#[test]
fn two_identical_plugin_instruments_have_distinct_titles_instances_and_choices() {
    use studio::{Rehearsal, Studio, Understudies};
    let song = Project {
        tracks: vec![Track {
            name: "Low".into(),
            devices: vec![voice("bass")],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    };
    let plugins = Understudies::of(&[("Voice", true), ("Silk", false)], &[]);
    let room = Rehearsal::default();
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(plugins.clone()));
    let mut d = Desk::around(studio, room, (1140., 648.));
    d.click("Devices of Low");
    d.click("Change Bass 1");
    d.click("Voice, Tests");
    let instance = devices(&d)[0].plugged().unwrap();
    d.click("Racks");
    d.click("Group Voice 1 in rack");
    d.click("Add instrument chain");
    assert!(!d.get("Voice, Tests").checked);
    assert!(d.find("Silk, Tests").is_none());
    d.click("Voice, Tests");
    apply(&mut d, "Chain name", "Attack");
    d.click("Devices in this chain");
    d.click("Open Voice 3");
    d.click("Change Voice 3");
    assert!(d.get("Voice, Tests").checked);
    keyboard(&mut d, Key::Escape);
    d.click("Back to rack");
    d.click("Devices in chain 1 · Chain 1");
    d.click("Open Voice 2");
    assert_eq!(devices(&d)[1].plugged(), Some(instance));
    assert_ne!(devices(&d)[2].plugged().unwrap(), instance);
    assert_eq!(
        plugins.shown(),
        [
            "Low, Rack 1 · 2 Attack, Voice 3",
            "Low, Rack 1 · 1 Chain 1, Voice 2"
        ]
    );
}

#[test]
fn a_refused_seventeenth_path_stays_explained_in_the_chain_list() {
    let sixteen = (0..16).map(|_| Layer::new("Path")).collect();
    let notes = Device::rack(NOTES, sixteen);
    let second = Device::rack(NOTES, vec![Layer::new("Clean")]);
    let mut d = open(vec![notes, second, voice("bass")], (1120., 660.));
    d.click("Chains of Note rack 2");
    d.click("Add note chain");
    let why = "one key can take at most 16 paths through note racks";
    assert_eq!(d.get(why).role, "status");
    assert_eq!(layers(&d, 1).len(), 1);
    d.click("Edit chain 1 · Clean");
    apply(&mut d, "Transpose", "-12");
    assert_eq!(layers(&d, 1)[0].transpose, -12);
    assert!(d.find(why).is_none());
}
