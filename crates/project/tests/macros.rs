//! The player owns the knob. A macro changes what is heard.
use project::{
    Address, Chain, Control, Device, Edit, Id, Layer, Macro, MacroEdit as Change, Project, Push,
    Settings, Step, Track, Within,
    macros::{Binding, FIRST},
    racks::{EFFECT, INSTRUMENT},
};
use serde_json::{Value, json};
use timing::Quarters;

fn rack(kind: &str, layer: &Layer, macros: Vec<Macro>) -> Device {
    let mut d = Device::rack(kind, vec![layer.clone()]);
    d.rack.as_mut().expect("new rack").macros = macros;
    d
}

fn song(devices: Vec<Device>) -> Project {
    Project {
        tracks: vec![Track {
            name: "Low".into(),
            devices,
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    }
}

fn bass() -> Project {
    let layer = Layer::new("Sub");
    let voice = Device::new("bass", Settings::new()).inside(&layer);
    let mut dirt = Macro::new("Dirt");
    dirt.value = 0.5;
    dirt.routes.push(Push::new(voice.id, "cutoff", 0.0, 600.0));
    let mut trim = Macro::new("Trim");
    trim.routes
        .push(Push::new(voice.id, "cutoff", -50.0, -50.0));
    let main = rack(INSTRUMENT, &layer, vec![dirt, trim]);
    song(vec![main, voice])
}

fn target(song: &Project, at: usize) -> Binding {
    song.macro_plan()
        .expect("ready")
        .devices
        .into_iter()
        .find(|d| d.slot == at)
        .expect("target")
}

fn result(binding: &mut Binding) -> Vec<(u32, f64)> {
    let mut events = vec![];
    binding.program.resolve(|n, v| events.push((n, v)));
    events
}

fn map(song: &mut Project, edit: Change) {
    song.try_apply(&Edit::Macro(edit)).expect("macro edit");
}

fn source(song: &Project, slot: usize) -> &Macro {
    &song.tracks[0].devices[0].macros()[slot]
}

#[test]
fn the_cutoff_holds_1200_hears_1450_and_is_limited_after_both_pushes() {
    let mut song = bass();
    let mut d = target(&song, 1);
    assert_eq!(d.sources, [source(&song, 0).id, source(&song, 1).id]);
    let cutoff = project::parameter::CUTOFF.id;
    d.program.set(cutoff, 1200.0);
    assert_eq!(
        result(&mut d).into_iter().find(|&(n, _)| n == cutoff),
        Some((cutoff, 1450.))
    );
    d.program.set(cutoff, 1000.);
    assert_eq!(result(&mut d), [(cutoff, 1250.)]);
    d.program.set(FIRST, 0.8);
    assert_eq!(result(&mut d), [(cutoff, 1430.)]);
    d.program.set(FIRST, 0.8);
    assert_eq!(result(&mut d), Vec::<(u32, f64)>::new());
    for (index, amount) in [200., -300.].into_iter().enumerate() {
        let knob = source(&song, index);
        let mut push = knob.routes[0].clone();
        push.low = amount;
        push.high = amount;
        let edit = Change::Route {
            source: knob.id,
            push,
        };
        map(&mut song, edit);
    }
    let mut d = target(&song, 1);
    d.program.set(cutoff, 5900.);
    assert_eq!(
        result(&mut d).into_iter().find(|&(n, _)| n == cutoff),
        Some((cutoff, 5800.))
    );
}

#[test]
fn the_selector_rounds_once_before_a_strike() {
    let mut song = bass();
    let rack = song.tracks[0].devices[0].id;
    for at in 0..2 {
        let source = source(&song, at).id;
        let push = Push::new(rack, "selector", 0.3, 0.3);
        map(&mut song, Change::Route { source, push });
    }
    let mut d = target(&song, 0);
    d.program.set(0, 63.);
    assert_eq!(result(&mut d), [(0, 64.)]);
}

#[test]
fn a_macro_affecting_an_inner_macro_reaches_the_knob_once() {
    let song = nested();
    let mut d = target(&song, 2);
    assert_eq!(
        d.sources,
        [
            source(&song, 0).id,
            song.tracks[0].devices[1].macros()[0].id
        ]
    );
    // Inner 0.25 + 0.25 = 0.5. Drive 2.5 + 0.5 + 1 = 4.
    assert_eq!(
        result(&mut d).into_iter().find(|&(n, _)| n == 1),
        Some((1, 4.))
    );
    // Outer 1. Inner 0.25 + 1 limited to 1. Drive 2.5 + 2 + 0.
    d.program.set(FIRST, 1.);
    assert_eq!(result(&mut d), [(1, 4.5)]);
    d.program.set(FIRST, 0.);
    assert_eq!(result(&mut d), [(1, 4.)]);
}

fn nested() -> Project {
    let a = Layer::new("Wet");
    let b = Layer::new("Sub");
    let drive = Device::new("drive", Settings::new()).inside(&b);
    let mut inner = Macro::new("Grit");
    inner.value = 0.25;
    inner.routes.push(Push::new(drive.id, "drive", 2., 0.));
    let mut outer = Macro::new("Dirt");
    outer.value = 0.25;
    outer.routes.push(Push::new(inner.id, "amount", 0., 1.));
    outer.routes.push(Push::new(drive.id, "drive", 0., 2.));
    let child = rack(EFFECT, &b, vec![inner]).inside(&a);
    let parent = rack(EFFECT, &a, vec![outer]);
    song(vec![parent, child, drive])
}

fn lane(id: Id) -> Control {
    Control {
        name: "Dirt".into(),
        turns: Address::new(id, "amount"),
        steps: vec![Step::new(Quarters::whole(1), 0.75)],
        ..Control::default()
    }
}

#[test]
fn a_lane_and_a_base_have_one_address_through_save_and_recovery() {
    let mut song = bass();
    let id = source(&song, 0).id;
    song.controls.push(lane(id));
    assert_eq!(song.part_at(id), Some((0, Within::Macro(0, 0))));
    assert_eq!(song.parts_at()[&id], (0, Within::Macro(0, 0)));
    let first = song.tracks[0].devices[0].clone();
    song.apply(&Edit::set(id, "amount", 0.125));
    map(
        &mut song,
        Change::Name {
            source: id,
            name: "Punch".into(),
        },
    );
    assert!(first.wired_like(&song.tracks[0].devices[0]));
    assert_eq!(song.macro_knob(id).unwrap().name, "Punch");
    let mut doc: Value = serde_json::from_str(&song.to_text()).unwrap();
    let needs = doc["needs"].as_array().unwrap();
    assert!(needs.contains(&json!("macros")));
    let knob = &mut doc["tracks"][0]["devices"][0]["rack"]["macros"][0];
    knob["future"] = json!(true);
    knob["routes"][0]["curve"] = json!([1, 2]);
    let saved = Project::from_text(&doc.to_string()).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&saved.to_text()).unwrap(),
        doc
    );
    let control = &saved.controls[0];
    assert_eq!(saved.control_at(control, Quarters::ZERO), Some(0.125));
    assert_eq!(saved.control_at(control, Quarters::whole(1)), Some(0.75));
    let mut earlier = saved.clone();
    earlier.controls.clear();
    earlier.tracks[0].devices.remove(0);
    earlier.tracks[0].devices[0].layer = None;
    earlier.include_destinations(&saved);
    assert_eq!(earlier, saved);
}

#[test]
fn recovering_a_second_rack_points_to_its_own_copy_of_the_shared_instrument() {
    let mut original = bass();
    let mut changed = original.clone();
    let old = source(&original, 0).id;
    original.controls.push(lane(old));
    let rack = changed.tracks[0].devices[0].rack.as_mut().unwrap();
    rack.macros.remove(0);
    let new = rack.macros[0].id;
    // This is a new gesture target as well as a new configuration.
    rack.macros[0].id = Id::new();
    let new_id = rack.macros[0].id;
    changed.controls.push(lane(new_id));
    let target = changed.tracks[0].devices[1].id;
    original.include_destinations(&changed);
    assert_eq!(original.tracks.len(), 2);
    assert!(original.tracks[1].mix.muted);
    let copy = &original.tracks[1].devices;
    assert_ne!(copy[1].id, target);
    assert_eq!(copy[0].macros()[0].routes[0].part, copy[1].id);
    assert_eq!(original.macro_knob(old).unwrap().routes[0].part, target);
    assert!(original.macro_knob(new).is_some());
    assert_eq!(original.part_at(new_id), Some((1, Within::Macro(0, 0))));
    assert_eq!(original.controls[1].turns.part, new_id);
    assert_eq!(Project::from_text(&original.to_text()).unwrap(), original);
}

#[test]
fn deleting_either_end_clears_routes_and_lanes_but_keeps_the_held_knob() {
    let mut song = nested();
    let outer = source(&song, 0).id;
    let inner = song.tracks[0].devices[1].macros()[0].id;
    let d = song.tracks[0].devices[2].id;
    song.apply(&Edit::set(d, "drive", 1.25));
    song.controls = vec![lane(outer), lane(inner)];
    let before = song.clone();
    map(&mut song, Change::Remove(inner));
    assert_eq!(song.controls.len(), 1);
    assert_eq!(source(&song, 0).routes.len(), 1);
    assert_eq!(source(&song, 0).routes[0].part, d);
    assert_eq!(song.device(d).unwrap().settings["drive"], 1.25);
    map(&mut song, Change::Remove(outer));
    assert_eq!(song.controls.len(), 0);
    assert_eq!(song.device(d).unwrap().settings["drive"], 1.25);
    let mut song = before;
    song.try_apply(&Edit::Chain {
        track: 0,
        change: Chain::Remove(1),
    })
    .unwrap();
    assert_eq!(song.controls.len(), 1);
    assert_eq!(source(&song, 0).routes.len(), 0);
    song.try_apply(&Edit::Chain {
        track: 0,
        change: Chain::Remove(0),
    })
    .unwrap();
    assert_eq!(song.controls.len(), 0);
    assert!(!song.to_text().contains("macros"));
}

#[test]
fn a_cycle_a_sideways_push_and_a_duplicate_id_are_refused_as_a_whole() {
    let mut song = nested();
    let outer = source(&song, 0).id;
    let inner = song.tracks[0].devices[1].macros()[0].id;
    let d = song.tracks[0].devices[2].id;
    let after = Device::new("drive", Settings::new());
    let outside = after.id;
    song.tracks[0].devices.push(after);
    let original = song.clone();
    let bad_id = Push {
        id: outer,
        ..Push::new(d, "oversampling", 0., 1.)
    };
    for (source, push) in [
        (inner, Push::new(outer, "amount", 0., 1.)),
        (outer, Push::new(outer, "amount", 0., 1.)),
        (outer, Push::new(outside, "drive", 0., 1.)),
        (outer, Push::new(d, "drive", 2., 3.)),
        (outer, Push::new(d, "oversampling", 0., f64::NAN)),
        (outer, Push::new(d, "oversampling", 0., 1_000_001.)),
        (outer, Push::new(Id::new(), "cutoff", 0., 1.)),
        (outer, bad_id),
    ] {
        assert!(
            song.try_apply(&Edit::Macro(Change::Route { source, push }))
                .is_err()
        );
        assert_eq!(song, original);
    }
    let mut doc: Value = serde_json::from_str(&original.to_text()).unwrap();
    let push = &mut doc["tracks"][0]["devices"][1]["rack"]["macros"][0]["routes"][0];
    push["part"] = json!(outer);
    push["what"] = json!("amount");
    Project::from_text(&doc.to_string()).unwrap_err();
}

#[test]
fn missing_destinations_are_saved_but_no_other_knob_takes_their_place() {
    let mut song = bass();
    let m = &mut song.tracks[0].devices[0].rack.as_mut().unwrap().macros;
    let absent = Push::new(Id::new(), "cutoff", 0., 900.);
    let id = absent.id;
    m[0].routes[0] = absent;
    m[1].routes[0].what = "later".into();
    let other = m[1].routes[0].id;
    let saved = Project::from_text(&song.to_text()).unwrap();
    assert_eq!(song, saved);
    let plan = saved.macro_plan().unwrap();
    assert_eq!(plan.missing, [id, other]);
    assert_eq!(plan.devices.len(), 0);
}

fn full(count: usize, targets: usize) -> Vec<Device> {
    let layer = Layer::new("Effects");
    let devices: Vec<_> = (0..targets)
        .map(|_| Device::new("drive", Settings::new()).inside(&layer))
        .collect();
    let sources = (0..count)
        .map(|_| {
            let mut knob = Macro::new("Gain");
            knob.routes = devices
                .iter()
                .map(|d| Push::new(d.id, "drive", 0.0, 1.0))
                .collect();
            knob
        })
        .collect();
    std::iter::once(rack(EFFECT, &layer, sources))
        .chain(devices)
        .collect()
}

#[test]
fn the_limits_are_on_a_rack_a_knob_and_the_whole_graph() {
    let mut two = full(8, 16);
    two.extend(full(8, 16));
    let project = song(two.clone());
    let plan = project.macro_plan().unwrap();
    assert_eq!(plan.devices.len(), 32);
    assert!(
        plan.devices
            .iter()
            .all(|binding| binding.sources.len() == 8)
    );
    two.extend(full(1, 1));
    for (bad, why) in [
        (full(9, 1), "a rack has room for eight macros"),
        (full(1, 17), "map one macro to at most 16 controls"),
        (
            two,
            "the song can send at most 256 macro signals to devices",
        ),
    ] {
        let bad = song(bad);
        assert_eq!(bad.macro_plan().unwrap_err(), why);
        Project::from_text(&bad.to_text()).unwrap_err();
    }
}

#[test]
fn the_source_budget_counts_an_outer_push_reaching_a_knob_indirectly() {
    let mut family = full(1, 1);
    let inner = family[0].macros()[0].id;
    for count in [8, 7] {
        let layer = Layer::new("Dry");
        let macros = (0..count)
            .map(|_| {
                let mut m = Macro::new("Up");
                m.routes.push(Push::new(inner, "amount", 0., 0.25));
                m
            })
            .collect();
        let outer = rack(EFFECT, &layer, macros);
        family[0].layer = Some(layer.id);
        family.insert(0, outer);
    }
    let mut song = song(family);
    let plan = song.macro_plan().unwrap();
    assert_eq!(plan.devices[0].sources.len(), 16);
    let id = song.tracks[0].devices[0].id;
    map(
        &mut song,
        Change::Add {
            rack: id,
            name: "Last".into(),
        },
    );
    let before = song.clone();
    let source = source(&song, 7).id;
    let route = Edit::Macro(Change::Route {
        source,
        push: Push::new(inner, "amount", 0., 0.1),
    });
    assert_eq!(
        song.try_apply(&route),
        Err("at most 16 macros can reach one device")
    );
    assert_eq!(song, before);
}

#[test]
fn the_two_readings_agree_with_the_independent_arithmetic_in_the_sound_tests() {
    let song = nested();
    let devices = &song.tracks[0].devices;
    let id = devices[0].macros()[0].id;
    let inner = devices[1].macros()[0].id;
    let drive = devices[2].id;
    let at = song.heard_controls(|_, _| None);
    assert_eq!(at.len(), 2);
    assert_eq!(at[&(inner, 0)].to_bits(), 0.5_f64.to_bits());
    assert_eq!(at[&(drive, 1)].to_bits(), 4.0_f64.to_bits());
    let next = song.heard_controls(|part, _| (part == id).then_some(1.0));
    assert_eq!(next[&(inner, 0)].to_bits(), 1.0_f64.to_bits());
    assert_eq!(next[&(drive, 1)].to_bits(), 4.5_f64.to_bits());
}

#[test]
fn renaming_a_macro_follows_the_default_lane_name_but_keeps_a_custom_one() {
    let mut p = bass();
    let id = source(&p, 0).id;
    p.controls.push(lane(id));
    let name = |what: &str| Change::Name {
        source: id,
        name: what.into(),
    };
    map(&mut p, name("Air"));
    assert_eq!(p.controls[0].name, "Air");
    p.controls[0].name = "First verse".into();
    map(&mut p, name("Bloom"));
    let reopened = Project::from_text(&p.to_text()).unwrap();
    assert_eq!(reopened.controls[0].name, "First verse");
    assert_eq!(reopened.macro_knob(id).unwrap().name, "Bloom");
}
