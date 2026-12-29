//! A selected interval is what travels in the rack. File names,
//! takes and unrelated recordings cannot supply a different sound.
use std::{collections::HashMap, path::Path};

use project::{
    Device, Edit, Exact, Gap, Id, Layer, Project, RackEdit, RackPreset, Reading, Sound, Track,
    racks::INSTRUMENT,
};
use serde_json::{Value, json};

const RATE: u32 = 44_100;

fn frames() -> Vec<sound::Frame> {
    (0..64_u16)
        .map(|i| [f32::from(i) / 128., -f32::from(i + 1) / 256.])
        .collect()
}

fn source() -> Project {
    let mut file = Sound::new(
        Path::new("Bite.wav"),
        sound::hash(&sound::write(RATE, &frames())),
        (RATE, 64, 2),
    );
    file.recorded = Some((Id::new(), 567));
    file.lost = vec![
        Gap::new(0, Some(2)),
        Gap::new(6, Some(7)),
        Gap::new(26, Some(4)),
        Gap::new(30, None),
    ];
    file.unknown
        .insert("microphone".into(), json!("private name"));
    let a = Layer::new("Left");
    let b = Layer::new("Right");
    let c = Layer::new("Middle");
    let mut outer = Device::rack(INSTRUMENT, vec![a.clone(), b.clone()]);
    let sub = Layer::new("Short");
    let mut front = Reading::new(file.id, 9);
    front.to = Some(Exact::whole(28));
    let reverse = Reading {
        backwards: true,
        gain: model::ClipGain::from_tenths(-65).expect("gain"),
        speed: model::Speed::new(3, 2).expect("speed"),
        ..front.clone()
    };
    let short = Reading {
        from: Exact::whole(31),
        to: Some(Exact::whole(44)),
        ..front.clone()
    };
    outer.rack.as_mut().expect("header").layers.push(c.clone());
    let devices = vec![
        outer,
        Device::sampler(front).inside(&a),
        Device::sampler(reverse).inside(&b),
        Device::rack(INSTRUMENT, vec![sub.clone()]).inside(&c),
        Device::sampler(short).inside(&sub),
    ];
    Project {
        tracks: vec![Track {
            devices,
            ..Track::default()
        }]
        .into(),
        sounds: vec![file].into(),
        ..Project::default()
    }
}

fn packed(p: &Project) -> RackPreset {
    let rack = p.tracks[0].devices[0].id;
    let audio = sound::Sound::new(RATE, frames());
    p.rack_with_samples(rack, &HashMap::new(), |file| {
        assert_eq!(file.id, p.sounds[0].id);
        Ok(audio.clone())
    })
    .expect("verified original")
    .0
}

fn text() -> Value {
    let rack = packed(&source());
    serde_json::from_str(&rack.to_text().expect("write")).expect("rack file")
}

#[test]
fn only_chosen_frames_and_their_marks_travel_with_the_rack() {
    let p = source();
    let mut reads = 0;
    let rack = p.tracks[0].devices[0].id;
    let (saved, left) = p
        .rack_with_samples(rack, &HashMap::new(), |_| {
            reads += 1;
            Ok(sound::Sound::new(RATE, frames()))
        })
        .unwrap();
    assert_eq!(reads, 1);
    assert_eq!(left, [] as [String; 0]);
    let encoded = saved.to_text().unwrap();
    assert!(!encoded.contains("private name"));
    assert!(!encoded.contains("recorded"));
    assert!(!encoded.contains(&p.sounds[0].file));
    let body: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(body["version"], 2);
    assert_eq!(body["samples"][0]["frames"], 19);
    assert_eq!(body["samples"][1]["frames"], 13);
    let decoded = RackPreset::from_text(&encoded).unwrap();
    assert_eq!(decoded, saved);
    assert_eq!(decoded.samples().len(), 2);
    let a = &decoded.samples()[0];
    let b = &decoded.samples()[1];
    assert_eq!(a.bytes(), sound::write(RATE, &frames()[9..28]));
    assert_eq!(b.bytes(), sound::write(RATE, &frames()[31..44]));
    assert_eq!(
        a.about().lost,
        [Gap::new(0, Some(4)), Gap::new(17, Some(2))]
    );
    assert_eq!(b.about().lost, [Gap::new(0, None)]);
    for r in decoded.devices().iter().filter_map(|d| d.reading.as_ref()) {
        assert_eq!(r.from, Exact::ZERO);
        assert_eq!(r.to, None);
    }
    let reverse = decoded.devices()[2].reading.as_ref().unwrap();
    assert!(reverse.backwards);
    assert_eq!(reverse.speed.ratio(), (3, 2));
    assert_eq!(reverse.gain.tenths(), -65);
    assert_eq!(reverse.sound, a.about().id);
    assert_eq!(a.about().recorded, None);
}

#[test]
fn two_recalls_get_fresh_ids_even_if_the_local_numbers_and_names_are_taken() {
    let saved = packed(&source());
    let edit = Edit::Rack(RackEdit::Recall {
        on: None,
        preset: saved.clone(),
    });
    let mut unrelated = Project::default();
    let mut local = saved.samples()[0].about().clone();
    local.hash = "ff".repeat(32);
    unrelated.sounds.push(local.clone());
    for n in 0..2 {
        unrelated.try_apply(&edit).unwrap();
        let devices = &unrelated.tracks[n].devices;
        let id = |i: usize| devices[i].reading.as_ref().unwrap().sound;
        let first = &unrelated.sounds[1 + 2 * n];
        let second = &unrelated.sounds[2 + 2 * n];
        assert_ne!(first.id, local.id);
        assert_ne!(first.id, second.id);
        assert_eq!(first.hash, saved.samples()[0].about().hash);
        assert_eq!(second.hash, saved.samples()[1].about().hash);
        assert_eq!(id(1), first.id);
        assert_eq!(id(2), first.id);
        assert_eq!(id(4), second.id);
        assert_eq!(unrelated.heard_sounds().count(), 2 + 2 * n);
    }
    assert_eq!(unrelated.sounds[0], local);
    assert_ne!(unrelated.sounds[1].id, unrelated.sounds[3].id);
    assert_eq!(Project::from_text(&unrelated.to_text()).unwrap(), unrelated);
}

fn rejected(value: &Value) {
    let result = RackPreset::from_text(&value.to_string());
    assert!(result.is_err(), "damaged rack accepted {value}");
}

#[test]
fn the_length_rate_bytes_marks_and_ownership_are_checked() {
    let original = text();
    let mut held = original.clone();
    held["devices"][1]["reading_held"] = json!(true);
    rejected(&held);
    // Two devices use this interval. The second one can keep it on
    // its own, but a stray hold must not disable the empty slot.
    held["devices"][1]
        .as_object_mut()
        .unwrap()
        .remove("reading");
    rejected(&held);
    held["devices"][1]
        .as_object_mut()
        .unwrap()
        .remove("reading_held");
    RackPreset::from_text(&held.to_string()).unwrap();
    let audio = &original["samples"][0];
    let mut changed = audio["pcm"].as_str().unwrap().to_owned();
    changed.replace_range(..1, "/");
    for (field, value) in [
        ("pcm", json!(changed)),
        ("pcm", json!("bad")),
        ("frames", json!(20)),
        ("frames", json!(1_048_577)),
        ("frames", json!(0)),
        ("frames", json!(u64::MAX)),
        ("rate", json!(48000)),
        ("rate", json!(0)),
        ("hash", json!("abc")),
        ("lost", json!([{"from":19}])),
        ("lost", json!([{"from":0,"frames":20}])),
        ("lost", json!([{"from":8},{"from":7}])),
        ("name", json!("../escape")),
        ("path", json!("file.wav")),
        ("id", json!(Id::NOBODY)),
    ] {
        let mut bad = original.clone();
        bad["samples"][0][field] = value;
        rejected(&bad);
    }
    for id in [
        original["devices"][0]["id"].clone(),
        original["samples"][1]["id"].clone(),
    ] {
        let mut bad = original.clone();
        bad["samples"][0]["id"] = id.clone();
        for i in [1, 2] {
            bad["devices"][i]["reading"]["sound"] = id.clone();
        }
        rejected(&bad);
    }
    let mut bad = original.clone();
    bad["samples"].as_array_mut().unwrap().pop();
    rejected(&bad);
    let mut bad = original.clone();
    bad["devices"][4].as_object_mut().unwrap().remove("reading");
    rejected(&bad);
    let mut bad = original.clone();
    bad["devices"][1]["reading"]["from"] = json!("1");
    rejected(&bad);
    let mut bad = original;
    bad["devices"][1]["sound"] = json!(2);
    rejected(&bad);
}

#[test]
fn a_missing_source_is_never_saved_as_a_song_local_number() {
    let p = source();
    let rack = p.tracks[0].devices[0].id;
    p.rack_preset(rack, &HashMap::new()).unwrap_err();
    for (rate, count) in [(48000, 64), (44100, 63)] {
        p.rack_with_samples(rack, &HashMap::new(), |_| {
            Ok(sound::Sound::new(rate, vec![[0.; 2]; count]))
        })
        .unwrap_err();
    }
}

#[test]
fn a_matching_digest_cannot_make_unplayable_frames_valid() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    for x in [f32::NAN, f32::NEG_INFINITY, f32::INFINITY, f32::MAX] {
        let mut bad = text();
        let file = sound::write(RATE, &[[x, 0.]; 19]);
        bad["samples"][0]["pcm"] = json!(STANDARD.encode(&file[sound::HEAD..]));
        bad["samples"][0]["hash"] = json!(sound::hash(&file));
        let result = RackPreset::from_text(&bad.to_string());
        assert!(result.is_err(), "accepted {x}");
    }
}

#[test]
fn future_reading_fields_fit_when_recalled_onto_a_track() {
    let mut doc = text();
    let mut item = json!("[{}]");
    for _ in 0..121 {
        item = Value::Array(vec![item]);
    }
    doc["devices"][1]["reading"]["future"] = item.clone();
    let preset = RackPreset::from_text(&doc.to_string()).unwrap();
    let mut song = Project::default();
    song.try_apply(&Edit::Rack(RackEdit::Recall { on: None, preset }))
        .unwrap();
    assert_eq!(Project::from_text(&song.to_text()).unwrap(), song);
    doc["devices"][1]["reading"]["future"] = Value::Array(vec![item]);
    RackPreset::from_text(&doc.to_string()).unwrap_err();
}

#[test]
fn the_same_sample_on_two_chains_counts_twice_towards_the_song() {
    // Two 19-frame keys, plus a 13-frame key, need 51 free frames.
    let edit = Edit::Rack(RackEdit::Recall {
        on: None,
        preset: packed(&source()),
    });
    let limit = sound::SHORT;
    let file = Sound::new(Path::new("Full.wav"), "22".repeat(32), (48_000, limit, 2));
    let mut p = Project::default();
    for _ in 0..8 {
        p.tracks.push(Track {
            devices: vec![Device::sampler(Reading::new(file.id, 0))],
            ..Track::default()
        });
    }
    p.sounds.push(file);
    p.tracks[0].devices[0].reading.as_mut().unwrap().from = Exact::whole(50);
    p.check_samples().unwrap();
    let before = p.clone();
    p.try_apply(&edit).unwrap_err();
    assert_eq!(p, before);
    p.tracks[0].devices[0].reading.as_mut().unwrap().from = Exact::whole(51);
    p.try_apply(&edit).unwrap();
    p.check_samples().unwrap();
    assert_eq!(p.sounds.len(), 3);
}
