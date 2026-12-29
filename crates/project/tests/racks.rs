//! Stable names inside parallel chains. A damaged parent cannot
//! leave its children in the main signal path.

use project::{
    Address, Chain, Control, Device, Edit, Id, Layer, Project, Settings, Track,
    parameter::SELECTOR,
    racks::{EFFECT, INSTRUMENT, NOTES},
};
use serde_json::{Value, json};

fn one(kind: &str) -> Device {
    Device::new(kind, Settings::new())
}

fn song(devices: Vec<Device>) -> Project {
    Project {
        tracks: vec![Track {
            devices,
            ..Track::default()
        }]
        .into_iter()
        .collect(),
        ..Project::default()
    }
}

fn bass() -> Project {
    let soft = Layer {
        keys: [30, 60],
        velocity: [1, 32_767],
        ..Layer::new("Soft")
    };
    let hard = Layer {
        velocity: [32_768, 65_535],
        ..Layer::new("Hard")
    };
    let wet = Layer {
        selector: [64, 127],
        ..Layer::new("Echo")
    };
    let dry = Layer::new("Dry");
    let mut root = Device::rack(INSTRUMENT, vec![soft.clone(), hard.clone()]);
    root.settings.insert("selector".into(), 64.into());
    song(vec![
        root,
        one("bass").inside(&soft),
        one("kick").inside(&hard),
        Device::rack(EFFECT, vec![dry, wet.clone()]).inside(&hard),
        one("drive").inside(&wet),
        one("echo").inside(&wet),
        one("gate"),
    ])
}

fn edit(change: Chain) -> Edit {
    Edit::Chain { track: 0, change }
}

#[test]
fn the_join_skips_a_family_but_addresses_still_reach_each_knob() {
    let song = bass();
    let devices = &song.tracks[0].devices;
    let layout = song.tracks[0].layout(false).unwrap();
    assert_eq!(layout.after_instrument, 6);
    assert_eq!(layout.children(0..7).collect::<Vec<_>>(), [0, 6]);
    assert_eq!(layout.devices[0].chains, [1..2, 2..6]);
    assert_eq!(layout.devices[3].chains, [4..4, 4..6]);
    assert_eq!(layout.children(2..6).collect::<Vec<_>>(), [2, 3]);
    for (slot, device) in devices.iter().enumerate() {
        assert_eq!(song.device_at(device.id), Some((0, slot)));
        assert_eq!(layout.devices[slot].instrument, slot <= 2);
    }
    let mut turned = song.clone();
    turned.apply(&Edit::set(devices[3].id, "selector", 31));
    assert_eq!(turned.tracks[0].devices[0].settings["selector"], 64);
    assert_eq!(turned.tracks[0].devices[3].settings["selector"], 31.0);
    assert!(devices[3].wired_like(&turned.tracks[0].devices[3]));
    assert!(devices[3].parameter("selector").is_some());
    for (value, expected) in [
        (-1., 0.0_f64),
        (0.5, 1.),
        (63.499, 63.),
        (126.5, 127.),
        (300., 127.),
    ] {
        assert_eq!(SELECTOR.limited(value).to_bits(), expected.to_bits());
    }
}

#[test]
fn a_song_requires_racks_and_carries_unknown_fields_at_each_level() {
    let song = bass();
    let mut doc: Value = serde_json::from_str(&song.to_text()).unwrap();
    assert!(doc["needs"].as_array().unwrap().contains(&json!("racks")));
    let devices = &mut doc["tracks"][0]["devices"];
    assert_eq!(devices[4]["layer"], devices[3]["rack"]["layers"][1]["id"]);
    assert_eq!(devices[3]["layer"], devices[0]["rack"]["layers"][1]["id"]);
    devices[0]["rack"]["extra"] = json!(["ahead", 2]);
    devices[3]["rack"]["layers"][0]["other"] = json!({"in": 5});
    devices[5]["unknown"] = json!(9);
    devices[2]["kind"] = json!("a missing synth");
    let reopened = Project::from_text(&doc.to_string()).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&reopened.to_text()).unwrap(),
        doc
    );
    assert_eq!(Project::from_text(&song.to_text()).unwrap(), song);
    assert!(!song.to_text().contains("node"));
    let plain = Project::default().to_text();
    assert!(!plain.contains(r#""racks""#));
}

#[test]
fn even_a_repair_never_puts_a_child_on_the_main_signal_path() {
    let original: Value = serde_json::from_str(&bass().to_text()).unwrap();
    let root = &original["tracks"][0]["devices"][0];
    for (place, value) in [
        (
            "/0/rack/layers/0/id",
            root["rack"]["layers"][1]["id"].clone(),
        ),
        ("/0/rack/layers/0/id", root["id"].clone()),
        ("/0/rack/layers/0/name", json!("two\nlines")),
        ("/0/rack/layers/0/keys", json!([0, 128])),
        ("/0/rack/layers/0/selector", json!([70, 69])),
        ("/0/rack/layers/0/velocity", json!([0, 65536])),
        ("/0/rack/layers/0/velocity", json!([44000, 43999])),
        ("/0/rack/layers/1/transpose", json!(2)),
        ("/0/rack/layers", json!([])),
        ("/3/rack/layers/0/keys", json!([3, 4])),
        ("/3/rack", json!(false)),
        ("/3/layer", json!(null)),
        ("/3/layer", json!("not an id")),
        ("/4/layer", json!(Id::new())),
        ("/5/layer", root["rack"]["layers"][0]["id"].clone()),
        ("/4/kind", json!("kick")),
        ("/1/kind", json!("drive")),
        ("/1/kind", json!("note rack")),
        ("/1/kind", json!("instrument rack")),
    ] {
        let mut doc = original.clone();
        *doc["tracks"][0]["devices"].pointer_mut(place).unwrap() = value.clone();
        assert!(
            Project::read(&doc.to_string()).is_err(),
            "{place} = {value}"
        );
    }
    let mut doc = original;
    let devices = &mut doc["tracks"][0]["devices"];
    devices[5]["id"] = devices[4]["id"].clone();
    let repaired = Project::read(&doc.to_string()).unwrap().project;
    assert_ne!(
        repaired.tracks[0].devices[4].id,
        repaired.tracks[0].devices[5].id
    );
}

#[test]
fn deleting_or_replacing_a_whole_rack_takes_just_its_own_lanes() {
    let mut original = bass();
    for i in [0, 1, 3, 4, 6] {
        let part = &original.tracks[0].devices[i];
        let key = part.parameters()[0].key;
        original.controls.push(Control {
            turns: Address::new(part.id, key),
            ..Control::default()
        });
    }
    let mut damaged = original.clone();
    for change in [
        Chain::Remove(2),
        Chain::Remove(1),
        Chain::Move { from: 1, to: 6 },
    ] {
        assert!(damaged.try_apply(&edit(change)).is_err());
        assert_eq!(damaged, original);
    }
    for change in [
        Chain::Remove(3),
        Chain::Replace {
            at: 3,
            device: one("drive"),
        },
    ] {
        let mut song = original.clone();
        song.try_apply(&edit(change)).unwrap();
        for at in [3, 4, 5] {
            assert!(song.device(original.tracks[0].devices[at].id).is_none());
        }
        assert_eq!(song.controls.len(), 3);
        assert_eq!(song.controls[2], original.controls[4]);
        assert_eq!(Project::from_text(&song.to_text()).unwrap(), song);
    }
    original.try_apply(&edit(Chain::Remove(0))).unwrap();
    assert_eq!(original.tracks[0].devices.len(), 1);
    assert_eq!(original.controls.len(), 1);
    assert_eq!(
        original.controls[0].turns.part,
        original.tracks[0].devices[0].id
    );
}

fn nested(depth: usize, voices: usize) -> Track {
    let mut track = Track::default();
    let mut parent = None;
    for _ in 0..depth {
        let next = Layer::new("Inside");
        let mut header = Device::rack(INSTRUMENT, vec![next.clone()]);
        header.layer = parent;
        track.devices.push(header);
        parent = Some(next.id);
    }
    let layers: Vec<_> = (0..voices.div_ceil(16))
        .map(|_| Layer::new("Group"))
        .collect();
    let mut header = Device::rack(INSTRUMENT, layers.clone());
    header.layer = parent;
    track.devices.push(header);
    for (index, layer) in layers.iter().enumerate() {
        let count = (voices - index * 16).min(16);
        let children: Vec<_> = (0..count).map(|_| Layer::new("Voice")).collect();
        track
            .devices
            .push(Device::rack(INSTRUMENT, children.clone()).inside(layer));
        track
            .devices
            .extend(children.iter().map(|child| one("bass").inside(child)));
    }
    track
}

#[test]
fn bound_depth_voices_and_the_product_of_sequential_note_splits() {
    nested(6, 32).layout(false).unwrap();
    nested(7, 32).layout(false).unwrap_err();
    nested(6, 33).layout(false).unwrap_err();
    nested(1, 2).layout(true).unwrap_err();
    let notes = |n| Device::rack(NOTES, (0..n).map(|_| Layer::new("Chord")).collect());
    for (a, b, plays) in [(1, 16, true), (4, 4, true), (4, 5, false), (17, 1, false)] {
        let project = song(vec![notes(a), notes(b), one("bass")]);
        assert_eq!(project.tracks[0].layout(false).is_ok(), plays);
        assert_eq!(Project::from_text(&project.to_text()).is_ok(), plays);
    }
    let dry = Device::rack(EFFECT, vec![Layer::new("Dry")]);
    let song = song(vec![notes(2), dry]);
    song.tracks[0].layout(false).unwrap_err();
}

#[test]
fn a_bounce_takes_the_note_rack_both_layers_and_their_effects_once() {
    let mut song = bass();
    let devices = &mut song.tracks[0].devices;
    let layer = devices[2].layer;
    devices[2] = Device::plugin(project::Format::Clap, "instrument", "Attack", true);
    devices[2].layer = layer;
    let layer = devices[4].layer;
    devices[4] = Device::plugin(project::Format::Vst3, "effect", "Dirt", false);
    devices[4].layer = layer;
    devices.push(Device::plugin(
        project::Format::Vst3,
        "outside",
        "Tail",
        false,
    ));
    devices.insert(0, Device::rack(NOTES, vec![Layer::new("Chord")]));
    let beat = timing::Quarters::whole(1);
    song.clips.push(project::Clip {
        length: beat,
        numbers: 1,
        notes: vec![project::Note {
            key: 60,
            length: beat,
            number: 1,
            ..project::Note::default()
        }],
        ..project::Clip::default()
    });
    let placed = project::Placement {
        length: beat,
        ..project::Placement::default()
    };
    song.tracks[0].placements.push(placed);
    for (i, key) in [
        (0, "selector"),
        (1, "selector"),
        (2, "cutoff"),
        (4, "selector"),
        (6, "feedback"),
        (7, "depth"),
    ] {
        let id = song.tracks[0].devices[i].id;
        song.controls.push(Control {
            turns: Address::new(id, key),
            ..Control::default()
        });
    }
    song.plug_in(&mut 6);
    let plan = song.bounce(&[(0, placed)], 48_000).unwrap();
    assert_eq!(plan.plugins().collect::<Vec<_>>(), [6, 7]);
    let source = plan.sources().next().unwrap().unwrap().project;
    assert_eq!(source.tracks[0].devices, song.tracks[0].devices[..7]);
    assert_eq!(source.controls, song.controls[..5]);
    let mut key = one("ducker");
    key.settings.insert("by".into(), 1.into());
    key.layer = layer;
    song.tracks[0].devices.insert(6, key);
    song.tracks.push(Track::default());
    song.bounce(&[(0, placed)], 48_000).unwrap_err();
}

fn lane(device: &Device, key: &str) -> Control {
    Control {
        turns: Address::new(device.id, key),
        steps: vec![project::Step::new(timing::Quarters::whole(2), 50.0)],
        ..Control::default()
    }
}

#[test]
fn the_recovery_copy_brings_a_new_lane_with_the_whole_rack() {
    let mut current = bass();
    let devices = &current.tracks[0].devices;
    current.controls = vec![lane(&devices[4], "drive"), lane(&devices[3], "selector")];
    let mut held = current.clone();
    let mut plain = devices[1].clone();
    plain.layer = None;
    held.tracks[0].devices = vec![plain, devices[6].clone()];
    held.controls = vec![lane(&devices[1], "cutoff")];
    let earlier = held.controls.clone();
    held.include_destinations(&current);
    held.include_destinations(&current);
    assert_eq!(held.tracks.len(), 1);
    assert_eq!(held.tracks[0].devices, current.tracks[0].devices);
    assert_eq!(held.controls[0], earlier[0]);
    assert_eq!(held.controls[1..], current.controls);
    assert_eq!(Project::from_text(&held.to_text()).unwrap(), held);
}

#[test]
fn two_performed_instruments_can_both_be_recovered_without_sounding_together() {
    let mut held = bass();
    held.controls
        .push(lane(&held.tracks[0].devices[1], "cutoff"));
    let mut current = held.clone();
    let mut new = one("kick");
    new.layer = current.tracks[0].devices[1].layer;
    current.controls = vec![lane(&new, "pitch")];
    current.tracks[0].devices[1] = new.clone();
    let original = held.clone();
    held.include_destinations(&current);
    held.include_destinations(&current);
    assert_eq!(current.tracks.len(), 1);
    assert_eq!(held.tracks.len(), 2);
    assert_eq!(held.tracks[0], original.tracks[0]);
    assert!(held.tracks[1].mix.muted);
    assert_eq!(held.tracks[1].placements, []);
    assert_eq!(held.tracks[1].devices.len(), 6);
    assert_ne!(
        held.tracks[1].devices[0].id,
        original.tracks[0].devices[0].id
    );
    assert_ne!(
        held.tracks[1].devices[1].layer,
        original.tracks[0].devices[1].layer
    );
    assert_eq!(held.device_at(new.id), Some((1, 1)));
    assert!(held.keeps_destinations(&original));
    assert!(held.keeps_destinations(&current));
    let saved = Project::from_text(&held.to_text()).unwrap();
    assert_eq!(saved, held);
    assert_eq!(saved.controls[0], original.controls[0]);
    assert_eq!(saved.controls[1], current.controls[0]);
}
