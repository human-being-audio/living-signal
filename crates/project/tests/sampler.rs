//! A sound can belong to the keys without belonging to any clip.
use std::{collections::BTreeSet, path::Path};

use project::{
    Chain, Device, Edit, Exact, Id, Project, Reading, Settings, Sound, Track,
    parameter::{ONE_SHOT, ROOT, TUNE},
};
use serde_json::{Value, json};

fn recording() -> Sound {
    Sound::new(
        Path::new("Bite.wav"),
        "ab".repeat(32),
        (48_000, 20_000_000, 2),
    )
}

fn part(file: Id) -> Reading {
    Reading {
        to: Some(Exact::whole(10_000_371)),
        backwards: true,
        ..Reading::new(file, 10_000_000)
    }
}

fn song() -> Project {
    let file = recording();
    let keys = Device::sampler(part(file.id));
    Project {
        sounds: [file].into_iter().collect(),
        tracks: [Track {
            devices: vec![keys],
            ..Track::default()
        }]
        .into_iter()
        .collect(),
        ..Project::default()
    }
}

#[test]
fn the_key_keeps_an_original_without_putting_it_on_the_reel() {
    let mut p = song();
    let id = p.sounds[0].id;
    for count in 1..=66 {
        assert_eq!(p.heard_sounds().map(|s| s.id).collect::<Vec<_>>(), [id]);
        assert_eq!(p.sped_sounds(), BTreeSet::from([id]));
        assert_eq!(p.sounds_by_track(), [BTreeSet::new()]);
        assert_eq!(p.sounds.len(), count);
        p.sounds.insert(0, recording());
    }
    p.try_apply(&Edit::Chain {
        track: 0,
        change: Chain::Remove(0),
    })
    .unwrap();
    assert_eq!(p.heard_sounds().count(), 0);
    assert_eq!(p.sped_sounds(), BTreeSet::new());
}

#[test]
fn the_song_names_its_instrument_and_every_part_of_the_selection() {
    let mut p = song();
    let keys = &mut p.tracks[0].devices[0];
    let r = keys.reading.as_mut().unwrap();
    r.speed = model::Speed::new(3, 2).unwrap();
    r.gain = model::ClipGain::from_tenths(-71).unwrap();
    r.unknown.insert("loop".into(), json!([13, 51]));
    keys.unknown.insert("envelope".into(), json!("reserved"));
    let id = keys.id;
    for (name, value) in [("root", 53), ("tune", -123), ("one_shot", 1)] {
        p.try_apply(&Edit::set(id, name, value)).unwrap();
    }
    let doc: Value = serde_json::from_str(&p.to_text()).unwrap();
    assert!(doc["needs"].as_array().unwrap().contains(&json!("sampler")));
    let d = &doc["tracks"][0]["devices"][0];
    assert_eq!(d["kind"], "sampler");
    assert_eq!(d["settings"]["root"].as_f64(), Some(53.));
    assert_eq!(d["reading"]["sound"], json!(p.sounds[0].id));
    assert_eq!(d["reading"]["gain_tenths"], -71);
    assert_eq!(d["reading"]["loop"], json!([13, 51]));
    assert_eq!(Project::from_text(&doc.to_string()).unwrap(), p);
}

#[test]
fn damage_stays_silent_in_the_file_and_is_named_on_every_open() {
    let p = song();
    let doc: Value = serde_json::from_str(&p.to_text()).unwrap();
    let reading = &doc["tracks"][0]["devices"][0]["reading"];
    let mut too_long = reading.clone();
    too_long.as_object_mut().unwrap().remove("to");
    for value in [Value::Null, json!({"sound": false}), json!(13), too_long] {
        let mut doc = doc.clone();
        doc["tracks"][0]["devices"][0]["reading"] = value;
        let mut text = doc.to_string();
        for _ in 0..2 {
            let opened = Project::read(&text).unwrap();
            assert!(
                opened.mended.iter().any(|s| s.contains("sampl")),
                "{:?}",
                opened.mended
            );
            assert_eq!(opened.project.samples().count(), 0);
            text = opened.project.to_text();
            assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), doc);
        }
    }
}

#[test]
fn a_newer_sampler_cannot_borrow_this_versions_sound() {
    let mut doc: Value = serde_json::from_str(&song().to_text()).unwrap();
    doc["tracks"][0]["devices"][0]["sound"] = json!(2);
    let p = Project::from_text(&doc.to_string()).unwrap();
    let keys = &p.tracks[0].devices[0];
    assert!(keys.is_instrument());
    assert!(!keys.has_version());
    assert_eq!(keys.parameters(), []);
    assert_eq!(p.samples().count(), 0);
    assert_eq!(serde_json::from_str::<Value>(&p.to_text()).unwrap(), doc);
}

#[test]
fn changes_to_the_next_strike_keep_the_previous_one() {
    let original = Device::sampler(part(Id::new()));
    assert!(original.is_instrument());
    assert_eq!(original.parameters(), &[ROOT, TUNE, ONE_SHOT]);
    assert_eq!(ROOT.base(&original.settings), 60.);
    assert_eq!(TUNE.base(&original.settings), 0.);
    assert_eq!(ONE_SHOT.base(&original.settings), 0.);
    assert_eq!(ROOT.limited(80.49), 80.);
    assert_eq!(ROOT.limited(80.5), 81.);
    assert_eq!(ROOT.limited(128.), 127.);
    assert_eq!(TUNE.limited(-1210.), -1200.);
    assert_eq!(TUNE.limited(22.5), 22.5);
    assert_eq!(ONE_SHOT.limited(0.5), 1.);
    let mut changed = original.clone();
    for (name, value) in [("root", 36), ("tune", 72), ("one_shot", 1)] {
        changed.settings.insert(name.into(), json!(value));
        assert!(changed.wired_like(&original));
    }
    changed.reading.as_mut().unwrap().backwards = false;
    assert!(!changed.wired_like(&original));
}

#[test]
fn a_selection_is_in_whole_frames_of_this_file_and_has_no_song_clock() {
    let file = recording();
    let id = file.id;
    let selected = part(id);
    assert_eq!(selected.selection(&file), Ok(10_000_000..10_000_371));
    let half = Exact::new(1, 2).unwrap();
    let last = Reading::new(id, file.frames - 1);
    assert_eq!(last.selection(&file), Ok(19_999_999..20_000_000));
    for bad in [
        Reading::new(id, file.frames),
        Reading::new(id, file.frames + 1),
        Reading::new(id, file.frames - 1_048_577),
        part(Id::new()),
        Reading {
            to: Some(Exact::whole(file.frames + 1)),
            ..last.clone()
        },
        Reading {
            from: half,
            to: Some(Exact::whole(500)),
            ..last.clone()
        },
        Reading {
            to: Some(Exact::new(39_999_999, 2).unwrap()),
            ..last.clone()
        },
        Reading {
            limit: Some(half),
            ..last.clone()
        },
        Reading {
            advance: half,
            ..last.clone()
        },
        Reading {
            fade_in: half,
            ..last.clone()
        },
        Reading {
            fade_out: half,
            ..last.clone()
        },
        Reading {
            map: Some(Id::new()),
            ..last.clone()
        },
        Reading {
            fade_offset: half.beat(),
            ..last.clone()
        },
    ] {
        assert!(bad.selection(&file).is_err(), "{bad:?}");
    }
    let mut bad = file;
    bad.channels = 3;
    last.selection(&bad).unwrap_err();
    bad.channels = 1;
    bad.rate = 0;
    last.selection(&bad).unwrap_err();
}

#[test]
fn the_first_frame_over_the_whole_budget_cannot_damage_a_song() {
    let file = recording();
    let last = Reading::new(file.id, file.frames - 1);
    let full = Reading::new(file.id, file.frames - 1_048_576);
    let mut p = Project::default();
    p.sounds.push(file);
    for _ in 0..8 {
        p.tracks.push(Track {
            devices: vec![Device::sampler(full.clone())],
            ..Track::default()
        });
    }
    p.tracks.push(Track::default());
    assert_eq!(p.check_samples(), Ok(()));
    assert_eq!(Project::from_text(&p.to_text()).unwrap(), p);
    let old = p.clone();
    let extra = Device::sampler(last);
    let add = Edit::Chain {
        track: 8,
        change: Chain::Add {
            at: 0,
            device: extra.clone(),
            control: None,
        },
    };
    assert!(p.try_apply(&add).unwrap_err().contains("8,388,608"));
    assert_eq!(old, p);
    p.tracks[8].devices.push(extra);
    p.check_samples().unwrap_err();
    let opened = Project::read(&p.to_text()).unwrap();
    assert_eq!(opened.mended.len(), 1);
    assert_eq!(opened.project.samples().count(), 8);
    assert_eq!(opened.project.to_text(), p.to_text());
}

#[test]
fn only_the_sampler_can_take_a_recording_and_a_rejected_edit_is_whole() {
    let mut p = song();
    let saved = p.clone();
    let mut bass = Device::new("bass", Settings::new());
    bass.reading = Some(Box::new(part(p.sounds[0].id)));
    for device in [bass, Device::sampler(part(Id::new()))] {
        let change = Chain::Replace { at: 0, device };
        p.try_apply(&Edit::Chain { track: 0, change }).unwrap_err();
        assert_eq!(p, saved);
    }
}

#[test]
fn a_track_retained_for_a_take_keeps_its_sample_after_undo() {
    let mut held = song();
    let original = held.clone();
    // Undo removes both additions. A new track has a file of its own.
    let now = song();
    for _ in 0..2 {
        held.include_destinations(&now);
        let saved = Project::read(&held.to_text()).unwrap();
        assert_eq!(saved.mended, [] as [String; 0]);
        let song = saved.project;
        assert_eq!(song.samples().count(), 2);
        assert_eq!(song.sounds.len(), 2);
        assert_eq!(song.sounds[0], now.sounds[0]);
        assert_eq!(song.sounds[1], original.sounds[0]);
    }
}

#[test]
fn when_the_clip_prefix_is_different_the_new_keys_still_get_their_file() {
    let mut held = song();
    let mut now = song();
    held.clips.push(project::Clip {
        length: timing::Quarters::whole(1),
        ..project::Clip::default()
    });
    now.clips.push(project::Clip {
        length: timing::Quarters::whole(1),
        ..project::Clip::default()
    });
    let old = held.sounds[0].clone();
    held.include_destinations(&now);
    let saved = Project::read(&held.to_text()).unwrap();
    assert_eq!(saved.mended, [] as [String; 0]);
    assert_eq!(saved.project.samples().count(), 2);
    assert_eq!(saved.project.sounds[0], old);
    assert_eq!(saved.project.sounds[1], now.sounds[0]);
}

fn crowded() -> Project {
    let file = Sound::new(
        Path::new("Full.wav"),
        "ac".repeat(32),
        (48_000, 1_048_576, 2),
    );
    let mut p = Project::default();
    for i in 0..9 {
        let from = if i == 8 { 1_048_575 } else { 0 };
        p.tracks.push(Track {
            name: format!("Voice {}", i + 1),
            devices: vec![Device::sampler(Reading::new(file.id, from))],
            ..Track::default()
        });
    }
    p.sounds.push(file);
    Project::from_text(&p.to_text()).expect("the last instrument stays silent")
}

fn active(p: &Project) -> Vec<(Id, Reading)> {
    p.strips()
        .flat_map(|s| &s.devices)
        .filter_map(|d| Some((d.id, d.reading.as_deref()?.clone())))
        .collect()
}

#[test]
fn making_room_cannot_wake_a_refused_selection_when_the_song_reopens() {
    let mut p = crowded();
    let selection = p.tracks[8].devices[0].unknown["reading"].clone();
    p.try_apply(&Edit::Chain {
        track: 0,
        change: Chain::Remove(0),
    })
    .unwrap();
    let expected = active(&p);
    assert_eq!(expected.len(), 7);
    let text = p.to_text();
    let opened = Project::read(&text).unwrap();
    assert_eq!(active(&opened.project), expected);
    assert_eq!(opened.project.to_text(), text);
    assert!(opened.mended.iter().any(|s| s.contains("Voice 9")));
    let mut doc: Value = serde_json::from_str(&text).unwrap();
    assert!(
        doc["needs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n == "held-samples")
    );
    assert_eq!(doc["tracks"][8]["devices"][0]["reading"], selection);
    for marker in [Value::Null, json!({"keep":true}), json!(false)] {
        doc["tracks"][8]["devices"][0]["reading_held"] = marker;
        let opened = Project::read(&doc.to_string()).unwrap();
        assert_eq!(active(&opened.project), expected);
        assert_eq!(
            serde_json::from_str::<Value>(&opened.project.to_text()).unwrap(),
            doc
        );
    }
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn the_new_instrument_keeps_its_place_on_disk_and_in_both_recovery_songs() {
    use project::{Sample, Unsaved, Vault};
    let path =
        std::env::temp_dir().join(format!("held-{}-{}", std::process::id(), Id::new().get()));
    let vault = Vault::open(&path).unwrap();
    let mut p = crowded();
    p.try_apply(&Edit::Chain {
        track: 0,
        change: Chain::Remove(0),
    })
    .unwrap();
    p.try_apply(&Edit::Sample {
        on: None,
        selection: Sample::whole(&p.sounds[0]),
        import: None,
    })
    .unwrap();
    let expected = active(&p);
    assert_eq!(expected.len(), 8);
    assert_eq!(expected[7].0, p.tracks[9].devices[0].id);
    let file = path.join("Song");
    project::save(&file, &p).unwrap();
    vault
        .keep(&Unsaved {
            path: None,
            revision: None,
            before: None,
            project: p.clone(),
            take: Some(p),
            taken: None,
            takes: vec![],
            sounds: [].into(),
            tapes: [].into(),
        })
        .unwrap();
    drop(vault);
    let vault = Vault::open(&path).unwrap();
    let read = vault.lost().pop().unwrap().read().unwrap();
    let opened = project::open(&file).unwrap();
    drop(vault);
    std::fs::remove_dir_all(&path).unwrap();
    for song in [opened.project, read.project, read.take.unwrap()] {
        assert_eq!(active(&song), expected);
        assert!(song.tracks[8].devices[0].reading.is_none());
    }
}
