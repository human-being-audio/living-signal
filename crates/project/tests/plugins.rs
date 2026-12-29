//! Plugins as a song describes them.

use std::collections::HashMap;

use project::{Device, Format, Memory, Project, Track};
use serde_json::{Value, json};

fn plugin(name: &str, instrument: bool) -> Device {
    Device::plugin(Format::Clap, &format!("test.{name}"), name, instrument)
}

fn project(chains: Vec<Vec<Device>>) -> Project {
    let track = |devices| Track {
        devices,
        ..Track::default()
    };
    Project {
        tracks: chains.into_iter().map(track).collect(),
        ..Project::default()
    }
}

/// The numbers of the plugins, in order.
fn numbers(project: &Project) -> Vec<u64> {
    let plugins = project.plugins().into_iter();
    plugins.map(|plugin| plugin.number).collect()
}

#[test]
fn every_plugin_gets_a_number_of_its_own_and_keeps_it() {
    let echo = Device::new("echo", json!({"beats": "1/2"}).as_object().unwrap().clone());
    let chain = vec![plugin("Synth", true), echo, plugin("Wide", false)];
    let mut project = project(vec![chain, vec![plugin("Synth", true)]]);
    let mut next = 5;
    assert_eq!(project.plug_in(&mut next), []);
    assert_eq!((numbers(&project), next), (vec![5, 6, 7], 8));
    let plugins = project.plugins();
    let second = &plugins[1];
    let place = (second.track, second.device, second.id, second.name);
    assert_eq!(place, (0, 2, "test.Wide", "Wide"));
    assert!(plugins[0].is_instrument && !second.is_instrument);

    // One that is there already is still the same after it has moved.
    let moved = project.tracks[0].devices.remove(2);
    project.tracks[1].devices.push(moved);
    project.tracks[1].devices.push(plugin("Wide", false));
    project.plug_in(&mut next);
    assert_eq!((numbers(&project), next), (vec![5, 7, 6, 8], 9));
    let same = project.clone();
    project.plug_in(&mut next);
    assert_eq!((project, next), (same, 9), "there is nothing left to do");
}

#[test]
fn what_a_plugin_remembers_is_in_the_file_and_its_number_is_not() {
    let mut project = project(vec![vec![plugin("Synth", true), plugin("Wide", false)]]);
    project.plug_in(&mut 7);
    let bytes: Vec<u8> = (0..=255).collect();
    let memories = HashMap::from([(7, Memory::of(&bytes)), (99, Memory::of(b"gone"))]);
    let written = project.with_memories(&memories);
    let text = written.to_text();
    assert!(!text.contains("number") && !text.contains("gone"));

    let mut read = Project::from_text(&text).unwrap();
    assert_eq!(read, written);
    let found = read.plug_in(&mut 30);
    assert_eq!(numbers(&read), [30, 31]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, 30);
    assert_eq!(found[0].1.bytes().unwrap(), bytes);
    assert!(!read.to_text().contains("state"), "it is kept apart now");
}

/// How it is written must never change, or old songs lose their plugins.
#[test]
fn a_song_says_which_format_a_plugin_has() {
    let id = "5653544E4D6963726F746F6E69630000";
    let device = Device::plugin(Format::Vst3, id, "Silk", true);
    let expected = json!({
        "format": "vst3",
        "id": "5653544E4D6963726F746F6E69630000",
        "name": "Silk",
        "instrument": true,
    });
    assert_eq!(Value::Object(device.settings.clone()), expected);
    assert_eq!(device.kind, "plugin");
    assert_eq!(plugin("Silk", true).settings["format"], "clap");

    // Two formats, and one ID that happens to be in both.
    let twin = Device::plugin(Format::Clap, id, "Silk", true);
    let before = project(vec![vec![device, twin, plugin("Wide", false)]]);
    let mut read = Project::from_text(&before.to_text()).unwrap();
    assert_eq!(read, before);
    read.plug_in(&mut 1);
    let plugins = read.plugins().into_iter();
    let plugins: Vec<_> = plugins.map(|one| (one.format, one.id)).collect();
    let expected = [
        (Format::Vst3, id),
        (Format::Clap, id),
        (Format::Clap, "test.Wide"),
    ];
    assert_eq!(plugins, expected);
}

#[test]
fn a_format_is_only_read_as_it_is_written() {
    for (format, written, called) in [
        (Format::Clap, "clap", "CLAP"),
        (Format::Vst3, "vst3", "VST3"),
    ] {
        assert_eq!((format.as_str(), format.name()), (written, called));
        assert_eq!(Format::read(written), Some(format));
        assert_eq!(Format::read(called), None);
    }
    assert_eq!([Format::read(""), Format::read("vst")], [None; 2]);
}

/// Two of the same number would share one plugin.
#[test]
fn numbers_in_a_file_mean_nothing() {
    let mut project = project(vec![
        vec![plugin("Synth", true)],
        vec![plugin("Synth", true)],
    ]);
    for track in project.tracks.iter_mut() {
        track.devices[0].settings.insert("number".into(), 3.into());
    }
    let mut read = Project::from_text(&project.to_text()).unwrap();
    read.plug_in(&mut 10);
    assert_eq!(numbers(&read), [10, 11]);
}

/// Another program, or a newer one of ours, may have written something else.
#[test]
fn a_memory_that_makes_no_sense_is_written_back_as_it_was() {
    for state in [json!("not base64!"), json!({"part": [1, 2]}), json!(null)] {
        let mut device = plugin("Synth", true);
        device.settings.insert("state".into(), state.clone());
        let before = project(vec![vec![device]]);
        let mut read = Project::from_text(&before.to_text()).unwrap();
        let memories: HashMap<_, _> = read.plug_in(&mut 1).into_iter().collect();
        assert_eq!(memories[&1].bytes(), None);
        assert_eq!(read.with_memories(&memories), before);
    }
}

#[test]
fn a_plugin_that_does_not_say_what_it_is_is_none() {
    let mut nameless = plugin("Synth", true);
    nameless.settings.remove("name");
    let mut lost = plugin("Synth", true);
    lost.settings.insert("id".into(), Value::from(4));
    let mut other = plugin("Synth", true);
    other.settings.insert("format".into(), "vst9".into());
    let mut project = project(vec![vec![nameless, lost, other]]);
    let before = project.clone();
    project.plug_in(&mut 1);
    let plugins = project.plugins();
    assert_eq!(plugins.len(), 1);
    assert_eq!(
        (plugins[0].id, plugins[0].name),
        ("test.Synth", "test.Synth")
    );
    assert_eq!(
        project.tracks[0].devices[1..],
        before.tracks[0].devices[1..]
    );
}

#[test]
fn a_copy_before_a_plugin_cannot_take_its_number_or_its_saved_state() {
    let mut p = project(vec![vec![plugin("Wide", false)]]);
    let mut next = 5;
    p.plug_in(&mut next);
    let original = p.tracks[0].devices[0].clone();
    let memories = HashMap::from([(5, Memory::of(b"original"))]);
    p.apply(&project::Edit::Chain {
        track: 0,
        change: project::Chain::Add {
            at: 0,
            device: original.clone(),
            control: None,
        },
    });
    let extra = p.plug_in(&mut next);
    assert_eq!(p.tracks[0].devices[1].id, original.id);
    assert_ne!(p.tracks[0].devices[0].id, original.id);
    assert_eq!(numbers(&p), [6, 5]);
    assert_eq!(extra, []);
    let saved = p.with_memories(&memories).to_text();
    let mut opened = Project::from_text(&saved).unwrap();
    let read = opened.plug_in(&mut 30);
    assert_eq!(read.len(), 1);
    assert_eq!(Some(read[0].0), opened.tracks[0].devices[1].plugged());
    assert_eq!(read[0].1.bytes().unwrap(), b"original");
}

#[test]
fn only_a_supported_plugin_device_can_lend_its_state_to_a_worker() {
    for version in [0, 2, u32::MAX] {
        let mut device = plugin("Later", true);
        device.sound = version;
        device.settings.insert("state".into(), "c2VlZA==".into());
        device.unknown.insert("later".into(), json!([{"v": 42}]));
        let saved = project(vec![vec![device, plugin("Here", false)]]);
        let mut forged = saved.clone();
        forged.tracks[0].devices[0]
            .settings
            .insert("number".into(), 7.into());
        let mut opened = Project::from_text(&forged.to_text()).unwrap();
        assert_eq!(opened, saved);
        let mut next = 7;
        let sent = opened.plug_in(&mut next);
        assert!(sent.is_empty(), "sent state for version {version}");
        assert_eq!(numbers(&opened), [7]);
        assert_eq!(next, 8);
        let missing = &opened.tracks[0].devices[0];
        assert!(missing.is_instrument());
        assert_eq!(missing.identity(), None);
        assert_eq!(missing.plugged(), None);
        let again = opened.with_memories(&HashMap::from([(7, Memory::of(b"changed"))]));
        assert_eq!(again.tracks[0].devices[0], saved.tracks[0].devices[0]);
        assert_eq!(Project::from_text(&again.to_text()).unwrap(), again);
    }
}
