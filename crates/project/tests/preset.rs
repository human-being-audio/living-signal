//! Save the sound, then use it in a different song.

use std::collections::{HashMap, HashSet};

use project::{
    Address, Control, Device, Does, Edit, Format, History, Id, Layer, Macro, Mapping, Memory, Port,
    PortEdit, Project, Push, RackEdit, RackPreset, Settings, Track, Trigger,
    racks::{EFFECT, INSTRUMENT, NOTES},
};
use serde_json::{Value, json};

fn device(kind: &str) -> Device {
    Device::new(kind, Settings::new())
}

fn song(devices: Vec<Device>) -> Project {
    Project {
        tracks: vec![Track {
            name: "First".into(),
            devices,
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    }
}

fn nested() -> Project {
    let mut outer = Layer::new("Sub");
    outer.keys = [18, 72];
    let inner = Layer::new("Growl");
    let mut bass = device("bass").inside(&inner);
    bass.settings.insert("cutoff".into(), 1200.into());
    bass.unknown.insert("later".into(), json!({"an": [1, 2]}));
    let mut dirt = Macro::new("Dirt");
    dirt.routes.push(Push::new(bass.id, "cutoff", -200., 300.));
    let mut drive = Macro::new("Drive");
    drive.value = 0.5;
    drive.routes.push(Push::new(dirt.id, "amount", 0., 1.));
    let mut group = Device::rack(INSTRUMENT, vec![outer.clone()]);
    group.rack.as_mut().expect("group").macros.push(drive);
    let mut smaller = Device::rack(INSTRUMENT, vec![inner]).inside(&outer);
    smaller.rack.as_mut().expect("smaller").macros.push(dirt);
    song(vec![group, smaller, bass])
}

fn sound(p: &Project, slot: usize) -> RackPreset {
    let rack = p.tracks[0].devices[slot].id;
    let (preset, _) = p.rack_preset(rack, &HashMap::new()).expect("extract");
    let text = preset.to_text().expect("write");
    let read = RackPreset::from_text(&text).expect("read");
    assert_eq!(preset, read);
    read
}

fn single(kind: &str) -> RackPreset {
    let layer = Layer::new("One");
    let mut devices = vec![Device::rack(kind, vec![layer.clone()])];
    match kind {
        NOTES => devices.push(device("bass")),
        INSTRUMENT => devices.push(device("kick").inside(&layer)),
        _ => devices.push(device("ducker").inside(&layer)),
    }
    sound(&song(devices), 0)
}

fn load(on: Option<Id>, preset: &RackPreset) -> Edit {
    Edit::Rack(RackEdit::Recall {
        on,
        preset: preset.clone(),
    })
}

fn kinds(track: &Track) -> Vec<&str> {
    track.devices.iter().map(|d| d.kind.as_str()).collect()
}

fn all_ids(p: &Project) -> Vec<Id> {
    let mut ids = vec![];
    for d in p.tracks.iter().flat_map(|s| &s.devices) {
        ids.push(d.id);
        if let Some(rack) = &d.rack {
            ids.extend(rack.layers.iter().map(|l| l.id));
            for knob in &rack.macros {
                ids.push(knob.id);
                ids.extend(knob.routes.iter().map(|r| r.id));
            }
        }
    }
    ids
}

#[test]
fn both_copies_are_new_right_down_to_the_last_link() {
    let original = nested();
    let preset = sound(&original, 0);
    let mut other = song(vec![device("ducker")]);
    let target = other.tracks[0].id;
    let existing = other.tracks[0].devices[0].id;
    let edit = load(Some(target), &preset);
    for _ in 0..2 {
        other.try_apply(&edit).unwrap();
    }
    assert_eq!(other.tracks.len(), 2);
    assert_eq!(
        kinds(&other.tracks[0]),
        [INSTRUMENT, INSTRUMENT, "bass", "ducker"]
    );
    let mut ids = all_ids(&original);
    ids.extend(all_ids(&other));
    assert_eq!(other.tracks[0].devices[3].id, existing);
    // Three families of nine plus the original ducker.
    assert_eq!(ids.len(), 28);
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 28);
    for s in &other.tracks {
        let d = &s.devices;
        let sub = &d[0].rack.as_ref().unwrap().layers[0];
        assert_eq!(sub.keys, [18, 72]);
        assert_eq!(d[1].layer, Some(sub.id));
        assert_eq!(d[2].layer, Some(d[1].rack.as_ref().unwrap().layers[0].id));
        assert_eq!(d[0].macros()[0].routes[0].part, d[1].macros()[0].id);
        assert_eq!(d[1].macros()[0].routes[0].part, d[2].id);
        assert_eq!(d[2].unknown["later"], json!({"an": [1, 2]}));
        assert_eq!(d[2].settings["cutoff"], 1200);
    }
    let knob = other.tracks[0].devices[0].macros()[0].id;
    other.try_apply(&Edit::set(knob, "amount", 0.25)).unwrap();
    let again = Project::from_text(&other.to_text()).unwrap();
    assert_eq!(again.tracks[0].devices[0].macros()[0].value, 0.25);
    assert_eq!(again.tracks[1].devices[0].macros()[0].value, 0.5);
}

#[test]
fn a_nested_rack_leaves_its_parent_external_macro_lane_and_binding() {
    let mut p = nested();
    let d = &p.tracks[0].devices[1];
    let rack = d.id;
    p.controls.push(Control {
        name: "Shade".into(),
        turns: Address::new(d.macros()[0].id, "amount"),
        ..Control::default()
    });
    p.mappings.push(Mapping {
        trigger: Trigger::Control {
            channel: 3,
            number: 99,
        },
        does: Does::Turn(0),
    });
    let before = p.clone();
    let (preset, left) = p.rack_preset(rack, &HashMap::new()).unwrap();
    assert_eq!(p, before);
    assert_eq!(preset.devices().len(), 2);
    assert_eq!(preset.devices()[0].layer, None);
    assert_eq!(
        left,
        [
            "Automation of Shade",
            "Controller assignments",
            "Mapping from Drive"
        ]
    );
    let text = preset.to_text().unwrap();
    assert!(!text.contains("Drive") && !text.contains("Shade") && !text.contains("Sub"));
    let mut other = Project::default();
    other.try_apply(&load(None, &preset)).unwrap();
    assert!(other.controls.is_empty() && other.mappings.is_empty());
    assert_eq!(kinds(&other.tracks[0]), [INSTRUMENT, "bass"]);
}

#[test]
fn a_new_voice_on_the_current_chain_goes_beside_it_and_undo_takes_just_that_one() {
    let p = nested();
    let layer = p.tracks[0].devices[0].rack.as_ref().unwrap().layers[0].id;
    let edit = load(Some(layer), &single(INSTRUMENT));
    let mut history = History::new(p.clone());
    history.edit(edit.name(), |s| s.try_apply(&edit).unwrap());
    assert_eq!(history.undo_name(), Some("Load rack"));
    let after = history.now().clone();
    let added = &after.tracks[0].devices;
    let layers = &added[0].rack.as_ref().unwrap().layers;
    assert_eq!(layers.len(), 2);
    assert_eq!(added[1..3], p.tracks[0].devices[1..]);
    assert_eq!(added[3].layer, Some(layers[1].id));
    assert_eq!(added[4].kind, "kick");
    assert!(history.undo());
    assert_eq!(history.now(), &p);
    assert!(history.redo());
    assert_eq!(history.now(), &after);
}

#[test]
fn note_and_effect_racks_go_to_the_right_end_of_the_selected_chain() {
    let mut p = nested();
    let target = p.tracks[0].id;
    let layer = p.tracks[0].devices[0].rack.as_ref().unwrap().layers[0].id;
    let master = p.master.id;
    for at in [target, layer, master] {
        p.try_apply(&load(Some(at), &single(EFFECT))).unwrap();
    }
    for at in [layer, target] {
        p.try_apply(&load(Some(at), &single(NOTES))).unwrap();
    }
    let note = p.tracks[0].devices[0].rack.as_ref().unwrap().layers[0].id;
    p.try_apply(&load(Some(note), &single(NOTES))).unwrap();
    let devices = &p.tracks[0].devices;
    assert_eq!(
        kinds(&p.tracks[0]),
        [
            NOTES, NOTES, INSTRUMENT, NOTES, INSTRUMENT, "bass", EFFECT, "ducker", EFFECT, "ducker"
        ]
    );
    assert_eq!(devices[1].layer, Some(note));
    for i in [3, 4, 6] {
        assert_eq!(devices[i].layer, Some(layer));
    }
    assert_eq!(devices[8].layer, None);
    assert_eq!(kinds(&p.master), [EFFECT, "ducker"]);
    let (copy, _) = p
        .rack_preset(p.master.devices[0].id, &HashMap::new())
        .unwrap();
    assert_eq!(copy.devices(), &p.master.devices);
    let text = p.to_text();
    assert_eq!(Project::from_text(&text).unwrap().to_text(), text);
}

fn refused(p: &mut Project, edit: &Edit) {
    let before = p.clone();
    assert!(p.try_apply(edit).is_err());
    assert_eq!(*p, before);
}

#[test]
fn a_gone_full_or_incompatible_chain_does_not_change_the_song() {
    let mut p = song(vec![]);
    let target = p.tracks[0].id;
    refused(&mut p, &load(Some(target), &single(NOTES)));
    refused(&mut p, &load(None, &single(NOTES)));
    refused(&mut p, &load(Some(Id::new()), &single(INSTRUMENT)));
    p.try_apply(&load(Some(target), &single(INSTRUMENT)))
        .unwrap();
    p.try_apply(&load(Some(target), &single(NOTES))).unwrap();
    let d = &p.tracks[0].devices;
    let note = d[0].rack.as_ref().unwrap().layers[0].id;
    let first = d[1].rack.as_ref().unwrap().layers[0].id;
    for kind in [INSTRUMENT, EFFECT] {
        refused(&mut p, &load(Some(note), &single(kind)));
    }
    let add = load(Some(first), &single(INSTRUMENT));
    for _ in 1..16 {
        p.try_apply(&add).unwrap();
    }
    refused(&mut p, &add);
}

#[test]
fn a_track_that_receives_a_group_or_a_send_keeps_its_content() {
    for send in [false, true] {
        let mut p = song(vec![device("ducker")]);
        let first = p.tracks[0].id;
        let mut from = Track::default();
        if send {
            from.sends.push(project::Send {
                to: 0,
                ..project::Send::default()
            });
        } else {
            from.into = Some(0);
        }
        p.tracks.push(from);
        let before = p.tracks[0].devices.clone();
        p.try_apply(&load(Some(first), &single(INSTRUMENT)))
            .unwrap();
        assert_eq!(p.tracks[0].devices, before);
        assert_eq!(kinds(&p.tracks[2]), [INSTRUMENT, "kick"]);
    }
}

fn port(name: &str) -> Port {
    Port {
        name: name.into(),
        channels: 2,
        number: 3,
        auxiliary: false,
    }
}

#[test]
fn save_only_the_devices_in_a_rack_and_report_both_ends_of_external_connections() {
    let layer = Layer::new("Parallel");
    let rack = Device::rack(EFFECT, vec![layer.clone()]);
    let id = rack.id;
    let effect = Device::plugin(Format::Clap, "tone", "Tone", false).inside(&layer);
    let plugin = effect.id;
    let mut d = device("ducker").inside(&layer);
    d.settings.insert("by".into(), 1.into());
    let mut p = song(vec![device("kick"), rack, effect, d, device("ducker")]);
    let other = Track {
        name: "Snare".into(),
        ..Track::default()
    };
    let source = other.id;
    p.tracks.push(other);
    let other = Track {
        name: "Air".into(),
        ..Track::default()
    };
    let receiver = other.id;
    p.tracks.push(other);
    for edit in [
        PortEdit::Listen {
            device: plugin,
            input: port("Key"),
            source: Some((source, true)),
        },
        PortEdit::Receive {
            track: receiver,
            device: plugin,
            output: port("Top"),
            on: true,
        },
    ] {
        p.try_apply(&Edit::Connect(edit)).unwrap();
    }
    p.plug_in(&mut 7);
    let memories = HashMap::from([(7, Memory::of(b"latest"))]);
    let (preset, left) = p.rack_preset(id, &memories).unwrap();
    assert_eq!(
        left,
        [
            "Top to Air",
            "Key from Snare",
            "Ducker 3 listening to Snare"
        ]
    );
    let text = preset.to_text().unwrap();
    for name in ["Snare", "Air", "inputs", "number", "kick", "\"by\""] {
        assert!(!text.contains(name), "{name}");
    }
    let preset = RackPreset::from_text(&text).unwrap();
    assert_eq!(preset.devices().len(), 3);
    assert_eq!(preset.devices()[1].plugged(), None);
    let before = p.clone();
    for _ in 0..2 {
        p.try_apply(&load(Some(source), &preset)).unwrap();
    }
    assert_eq!(p.tracks[0], before.tracks[0]);
    assert_eq!(p.tracks[2], before.tracks[2]);
    assert_eq!(p.tracks[1].devices[2].listens_to(), None);
    assert_eq!(p.tracks[1].devices[5].listens_to(), None);
    assert!(p.tracks[1].devices.iter().all(|d| d.inputs.is_empty()));
    let states = p.plug_in(&mut 21);
    assert_eq!(
        states,
        [(21, Memory::of(b"latest")), (22, Memory::of(b"latest"))]
    );
    assert_eq!(p.plugged(0, 2), Some(7));
    assert_eq!(p.plugged(1, 1), Some(21));
    assert_eq!(p.plugged(1, 4), Some(22));
}

fn written(preset: &RackPreset) -> Value {
    serde_json::from_str(&preset.to_text().expect("write")).expect("JSON")
}

fn rejected(value: &Value) {
    RackPreset::from_text(&value.to_string()).expect_err("refused");
}

#[test]
fn the_file_never_addresses_a_track_or_a_running_plugin() {
    let root = written(&single(EFFECT));
    let mut by = root.clone();
    by["devices"][1]["settings"] = json!({"by":0});
    rejected(&by);
    let mut plugin = root.clone();
    plugin["devices"][1]["kind"] = json!("plugin");
    plugin["devices"][1]["settings"] = json!({"format":"clap", "id":"test", "number":1});
    rejected(&plugin);
    for mut list in [root, plugin] {
        list["devices"][1]["settings"] = json!({});
        list["devices"][1]["inputs"] = json!([{"part":Id::new()}]);
        rejected(&list);
    }
}

#[test]
fn a_missing_target_cannot_acquire_a_meaning_when_a_rack_is_loaded() {
    let mut p = nested();
    let foreign = song(vec![device("bass")]);
    let outside = foreign.tracks[0].devices[0].id;
    let mut bad = written(&sound(&p, 0));
    bad["devices"][1]["rack"]["macros"][0]["routes"][0]["part"] = json!(outside);
    rejected(&bad);
    let id = p.tracks[0].devices[0].id;
    let rack = p.tracks[0].devices[1].rack.as_mut().unwrap();
    rack.macros[0].routes[0].part = outside;
    let (copy, left) = p.rack_preset(id, &HashMap::new()).unwrap();
    assert_eq!(left, ["Missing destination of Dirt"]);
    assert_eq!(copy.devices()[1].macros()[0].routes, &[]);
    assert_eq!(p.tracks[0].devices[1].macros()[0].routes[0].part, outside);
}

#[test]
fn one_root_in_one_format_with_distinct_ids() {
    let value = written(&sound(&nested(), 0));
    for field in ["version", "format", "tracks"] {
        let mut bad = value.clone();
        bad[field] = if field == "version" {
            json!(3)
        } else {
            json!("song")
        };
        rejected(&bad);
    }
    let mut bad = value.clone();
    let header = bad["devices"][0].clone();
    for id in [
        json!(Id::NOBODY),
        json!("0000000000000001"),
        header["id"].clone(),
        header["rack"]["macros"][0]["id"].clone(),
        header["rack"]["macros"][0]["routes"][0]["id"].clone(),
        header["rack"]["layers"][0]["id"].clone(),
    ] {
        bad["devices"][1]["id"] = id;
        rejected(&bad);
    }
    let mut extra = value.clone();
    extra["devices"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"ducker","id":Id::new()}));
    rejected(&extra);
    let mut orphan = value;
    orphan["devices"][2]["layer"] = json!(Id::new());
    rejected(&orphan);
    rejected(&json!({"format":"rack","version":2,"devices":[]}));
    let mut old = written(&sound(&nested(), 0));
    old["version"] = json!(1);
    rejected(&old);
}

#[test]
fn limits_count_structure_and_devices_before_playing_anything() {
    let mut value = written(&single(EFFECT));
    let many = "[{,:\"\\".repeat(65_537);
    value["devices"][1]["later"] = json!(many);
    let text = value.to_string();
    let saved = RackPreset::from_text(&text).unwrap();
    assert_eq!(saved.devices()[1].unknown["later"], many);
    value["devices"][1]["later"] = json!(vec![0u8; 262_145]);
    rejected(&value);
    let mut value = written(&single(EFFECT));
    let layer = value["devices"][1]["layer"].clone();
    let devices = value["devices"].as_array_mut().unwrap();
    for _ in 2..1024 {
        devices.push(json!({"kind":"ducker","layer":layer,"id":Id::new()}));
    }
    let text = value.to_string();
    assert_eq!(RackPreset::from_text(&text).unwrap().devices().len(), 1024);
    value["devices"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"ducker","layer":layer,"id":Id::new()}));
    rejected(&value);
    let escaped = text.replacen(
        "\"kind\"",
        r#""\u0024serde_json::private::Number": "9", "kind""#,
        1,
    );
    let error = RackPreset::from_text(&escaped).unwrap_err();
    assert!(error.to_string().contains("reserved"));
}

#[test]
fn unknown_fields_on_missing_devices_stay_exact_in_the_song() {
    let mut value = written(&single(EFFECT));
    let d = &mut value["devices"][1];
    d["kind"] = json!("tomorrow");
    d["sound"] = json!(23);
    d["later"] = json!([987, true, null, {"deep": 42}]);
    d["settings"] = json!({"wide":9_876_543_210_123_456_789_012_345u128});
    let preset = RackPreset::from_text(&value.to_string()).unwrap();
    assert_eq!(written(&preset), value);
    let mut new = Project::default();
    new.try_apply(&load(None, &preset)).unwrap();
    let text = new.to_text();
    let again = Project::from_text(&text).unwrap();
    let d = &again.tracks[0].devices[1];
    assert_eq!(d.kind, "tomorrow");
    assert_eq!(d.sound, 23);
    assert_eq!(d.unknown["later"], value["devices"][1]["later"]);
    assert_eq!(
        d.settings["wide"]
            .as_number()
            .and_then(serde_json::Number::as_u128),
        Some(9_876_543_210_123_456_789_012_345)
    );
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn a_save_keeps_a_whole_backup_and_only_replaces_a_rack() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("rack-files-{}", Id::new()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("Bass.rack");
    let backup = dir.join("Bass.rack.bak");
    let a = sound(&nested(), 0);
    let b = single(EFFECT);
    a.save(&path).unwrap();
    b.save(&path).unwrap();
    assert_eq!(RackPreset::open(&path).unwrap(), b);
    assert_eq!(RackPreset::open(&backup).unwrap(), a);
    for old in [nested().to_text(), "{".to_owned(), "[1]".to_owned()] {
        fs::write(&path, &old).unwrap();
        assert!(matches!(
            b.save(&path),
            Err(project::SaveError::WouldOverwrite(_))
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
        assert_eq!(RackPreset::open(&backup).unwrap(), a);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_two_drives_keep_their_own_sound_version_across_song_and_rack_saves() {
    let layer = Layer::new("Drives");
    let root = Device::rack(EFFECT, vec![layer.clone()]);
    let mut first = device("drive").inside(&layer);
    first.sound = 1;
    let newer = device("drive").inside(&layer);
    assert_eq!(newer.sound, 2);
    let original = song(vec![root, first, newer]);
    let value = written(&sound(&original, 0));
    let devices = &value["devices"];
    assert_eq!(devices[1].get("sound"), None);
    assert_eq!(devices[2]["sound"], 2);
    let loaded = RackPreset::from_text(&value.to_string()).unwrap();
    let mut other = song(vec![]);
    let track = other.tracks[0].id;
    other.try_apply(&load(Some(track), &loaded)).unwrap();
    let again = Project::from_text(&other.to_text()).unwrap();
    assert_eq!(again.tracks[0].devices[1].sound, 1);
    assert_eq!(again.tracks[0].devices[2].sound, 2);
    assert!(again.tracks[0].devices[1].has_version());
    assert!(again.tracks[0].devices[2].has_version());
    let mut old = again.tracks[0].devices[1].clone();
    old.sound = 2;
    assert!(!old.wired_like(&again.tracks[0].devices[1]));
    old.kind = "bass".into();
    assert!(!old.has_version());
    assert_eq!(old.parameters(), &[]);
}

fn deep(levels: usize, objects: bool) -> Value {
    // Braces and brackets in a string use none of the nesting budget.
    (0..levels).fold(json!("[{}]"), |inside, _| {
        if objects {
            Value::Object([("next".into(), inside)].into_iter().collect())
        } else {
            Value::Array(vec![inside])
        }
    })
}

#[test]
fn every_extra_field_of_a_rack_must_leave_room_for_a_song_around_it() {
    let original = written(&sound(&nested(), 0));
    for (at, levels) in [
        ("/devices/2", 122),
        ("/devices/2/settings", 121),
        ("/devices/0/rack", 121),
        ("/devices/0/rack/layers/0", 119),
        ("/devices/0/rack/macros/0", 119),
        ("/devices/0/rack/macros/0/routes/0", 117),
    ] {
        for objects in [false, true] {
            let mut value = original.clone();
            let read = |value: &Value| RackPreset::from_text(&value.to_string());
            value.pointer_mut(at).unwrap()["later"] = deep(levels, objects);
            let rack = read(&value).unwrap();
            let mut song = Project::default();
            song.try_apply(&load(None, &rack)).unwrap();
            assert_eq!(Project::from_text(&song.to_text()).unwrap(), song);
            assert_eq!(written(&rack), value);
            value.pointer_mut(at).unwrap()["later"] = deep(levels + 1, objects);
            assert!(read(&value).is_err(), "{at} fits in a rack but not a track");
        }
    }
}

#[test]
fn copying_from_the_master_also_reserves_the_tracks_array() {
    let mut p = Project::default();
    p.master.devices = single(EFFECT).devices().to_vec();
    p.master.devices[1]
        .unknown
        .insert("later".into(), deep(123, false));
    let again = Project::from_text(&p.to_text()).unwrap();
    let id = again.master.devices[0].id;
    assert_eq!(
        again.rack_preset(id, &HashMap::new()).unwrap_err(),
        "a field in this rack is nested too deeply to save on a track"
    );
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn the_deepest_rack_can_be_saved_and_recovered_beside_an_ordinary_track() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("rack-nesting-{}", Id::new()));
    fs::create_dir(&dir).unwrap();
    let at = dir.join("Test.song");
    let mut value = written(&single(EFFECT));
    let mut song = nested();
    project::save(&at, &song).unwrap();
    let mut kept = project::Unsaved {
        path: Some(at.clone()),
        revision: None,
        project: song.clone(),
        before: None,
        take: None,
        taken: None,
        takes: vec![],
        sounds: std::collections::BTreeMap::new(),
        tapes: std::collections::BTreeMap::new(),
    };
    let vault = project::Vault::open(&dir).unwrap();
    vault.keep(&kept).unwrap();
    for depth in 122..=124 {
        value["devices"][1]["later"] = deep(depth, false);
        let next = RackPreset::from_text(&value.to_string());
        if let Ok(preset) = next {
            song.try_apply(&load(None, &preset)).unwrap();
            kept.project = song.clone();
            let saved = project::save(&at, &song);
            let recovered = vault.keep(&kept);
            assert!(
                saved.is_ok() && recovered.is_ok(),
                "depth {depth}, save {saved:?}, recovery {recovered:?}"
            );
            assert_eq!(depth, 122);
        } else {
            assert!(depth > 122);
        }
    }
    assert_eq!(project::open(&at).unwrap().project, song);
    drop(vault);
    let next = project::Vault::open(&dir).unwrap();
    let lost = next.lost().pop().unwrap().read().unwrap();
    assert_eq!(lost, kept);
    drop(next);
    fs::remove_dir_all(dir).unwrap();
}
