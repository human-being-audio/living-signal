//! The edits a player makes to build a layered sound.

use project::{
    Address, Control, Device, Edit, Format, History, Id, Layer, Project, RackEdit as Change,
    Settings, Track,
    racks::{EFFECT, INSTRUMENT, NOTES},
};
use serde_json::json;

fn song(devices: Vec<Device>) -> Project {
    let mut project = Project {
        tracks: vec![Track {
            devices,
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    };
    project.tell_apart();
    project
}

fn device(kind: &str) -> Device {
    Device::new(kind, Settings::new())
}

fn apply(song: &mut Project, change: Change) {
    song.try_apply(&Edit::Rack(change)).expect("accepted");
    let text = song.to_text();
    let reopened = Project::from_text(&text).expect("can be reopened");
    assert_eq!(reopened.to_text(), text);
}

fn layers(song: &Project, index: usize) -> &[Layer] {
    &song.tracks[0].devices[index]
        .rack
        .as_ref()
        .expect("rack")
        .layers
}

fn add(rack: Id, first: Option<Device>) -> Change {
    Change::Add {
        rack,
        first,
        control: None,
    }
}

fn append(layer: Id, kind: &str) -> Change {
    Change::Append {
        layer,
        device: device(kind),
        control: None,
    }
}

fn order(song: &Project) -> Vec<&str> {
    song.tracks[0]
        .devices
        .iter()
        .map(|d| d.kind.as_str())
        .collect()
}

#[test]
fn wrap_add_name_transpose_and_reorder_two_layers_without_losing_their_lanes() {
    let bass = device("bass");
    let low = bass.id;
    let kick = device("kick");
    let high = kick.id;
    let mut song = song(vec![bass, device("gate")]);
    apply(&mut song, Change::Wrap(low));
    let rack = song.tracks[0].devices[0].id;
    let soft = layers(&song, 0)[0].id;
    assert_eq!(song.device(low).unwrap().layer, Some(soft));
    apply(&mut song, add(rack, Some(kick)));
    let mut hard = layers(&song, 0)[1].clone();
    let which = hard.id;
    hard.name = "Attack".into();
    hard.velocity = [32_768, 65_535];
    hard.selector = [32, 96];
    hard.keys = [36, 84];
    apply(&mut song, Change::Set(hard.clone()));
    assert_eq!(layers(&song, 0)[1], hard);
    apply(
        &mut song,
        Change::Append {
            layer: which,
            device: device("drive"),
            control: Some("Attack drive".into()),
        },
    );
    let drive = song.tracks[0].devices[3].id;
    apply(&mut song, Change::Wrap(drive));
    apply(&mut song, append(which, "echo"));
    apply(&mut song, Change::Before(high));
    let notes = song.tracks[0].devices[2].id;
    apply(&mut song, add(notes, None));
    let mut fifth = layers(&song, 2)[1].clone();
    fifth.transpose = 7;
    apply(&mut song, Change::Set(fifth.clone()));
    let start = song.clone();
    apply(&mut song, Change::Move { layer: soft, to: 1 });
    assert_eq!(
        order(&song),
        [
            INSTRUMENT, NOTES, "kick", EFFECT, "drive", "echo", "bass", "gate"
        ]
    );
    assert_eq!(song.controls[0].turns.part, drive);
    assert_eq!(layers(&song, 0)[0], hard);
    assert_eq!(layers(&song, 1)[1], fifth);
    assert_eq!(song.device(high).unwrap().layer, Some(which));
    assert_eq!(song.device(notes).unwrap().layer, Some(which));
    assert_eq!(song.tracks[0].layer_at(fifth.id), Some((1, 1)));
    apply(&mut song, Change::Move { layer: soft, to: 0 });
    assert_eq!(song, start);
    assert!(song.try_apply(&Edit::Rack(Change::Ungroup(rack))).is_err());
    assert_eq!(song, start);
    apply(&mut song, Change::Remove(which));
    assert_eq!(order(&song), [INSTRUMENT, "bass", "gate"]);
    assert_eq!(song.controls, Vec::<Control>::new());
    assert_eq!(layers(&song, 0)[0].id, soft);
    song.controls.push(Control {
        turns: Address::new(rack, "selector"),
        ..Control::default()
    });
    apply(&mut song, Change::Ungroup(rack));
    assert_eq!(song.controls, Vec::<Control>::new());
    assert_eq!(order(&song), ["bass", "gate"]);
    assert!(song.device(low).unwrap().layer.is_none());
}

#[test]
fn an_empty_parallel_path_can_move_past_another_on_the_master() {
    let mut song = song(vec![]);
    let effect = device("drive");
    let id = effect.id;
    song.master.devices.push(effect);
    apply(&mut song, Change::Wrap(id));
    let rack = song.master.devices[0].id;
    apply(&mut song, add(rack, None));
    let dry = song.master.devices[0].rack.as_ref().unwrap().layers[1].id;
    apply(&mut song, Change::Move { layer: dry, to: 0 });
    apply(&mut song, append(dry, "gate"));
    assert_eq!(song.master.devices[1].kind, "gate");
    assert_eq!(song.master.devices[1].layer, Some(dry));
    assert_eq!(song.master.devices[2].id, id);
    apply(&mut song, Change::Remove(dry));
    assert_eq!(song.master.devices[1].id, id);
}

#[test]
fn undo_wrap_and_recall_the_original_device_its_address_and_its_instance() {
    let plugin = Device::plugin(Format::Clap, "one", "Keys", true);
    let id = plugin.id;
    let mut song = song(vec![plugin]);
    song.controls.push(Control {
        turns: Address::new(id, 77_u32),
        ..Control::default()
    });
    let mut next = 90;
    song.plug_in(&mut next);
    let mut history = History::new(song);
    let start = history.now().clone();
    let edit = Edit::Rack(Change::Wrap(id));
    history.edit(edit.name(), |p| p.try_apply(&edit).expect("wrap"));
    assert_eq!(history.undo_name(), Some("Group in rack"));
    let wrapped = history.now().clone();
    assert_eq!(wrapped.device(id).unwrap().plugged(), Some(90));
    assert_eq!(wrapped.controls, start.controls);
    assert!(history.undo());
    assert_eq!(history.now(), &start);
    assert!(history.redo());
    assert_eq!(history.now(), &wrapped);
    let duplicate = wrapped.device(id).unwrap().clone();
    let mut song = wrapped.clone();
    song.try_apply(&Edit::Rack(add(
        wrapped.tracks[0].devices[0].id,
        Some(duplicate),
    )))
    .unwrap();
    song.plug_in(&mut next);
    assert_eq!(song.tracks[0].devices[1].plugged(), Some(90));
    assert_eq!(song.tracks[0].devices[2].plugged(), Some(91));
    assert_ne!(song.tracks[0].devices[2].id, id);
}

#[test]
fn stale_or_incompatible_edits_never_leave_a_half_built_rack() {
    let bass = device("bass");
    let low = bass.id;
    let mut song = song(vec![bass, device("drive")]);
    apply(&mut song, Change::Wrap(low));
    let rack = song.tracks[0].devices[0].id;
    let mut a = layers(&song, 0)[0].clone();
    let mut b = a.clone();
    a.keys = [56, 14];
    b.name = " ".into();
    let layer = a.id;
    let original = song.clone();
    for bad in [
        Change::Wrap(Id::new()),
        Change::Before(song.tracks[0].devices[2].id),
        add(rack, None),
        add(low, Some(device("kick"))),
        Change::Add {
            rack,
            first: Some(device("gate")),
            control: Some("bad".into()),
        },
        append(layer, "kick"),
        append(Id::new(), "drive"),
        Change::Set(a),
        Change::Set(b),
        Change::Set(Layer::new("Another song")),
        Change::Move { layer, to: 20 },
        Change::Remove(layer),
        Change::Remove(Id::new()),
    ] {
        assert!(song.try_apply(&Edit::Rack(bad)).is_err());
        assert_eq!(song, original);
    }
}

#[test]
fn note_chains_nest_and_keep_unfamiliar_fields_when_renamed() {
    let bass = device("bass");
    let id = bass.id;
    let mut song = song(vec![bass]);
    apply(&mut song, Change::Before(id));
    let first = layers(&song, 0)[0].id;
    let child = Device::rack(NOTES, vec![Layer::new("An octave lower")]);
    let inside = child.id;
    apply(
        &mut song,
        Change::Append {
            layer: first,
            device: child,
            control: None,
        },
    );
    apply(&mut song, Change::Wrap(inside));
    assert_eq!(order(&song), [NOTES, NOTES, NOTES, "bass"]);
    let track = &song.tracks[0];
    assert_eq!(track.devices[1].layer, Some(first));
    assert_eq!(track.devices[2].layer, Some(layers(&song, 1)[0].id));
    assert_eq!(
        track.ancestry(Some(layers(&song, 2)[0].id)),
        [(0, 0), (1, 0), (2, 0)]
    );
    let mut doc: serde_json::Value = serde_json::from_str(&song.to_text()).unwrap();
    doc["tracks"][0]["devices"][2]["rack"]["layers"][0]["future"] = json!([5, 6]);
    let mut song = Project::from_text(&doc.to_string()).unwrap();
    let mut layer = layers(&song, 2)[0].clone();
    layer.unknown.clear();
    layer.name = "Lower".into();
    layer.transpose = -12;
    apply(&mut song, Change::Set(layer));
    assert_eq!(layers(&song, 2)[0].unknown["future"], json!([5, 6]));
    assert_eq!(layers(&song, 2)[0].name, "Lower");
}

#[test]
fn only_a_change_that_reaches_the_sound_rebuilds_the_chain() {
    let soft = Layer::new("Soft");
    let mut song = song(vec![
        Device::rack(INSTRUMENT, vec![soft.clone()]),
        device("bass").inside(&soft),
    ]);
    let before = song.tracks[0].devices[0].clone();
    let mut named = soft;
    named.name = "Clean".into();
    apply(&mut song, Change::Set(named.clone()));
    assert!(before.wired_like(&song.tracks[0].devices[0]));
    for change in [
        Layer {
            keys: [2, 127],
            ..named.clone()
        },
        Layer {
            velocity: [0, 65534],
            ..named.clone()
        },
        Layer {
            selector: [0, 120],
            ..named
        },
    ] {
        apply(&mut song, Change::Set(change));
        assert!(!before.wired_like(&song.tracks[0].devices[0]));
    }
}

#[test]
fn a_chain_cannot_take_the_name_of_a_later_part() {
    let notes = Layer::new("Both");
    let bass = device("bass");
    let mut copy = Layer::new("Copy");
    copy.id = bass.id;
    let mut song = song(vec![Device::rack(NOTES, vec![notes.clone()]), bass]);
    let original = song.clone();
    let bad = Change::Append {
        layer: notes.id,
        device: Device::rack(NOTES, vec![copy]),
        control: None,
    };
    assert!(song.try_apply(&Edit::Rack(bad)).is_err());
    assert_eq!(song, original);
}
