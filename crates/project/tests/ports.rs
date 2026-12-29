//! Project connections never follow a track position or a plugin's
//! current process number.

use project::{
    Chain, Clip, Device, Edit, Format, History, Id, Note, Placement, Port, PortEdit, Project, Send,
    Track,
};
use serde_json::{Value, json};
use timing::Quarters;

fn song(format: Format) -> Project {
    let mut song = Project::default();
    for name in ["Kick", "Bass", "Hats", "Room"] {
        song.tracks.push(Track {
            name: name.into(),
            ..Track::default()
        });
    }
    song.tracks[1].devices = vec![Device::plugin(format, "split", "Drums", true)];
    song
}

fn bus(number: u32) -> Port {
    Port {
        number,
        name: format!("Bus {number}"),
        channels: 2,
        auxiliary: true,
    }
}

fn key(song: &Project, source: usize, after_volume: bool) -> PortEdit {
    PortEdit::Listen {
        device: song.tracks[1].devices[0].id,
        input: bus(1),
        source: Some((song.tracks[source].id, after_volume)),
    }
}

fn hats(song: &Project, track: usize, on: bool) -> PortEdit {
    PortEdit::Receive {
        track: song.tracks[track].id,
        device: song.tracks[1].devices[0].id,
        output: bus(3),
        on,
    }
}

fn wired() -> Project {
    let mut project = song(Format::Clap);
    project.connect(&key(&project, 0, true)).expect("key");
    project.connect(&hats(&project, 2, true)).expect("hats");
    project
}

fn written(song: &Project) -> Value {
    serde_json::from_str(&song.to_text()).expect("a song")
}

#[test]
fn both_directions_name_parts_and_never_rely_on_a_place() {
    let song = wired();
    let mut file = written(&song);
    let plugin = song.tracks[1].devices[0].id;
    let kick = song.tracks[0].id;
    let input = json!({"part":kick,"into":1,"seen":"Bus 1","channels":2,"auxiliary":true,"port":"after volume"});
    let output = json!({"part":plugin,"port":3,"seen":"Bus 3","channels":2,"auxiliary":true});
    assert_eq!(file["needs"], json!(["audio-ports"]));
    assert_eq!(file["tracks"][1]["devices"][0]["inputs"], json!([input]));
    assert_eq!(file["tracks"][2]["inputs"], json!([output]));
    assert_eq!(Project::from_text(&song.to_text()).as_ref(), Ok(&song));
    file["tracks"].as_array_mut().unwrap().reverse();
    let mut moved = Project::from_text(&file.to_string()).unwrap();
    assert_eq!(moved.tracks[1].inputs.routes().next().unwrap().part, plugin);
    assert_eq!(
        moved
            .device(plugin)
            .unwrap()
            .inputs
            .routes()
            .next()
            .unwrap()
            .part,
        kick
    );
    assert_eq!(moved.reached_from(3), [false, true, true, true]);
    moved.apply(&Edit::Group(vec![0, 1]));
    let saved = written(&moved);
    assert_eq!(saved["tracks"][3]["devices"][0]["inputs"], json!([input]));
    assert_eq!(saved["tracks"][2]["inputs"], json!([output]));
    assert_eq!(Project::from_text(&moved.to_text()), Ok(moved));
}

#[test]
fn a_device_copy_inherits_keys_but_cannot_steal_a_receiver() {
    let mut song = wired();
    let original = song.tracks[1].devices[0].clone();
    let change = Chain::Add {
        at: 0,
        device: original.clone(),
        control: None,
    };
    song.apply(&Edit::Chain { track: 1, change });
    let copy = song.tracks[1].devices[0].id;
    assert_ne!(copy, original.id);
    assert_eq!(song.device(copy).unwrap().inputs, original.inputs);
    assert_eq!(song.patches()[&copy].outputs, []);
    assert_eq!(song.patches()[&original.id].outputs, [bus(3)]);
    song.apply(&Edit::Chain {
        track: 1,
        change: Chain::Move { from: 1, to: 0 },
    });
    assert_eq!(song.device_at(original.id), Some((1, 0)));
    song.apply(&Edit::Chain {
        track: 1,
        change: Chain::Remove(0),
    });
    assert_eq!(song.tracks[2].inputs.routes().count(), 0);
    song.apply(&Edit::RemoveTrack(0));
    assert_eq!(song.device(copy).unwrap().inputs.routes().count(), 0);
    assert_eq!(written(&song).get("needs"), None);
    assert_eq!(Project::from_text(&song.to_text()), Ok(song));
}

#[test]
fn replacing_a_plugin_class_does_not_let_it_inherit_either_wire() {
    let mut song = wired();
    let mut clone = song.tracks[1].devices[0].clone();
    clone.settings.insert("id".into(), "different".into());
    song.apply(&Edit::Chain {
        track: 1,
        change: Chain::Replace {
            at: 0,
            device: clone,
        },
    });
    assert_eq!(song.patches().len(), 0);
    assert_eq!(written(&song).get("needs"), None);
}

#[test]
fn a_shared_output_is_open_once_until_the_last_receiver_goes() {
    let mut song = wired();
    let id = song.tracks[1].devices[0].id;
    for track in [3, 2, 3] {
        song.connect(&hats(&song, track, true)).unwrap();
        assert_eq!(song.patches()[&id].outputs, [bus(3)]);
        assert_eq!(song.tracks[track].inputs.routes().count(), 1);
    }
    song.connect(&hats(&song, 2, false)).unwrap();
    assert_eq!(song.patches()[&id].outputs, [bus(3)]);
    let mut history = History::new(song.clone());
    let unpatch = Edit::Connect(hats(&song, 3, false));
    history.edit(song.called(&unpatch), |p| p.apply(&unpatch));
    assert_eq!(history.now().patches()[&id].outputs, []);
    assert_eq!(history.undo_name(), Some("Plugin output"));
    assert!(history.undo());
    assert_eq!(history.now(), &song);
    assert!(history.redo());
    let place = history.now();
    assert_eq!(Project::from_text(&place.to_text()).as_ref(), Ok(place));
}

#[test]
fn width_role_and_positional_name_must_agree_before_sharing() {
    for format in [Format::Clap, Format::Vst3] {
        let mut song = song(format);
        song.connect(&hats(&song, 2, true)).unwrap();
        let original = song.clone();
        for field in 0..3 {
            let mut output = bus(3);
            match field {
                0 => output.channels = 1,
                1 => output.auxiliary = false,
                _ => output.name = "Another name".into(),
            }
            let change = PortEdit::Receive {
                track: song.tracks[3].id,
                device: song.tracks[1].devices[0].id,
                output,
                on: true,
            };
            if field == 2 && format == Format::Clap {
                song.connect(&change).unwrap();
            } else {
                assert_eq!(
                    song.connect(&change),
                    Err("This connection does not match the plugin’s audio ports")
                );
                assert_eq!(song, original);
            }
        }
    }
}

#[test]
fn even_a_missing_plugin_cannot_close_a_circle() {
    let mut song = wired();
    let original = song.clone();
    for change in [
        key(&song, 1, false),
        key(&song, 2, false),
        hats(&song, 0, true),
        hats(&song, 1, true),
    ] {
        assert_eq!(
            song.connect(&change),
            Err("The audio would go round in a circle")
        );
        assert_eq!(song, original);
    }
    for reverse in [
        Edit::Into {
            track: 2,
            into: Some(0),
        },
        Edit::Send {
            track: 2,
            to: 0,
            volume: Some(-6.0),
            before_volume: true,
        },
    ] {
        song.apply(&reverse);
        assert_eq!(song, original);
    }
    let mut changed = written(&song);
    changed["tracks"][0]["devices"] =
        json!([{"kind":"ducker","inputs":[{"part":song.tracks[2].id,"into":"key"}]}]);
    let broken = Project::read(&changed.to_string());
    assert!(matches!(broken,Err(project::OpenError::Broken(why)) if why.contains("circle")));
}

#[test]
fn a_muted_group_can_be_a_key_and_audible_groups_keep_their_solo() {
    let mut song = song(Format::Clap);
    song.tracks[0].into = Some(3);
    song.tracks[2].into = Some(3);
    song.tracks[1].mix.soloed = true;
    assert_eq!(song.open_paths(), [false, true, false, false, true]);
    song.connect(&key(&song, 3, false)).unwrap();
    assert_eq!(song.open_paths(), [true, true, true, false, true]);
    song.tracks[0].mix.soloed = true;
    assert_eq!(song.open_paths(), [true, true, false, true, true]);
    song.tracks[0].mix.soloed = false;
    song.tracks[2].into = None;
    song.tracks[2].sends.push(Send {
        to: 3,
        ..Send::default()
    });
    assert_eq!(song.open_paths(), [true, true, false, false, true, true]);
}

#[test]
fn lost_sources_remain_distinct_and_can_be_removed() {
    let mut file = written(&wired());
    let lost = Id::numbered(904);
    file["tracks"][1]["devices"][0]["inputs"][0]["part"] = json!(lost);
    file["tracks"][2]["inputs"][0]["part"] = json!(lost);
    let opened = Project::read(&file.to_string()).unwrap();
    assert_eq!(opened.mended.len(), 2);
    let mut song = opened.project;
    assert_eq!(written(&song), file);
    let plugin = song.tracks[1].devices[0].id;
    let patches = song.patches();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[&plugin].inputs, [bus(1)]);
    assert_eq!(patches[&plugin].outputs, []);
    let forgotten = PortEdit::Listen {
        device: plugin,
        input: bus(1),
        source: None,
    };
    song.connect(&forgotten).unwrap();
    let gone = PortEdit::Receive {
        track: song.tracks[2].id,
        device: lost,
        output: bus(3),
        on: false,
    };
    song.connect(&gone).unwrap();
    assert_eq!(written(&song).get("needs"), None);
}

#[test]
fn a_duplicate_or_damaged_assignment_is_never_an_instruction_to_play() {
    let mut file = written(&wired());
    let good = file["tracks"][1]["devices"][0]["inputs"][0].clone();
    let later = json!({"part":file["tracks"][3]["id"],"into":1,"seen":"Bus 1","channels":2,"auxiliary":true});
    for damaged in [
        good.clone(),
        Value::Null,
        json!(false),
        json!({"into":1,"part":false}),
        json!([good, later]),
        json!([{"into":1,"part":false},later]),
        json!([{"port":"sends","into":1,"part":file["tracks"][0]["id"],"seen":"Bus 1","channels":2,"auxiliary":true}]),
        json!([{"into":1,"part":file["tracks"][0]["id"],"seen":"Bus 1","channels":256,"auxiliary":true}]),
    ] {
        file["tracks"][1]["devices"][0]["inputs"] = damaged.clone();
        let opened = Project::read(&file.to_string()).unwrap();
        assert_ne!(opened.mended.len(), 0);
        let mut song = opened.project;
        assert_eq!(written(&song), file);
        assert_eq!(song.tracks[1].devices[0].inputs.routes().count(), 0);
        assert_eq!(Project::from_text(&song.to_text()).as_ref(), Ok(&song));
        if damaged.is_array() {
            song.connect(&key(&song, 0, false)).unwrap();
            let again = Project::from_text(&song.to_text()).unwrap();
            assert_eq!(again.tracks[1].devices[0].inputs.routes().count(), 1);
            assert_eq!(
                written(&again)["tracks"][1]["devices"][0]["inputs"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
        }
    }
}

#[test]
fn input_metadata_survives_repatching_but_cannot_change_the_tap() {
    let mut file = written(&wired());
    let large: Value = serde_json::from_str("123456789012345678901234567890").unwrap();
    file["tracks"][1]["devices"][0]["inputs"][0]["x"] = large.clone();
    file["tracks"][2]["inputs"][0]["x"] = json!([null, large]);
    let mut song = Project::from_text(&file.to_string()).unwrap();
    assert_eq!(written(&song), file);
    song.connect(&key(&song, 3, false)).unwrap();
    let expected = json!([{"part":song.tracks[3].id,"into":1,"seen":"Bus 1","channels":2,"auxiliary":true,"x":large}]);
    assert_eq!(
        written(&song)["tracks"][1]["devices"][0]["inputs"],
        expected
    );
}

#[test]
fn an_instrument_with_extra_connections_needs_more_than_one_file() {
    let mut song = song(Format::Vst3);
    let beat = Quarters::whole(1);
    song.clips.push(Clip {
        length: beat,
        numbers: 1,
        notes: vec![Note {
            length: beat,
            number: 1,
            key: 60,
            ..Note::default()
        }],
        ..Clip::default()
    });
    let placed = Placement {
        length: beat,
        ..Placement::default()
    };
    song.tracks[1].placements.push(placed);
    let selected = [(1, placed)];
    song.bounce(&selected, 48000).unwrap();
    for change in [key(&song, 0, false), hats(&song, 2, true)] {
        let mut routed = song.clone();
        routed.connect(&change).unwrap();
        let problem = routed.bounce(&selected, 48000).unwrap_err();
        assert!(problem.contains("Disconnect"), "{problem}");
    }
}

#[test]
fn only_a_device_edit_can_replace_a_plugin() {
    let mut song = wired();
    let before = song.clone();
    let device = song.tracks[1].devices[0].id;
    song.apply(&Edit::set(device, "id", "some-other-plugin"));
    assert_eq!(song, before);
}

#[test]
fn a_copy_on_its_own_key_cannot_create_feedback() {
    let mut song = wired();
    let before = song.clone();
    let device = song.tracks[1].devices[0].clone();
    song.apply(&Edit::Chain {
        track: 0,
        change: Chain::Add {
            at: 0,
            device,
            control: None,
        },
    });
    assert_eq!(song, before);
}

#[test]
fn count_sockets_once_per_plugin_and_connections_once_per_song() {
    let mut song = song(Format::Clap);
    let device = song.tracks[1].devices[0].id;
    let song_source = song.tracks[0].id;
    let listen = |n| PortEdit::Listen {
        device,
        input: bus(n),
        source: Some((song_source, false)),
    };
    let receive = |track, n| PortEdit::Receive {
        track,
        device,
        output: bus(n),
        on: true,
    };
    for n in 200..208 {
        song.connect(&listen(n)).unwrap();
        song.connect(&receive(song.tracks[2].id, n)).unwrap();
    }
    assert!(song.connect(&listen(208)).is_err());
    assert!(song.connect(&receive(song.tracks[3].id, 208)).is_err());
    for _ in 0..48 {
        let track = Track::default();
        let id = track.id;
        song.tracks.push(track);
        song.connect(&receive(id, 207)).unwrap();
    }
    assert!(song.connect(&receive(song.tracks[3].id, 207)).is_err());
    let opened = Project::from_text(&song.to_text()).unwrap();
    let patch = &opened.patches()[&device];
    assert_eq!(patch.inputs.len(), 8);
    assert_eq!(patch.outputs.len(), 8);
    assert_eq!(
        opened.tracks.iter().flat_map(|t| t.inputs.routes()).count(),
        56
    );
}

#[test]
fn a_bus_index_cannot_run_off_the_end_of_a_vst3_panel() {
    let mut song = song(Format::Vst3);
    let device = song.tracks[1].devices[0].id;
    let source = song.tracks[0].id;
    let listen = |n| PortEdit::Listen {
        device,
        input: bus(n),
        source: Some((source, true)),
    };
    song.connect(&listen(63)).unwrap();
    assert!(song.connect(&listen(64)).is_err());
}

#[test]
fn a_new_receiver_and_its_connection_are_one_edit() {
    let mut song = wired();
    let device = song.tracks[1].devices[0].id;
    let on = |number| {
        Edit::Connect(PortEdit::NewTrack {
            device,
            output: bus(number),
        })
    };
    song.try_apply(&on(2)).unwrap();
    assert_eq!(song.tracks.len(), 5);
    assert_eq!(song.tracks[4].name, "Bus 2");
    assert_eq!(song.tracks[4].devices.len(), 0);
    assert_eq!(song.tracks[4].inputs.routes().next().unwrap().part, device);
    assert_eq!(song.patches()[&device].outputs, [bus(2), bus(3)]);
    assert_eq!(Project::from_text(&song.to_text()), Ok(song.clone()));
    let before = song.clone();
    assert!(song.try_apply(&on(u32::MAX)).is_err());
    assert_eq!(song, before);
}
