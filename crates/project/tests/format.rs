//! What a song file promises: parts refer to each other by an id that never
//! changes, and everything in it is read, or kept as it is.

use std::collections::BTreeMap;

use project::{Does, Edit, Id, OpenError, Project, Slot, What};
use serde_json::{Value, json};

const EVERYTHING: &str = include_str!("songs/4-everything.json");

/// What refers to what in a song, in words, so that nothing depends on order.
fn story(project: &Project) -> Vec<String> {
    let track = |at: u32| project.tracks[at as usize].name.clone();
    let clip = |at: u32| project.clips[at as usize].name.clone();
    let scene = |at: u32| project.scenes[at as usize].name.clone();
    let control = |at: u32| project.controls[at as usize].name.clone();
    let mut story = vec![];
    for on in &project.tracks {
        for placed in &on.placements {
            let (at, _) = placed.at.ratio();
            story.push(format!("{} plays {} at {at}", on.name, clip(placed.clip)));
        }
        for device in &on.devices {
            if let Some(by) = device.listens_to() {
                story.push(format!("{} listens to {}", on.name, track(by)));
            }
        }
    }
    for row in &project.scenes {
        for (slot, on) in row.slots.iter().zip(&project.tracks) {
            let does = match *slot {
                Slot::Clip(which) => clip(which),
                other => format!("{other:?}"),
            };
            if *slot != Slot::Empty {
                story.push(format!("{} has {} do {does}", row.name, on.name));
            }
        }
    }
    for turns in &project.controls {
        let place = project.device_at(turns.turns.part);
        let (track, device) = place.expect("a device");
        let on = &project.tracks[track];
        let device = &on.devices[device];
        story.push(format!("{} turns {} {:?}", turns.name, on.name, device.id));
    }
    for mapping in &project.mappings {
        let does = match mapping.does {
            Does::LaunchScene(row) => format!("launches {}", scene(row)),
            Does::LaunchSlot { track: on, row } => {
                format!("launches {} on {}", scene(row), track(on))
            }
            Does::StopTrack(on) => format!("stops {}", track(on)),
            Does::BackToArrangement(on) => format!("hands back {:?}", on.map(track)),
            Does::Turn(which) => format!("turns {}", control(which)),
            Does::Volume(on) => format!("volume of {:?}", on.map(track)),
            Does::Pan(on) => format!("pan of {:?}", on.map(track)),
            Does::Mute(on) => format!("mutes {:?}", on.map(track)),
            Does::Solo(on) => format!("solos {}", track(on)),
            other => format!("{other:?}"),
        };
        story.push(format!("{:?} {does}", mapping.trigger));
    }
    story.sort();
    story
}

fn everything() -> Project {
    Project::from_text(EVERYTHING).expect("it opens")
}

/// The song as it is written now, taken apart.
fn written() -> Value {
    serde_json::from_str(&everything().to_text()).expect("it is JSON")
}

fn read(value: &Value) -> Result<Project, OpenError> {
    Project::from_text(&value.to_string())
}

/// Whatever is in a list, by its name.
fn named<'a>(list: &'a Value, name: &str) -> &'a Value {
    let mut list = list.as_array().into_iter().flatten();
    let part = list.find(|part| part["name"] == name);
    part.expect("it is in the list")
}

#[test]
fn a_song_says_what_belongs_together() {
    let song = everything();
    let told = story(&song);
    for expected in [
        "Voice plays Voice at 4",
        "Voice plays Kick at 16",
        "Voice listens to Drums",
        "Bass listens to Voice",
        "In has Drums do Kick",
        "Out has Drums do Stop",
        "Out has Voice do Voice",
        "Out has Bass do BackToArrangement",
        "Hole has Voice do Unused",
    ] {
        let is_there = told.iter().any(|line| line == expected);
        assert!(is_there, "{expected} is not in {told:#?}");
    }
    assert_eq!(song.mappings.len(), 14);
    assert_eq!(song.unknown["mood"], json!(["dark", 7]));
    assert_eq!(song.tracks[2].unknown["color"], "#c33");
    assert_eq!(song.tracks[1].nudge_microseconds, -10_000);
    let serum = &song.tracks[1].devices[0];
    assert_eq!(serum.settings["id"], "56534558667350736572756D20320000");
    assert_eq!(serum.settings["state"], "AAECAw==");
    let strange = &song.tracks[1].devices[4];
    let settings = json!({"id": 7, "by": 1, "deep": {"er": [1, 2]}});
    assert_eq!(Value::Object(strange.settings.clone()), settings);

    let named = |name: &str| song.tracks.iter().position(|on| on.name == name).unwrap();
    let [drums, voice, bass, back, group] =
        ["Drums", "Voice", "Bass", "Return 1", "Track 5"].map(named);
    assert_eq!(song.tracks[drums].into, u32::try_from(group).ok());
    let sends = [voice, bass].map(|on| {
        let [send] = song.tracks[on].sends[..] else {
            panic!("it has one");
        };
        (send.to as usize, send.volume, send.before_volume)
    });
    assert_eq!(sends, [(back, -6.0, false), (back, -12.5, true)]);
    let turns = |name: &str| {
        let control = song.controls.iter().find(|control| control.name == name);
        control.unwrap().turns.what.clone()
    };
    assert_eq!(turns("Cutoff"), What::Number(4_000_000_007));
    assert_eq!(turns("Drums drive"), What::Name("oversampling".into()));
    assert_eq!((song.tempos.len(), song.meters.len()), (2, 1));
    assert!(song.region.on);
}

/// Nothing changes in a file that is opened and saved.
#[test]
fn a_song_is_written_as_it_was() {
    for text in [
        EVERYTHING,
        include_str!("songs/4-sounds.json"),
        include_str!("songs/4-all.json"),
        include_str!("songs/4-lost-lane.json"),
        include_str!("songs/4-lost-input.json"),
    ] {
        assert_eq!(Project::from_text(text).unwrap().to_text(), text);
    }
}

/// There is one version, until somebody else has a song.
#[test]
fn a_song_of_any_other_version_is_refused() {
    for (version, why) in [
        (
            json!(0),
            "an older version wrote this song, and this program can't open it any more (format 0)",
        ),
        (
            json!(3),
            "an older version wrote this song, and this program can't open it any more (format 3)",
        ),
        (json!(5), "a newer version wrote this song (format 5)"),
    ] {
        let mut file = written();
        file["version"] = version;
        // Whatever else it has or needs, this is what is wrong with it.
        file["needs"] = json!(["smell"]);
        file["tracks"] = json!(4);
        assert_eq!(read(&file).unwrap_err().to_string(), why);
    }
    for version in [json!(null), json!("4"), json!(4.5), json!(-4), json!([4])] {
        let mut file = written();
        file["version"] = version;
        assert_eq!(read(&file), Err(OpenError::NotASong));
    }
}

#[test]
fn a_file_has_the_same_story_whatever_order_its_parts_are_in() {
    let mut file = written();
    let before = story(&read(&file).unwrap());
    for list in ["tracks", "clips", "scenes", "controls", "mappings"] {
        file[list].as_array_mut().unwrap().reverse();
    }
    for track in file["tracks"].as_array_mut().unwrap() {
        track["devices"].as_array_mut().unwrap().reverse();
    }
    let shuffled = read(&file).unwrap();
    assert_eq!(shuffled.tracks[0].name, "Track 5");
    assert_eq!(story(&shuffled), before);
}

#[test]
fn a_part_can_be_added_by_hand_without_touching_the_others() {
    let mut file = written();
    let before = story(&read(&file).unwrap());
    let clips = file["clips"].as_array_mut().unwrap();
    clips.insert(0, json!({"name": "New", "length": "4"}));
    let tracks = file["tracks"].as_array_mut().unwrap();
    tracks.insert(0, json!({"name": "Newer"}));
    let song = read(&file).unwrap();
    assert_eq!((song.clips.len(), song.tracks.len()), (4, 6));
    assert_eq!(story(&song), before);
}

#[test]
fn ids_are_all_different_and_stay() {
    let mut song = everything();
    let ids = |song: &Project| {
        let mut ids: BTreeMap<Id, String> = BTreeMap::new();
        let mut parts = vec![];
        parts.extend(song.clips.iter().map(|clip| (clip.id, &clip.name)));
        parts.extend(song.scenes.iter().map(|row| (row.id, &row.name)));
        parts.extend(song.controls.iter().map(|on| (on.id, &on.name)));
        for track in &song.tracks {
            parts.push((track.id, &track.name));
            parts.extend(track.devices.iter().map(|device| (device.id, &device.kind)));
        }
        let count = parts.len();
        ids.extend(parts.into_iter().map(|(id, name)| (id, name.clone())));
        assert_eq!(ids.len(), count, "two parts have the same id");
        ids
    };
    let before = ids(&song);
    assert_eq!(ids(&Project::from_text(&song.to_text()).unwrap()), before);
    for edit in [
        Edit::AddTrack,
        Edit::AddScene,
        Edit::NewClip { track: 0, row: 2 },
        Edit::RemoveTrack(0),
        Edit::RemoveScene(1),
    ] {
        song.apply(&edit);
    }
    let after = ids(&song);
    let kept = after.iter().filter(|(id, _)| before.contains_key(id));
    assert_eq!(
        kept.count(),
        before.len() - 5,
        "a track with two devices and a control, and a scene are gone"
    );
    for (id, name) in &after {
        assert!(before.get(id).is_none_or(|was| was == name));
    }
}

#[test]
fn a_copy_is_told_apart_from_what_it_is_a_copy_of() {
    // Whoever copies a part inside a file copies its id too. The first keeps it.
    let mut file = written();
    let voice = named(&file["tracks"], "Voice").clone();
    file["tracks"].as_array_mut().unwrap().push(voice.clone());
    let song = read(&file).unwrap();
    assert_eq!(song.tracks[1].name, song.tracks[5].name);
    assert_eq!(voice["id"], song.tracks[1].id.to_string());
    assert_ne!(song.tracks[1].id, song.tracks[5].id);
    assert_ne!(song.tracks[1].devices[0].id, song.tracks[5].devices[0].id);
    let place = song.device_at(song.controls[1].turns.part);
    assert_eq!(place.map(|(track, _)| track), Some(1));

    // And so does whoever copies a device in the program.
    let mut song = everything();
    let device = song.tracks[0].devices[1].clone();
    let change = project::Chain::Add {
        at: 2,
        device,
        control: None,
    };
    song.apply(&Edit::Chain { track: 0, change });
    let chain = &song.tracks[0].devices;
    assert_ne!(chain[1].id, chain[2].id);
    assert_eq!(Project::from_text(&song.to_text()).unwrap(), song);
}

#[test]
fn a_reference_to_nothing_is_refused_or_left_out() {
    let nobody = "00000000000000aa";
    let refused = |change: &dyn Fn(&mut Value), why: &str| {
        let mut file = written();
        change(&mut file);
        let Err(OpenError::Broken(reason)) = read(&file) else {
            panic!("{why} was accepted");
        };
        assert!(reason.contains(why), "{reason}");
    };
    refused(
        &|file| file["tracks"][1]["placements"][0]["clip"] = nobody.into(),
        "a clip on Voice that isn't there",
    );
    refused(
        &|file| file["scenes"][1]["slots"][nobody] = json!({"does": "stop"}),
        "on a track that isn't there",
    );
    refused(
        &|file| {
            let drums = file["tracks"][0]["id"].as_str().unwrap().to_owned();
            file["scenes"][0]["slots"][drums] = json!({"clip": nobody});
        },
        "that launches nothing",
    );
    refused(&|file| file["clips"][0]["id"] = "+f".into(), "id");

    // A lane or a pad for something that is gone does nothing, and is still in the file.
    let mut file = written();
    file["controls"][0]["turns"]["part"] = nobody.into();
    let song = read(&file).unwrap();
    assert_eq!(song.controls.len(), 2);
    let again: Value = serde_json::from_str(&song.to_text()).unwrap();
    assert_eq!(again["controls"], file["controls"]);
    let mut file = written();
    file["mappings"][2]["does"] = json!({"launch_scene": nobody});
    assert_eq!(read(&file).unwrap().mappings.len(), 13);
}

#[test]
fn a_song_that_needs_what_we_do_not_have_says_what() {
    let mut file = written();
    assert!(file.get("needs").is_none(), "nothing special");
    file["needs"] = json!(["smell", "taste"]);
    let error = read(&file).unwrap_err();
    assert_eq!(
        error,
        OpenError::Needs(vec!["smell".into(), "taste".into()])
    );
    assert!(error.to_string().contains("smell, taste"), "{error}");
    // Even if we can't read any of the rest.
    let file = json!({"format": "song", "version": 4, "needs": ["smell"], "tracks": 4});
    assert_eq!(read(&file), Err(OpenError::Needs(vec!["smell".into()])));
}

/// If we can't read what a song needs, we don't know whether we can play it as it was
/// meant. So it opens, says so, and keeps what was there for whoever can read it.
#[test]
fn what_a_song_needs_can_be_damaged() {
    let said = "something the song needs that can't be read";
    let twice = "something the song needs that can't be read (2 times)";
    // What is there, what is said of it, and what is there after it was saved.
    let cases = [
        // Nothing is wrong with this.
        (json!([]), None, None),
        // An entry is no name.
        (json!([5]), Some(said), Some(json!([5]))),
        (
            json!([null, { "name": "smell" }]),
            Some(twice),
            Some(json!([null, { "name": "smell" }])),
        ),
        // It is no list.
        (json!(null), Some(said), Some(json!(null))),
        (json!(5), Some(said), Some(json!(5))),
        (
            json!({ "smell": 1 }),
            Some(said),
            Some(json!({ "smell": 1 })),
        ),
        // This must never turn into the name of something.
        (json!("smell"), Some(said), Some(json!("smell"))),
    ];
    let whole = written();
    for (needs, expected, after) in cases {
        let mut file = whole.clone();
        file["needs"] = needs.clone();
        let opened = Project::read(&file.to_string()).unwrap();
        let mended: Vec<_> = opened.mended.iter().map(String::as_str).collect();
        assert_eq!(mended, expected.as_slice(), "{needs}");
        let text = opened.project.to_text();
        assert_eq!(
            text.matches("\"needs\"").count(),
            usize::from(after.is_some())
        );
        let mut again: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(again.get("needs"), after.as_ref(), "{needs}");
        // It can be saved like that, and stays as it is from then on.
        let next = Project::from_text(&text).unwrap();
        assert_eq!(next.to_text(), text, "{needs}");
        // Nothing else has changed.
        again.as_object_mut().unwrap().remove("needs");
        assert_eq!(again, whole, "{needs}");
    }
    // Whatever is wrong beside it, a name that we don't know is one.
    for needs in [json!([5, "smell"]), json!(["smell", null])] {
        let mut file = whole.clone();
        file["needs"] = needs;
        assert_eq!(read(&file), Err(OpenError::Needs(vec!["smell".into()])));
    }
}

#[test]
fn a_device_says_which_version_of_its_sound_it_has() {
    let mut song = everything();
    assert_eq!(written()["tracks"][0]["devices"][1].get("sound"), None);
    assert_eq!(song.tracks[4].devices[1].sound, 7);
    song.tracks[0].devices[1].sound = 3;
    let read = Project::from_text(&song.to_text()).unwrap();
    assert_eq!(read.tracks[0].devices[1].sound, 3);
    assert_eq!(read.tracks[0].devices[0].sound, 1);
}

#[test]
fn what_we_do_not_recognize_on_a_device_or_a_control_is_kept() {
    let mut file = written();
    file["tracks"][0]["devices"][0]["mood"] = "dark".into();
    file["controls"][0]["mood"] = "light".into();
    file["scenes"][0]["mood"] = "grey".into();
    let again: Value = serde_json::from_str(&read(&file).unwrap().to_text()).unwrap();
    assert_eq!(again, file);
}

/// The points can be identical in every way this version knows.
fn tagged_points(beats: &[u32]) -> Project {
    let mut file = written();
    let mut lane = vec![];
    let mut tempo = vec![];
    for (number, beat) in beats.iter().enumerate() {
        let at = beat.to_string();
        lane.push(json!({"at": at, "value": 0.5, "future": ["lane", number]}));
        tempo.push(json!({"at": at, "speed": "120", "future": ["tempo", number]}));
    }
    file["controls"][0]["steps"] = lane.into();
    file["tempos"] = tempo.into();
    read(&file).expect("a playable jump")
}

fn check_points(project: &Project, lane: Value, tempo: Value) {
    let file: Value = serde_json::from_str(&project.to_text()).expect("a song");
    let tags = |list: &Value| {
        let parts = list.as_array().expect("a list of points");
        let tags: Vec<_> = parts.iter().map(|part| part["future"].clone()).collect();
        Value::Array(tags)
    };
    assert_eq!(
        [tags(&file["controls"][0]["steps"]), tags(&file["tempos"])],
        [lane, tempo]
    );
    assert_eq!(
        read(&file).expect("a song"),
        *project,
        "as it will open again"
    );
}

fn in_lane(project: &mut Project, edit: project::LaneEdit) {
    let control = project.controls[0].id;
    project.apply(&Edit::Lane { control, edit });
}

#[test]
fn deleting_either_side_of_a_jump_keeps_what_belongs_to_the_other() {
    use project::{History, LaneEdit, TempoEdit};
    for (gone, kept) in [(0, 1), (1, 0)] {
        let original = tagged_points(&[4, 4]);
        let mut history = History::new(original.clone());
        history.edit("Delete points", |project| {
            in_lane(project, LaneEdit::Remove(gone));
            project.apply(&Edit::Tempo(TempoEdit::Remove(gone + 1)));
        });
        let check = |project: &Project| {
            check_points(project, json!([["lane", kept]]), json!([["tempo", kept]]));
        };
        check(history.now());
        assert!(history.undo());
        assert_eq!(history.now(), &original);
        assert!(history.redo());
        check(history.now());
    }
}

#[test]
fn a_point_moved_onto_or_off_a_jump_takes_its_own_fields() {
    use project::{LaneEdit, TempoEdit};
    use timing::Quarters;
    let mut project = tagged_points(&[4, 8]);
    for (step, beat) in [(0, 8), (1, 12), (1, 8), (0, 4)] {
        let at = Quarters::whole(beat);
        let moved = LaneEdit::Change {
            step,
            at,
            value: 0.25,
        };
        in_lane(&mut project, moved);
        let moved = TempoEdit::Change {
            point: step + 1,
            at,
            speed: Quarters::whole(130),
        };
        project.apply(&Edit::Tempo(moved));
        check_points(
            &project,
            json!([["lane", 0], ["lane", 1]]),
            json!([["tempo", 0], ["tempo", 1]]),
        );
    }
}

#[test]
fn a_drag_past_another_point_stops_there_and_keeps_all_three_in_order() {
    use project::{LaneEdit, TempoEdit};
    use timing::Quarters;
    let mut project = tagged_points(&[1, 2, 3]);
    for (step, beat) in [(2, 1), (0, 3)] {
        let at = Quarters::whole(beat);
        let value = 0.5;
        in_lane(&mut project, LaneEdit::Change { step, at, value });
        project.apply(&Edit::Tempo(TempoEdit::Change {
            point: step + 1,
            at,
            speed: Quarters::whole(120),
        }));
    }
    let file: Value = serde_json::from_str(&project.to_text()).unwrap();
    for list in [&file["controls"][0]["steps"], &file["tempos"]] {
        for point in list.as_array().unwrap() {
            assert_eq!(point["at"], "2");
        }
    }
    check_points(
        &project,
        json!([["lane", 0], ["lane", 1], ["lane", 2]]),
        json!([["tempo", 0], ["tempo", 1], ["tempo", 2]]),
    );
}

#[test]
fn adding_at_a_deleted_point_does_not_bring_its_fields_back() {
    use project::{LaneEdit, Step, TempoEdit, TempoPoint};
    use timing::Quarters;
    let mut project = tagged_points(&[4]);
    in_lane(&mut project, LaneEdit::Remove(0));
    project.apply(&Edit::Tempo(TempoEdit::Remove(1)));
    let at = Quarters::whole(4);
    in_lane(&mut project, LaneEdit::Add(Step::new(at, 0.6)));
    let new = TempoPoint {
        at,
        speed: Quarters::whole(130),
        ramp: false,
    };
    project.apply(&Edit::Tempo(TempoEdit::Add(new)));
    check_points(&project, json!([null]), json!([null]));
}

#[test]
fn changing_a_tempo_does_not_erase_what_was_written_on_beat_zero() {
    use project::TempoEdit;
    let mut project = tagged_points(&[0, 0, 4]);
    project.apply(&Edit::Tempo(TempoEdit::Remove(1)));
    check_points(
        &project,
        json!([["lane", 0], ["lane", 1], ["lane", 2]]),
        json!([["tempo", 0], ["tempo", 1]]),
    );
}

#[test]
fn a_refused_tempo_edit_changes_nothing_about_its_fields() {
    use project::TempoEdit;
    use timing::Quarters;
    let mut project = tagged_points(&[4, 4]);
    let before = project.clone();
    project.apply(&Edit::Tempo(TempoEdit::Change {
        point: 1,
        at: Quarters::new(1, 100_000).unwrap(),
        speed: Quarters::whole(120),
    }));
    assert_eq!(project, before);
}

#[test]
fn a_single_string_never_becomes_a_requirement_beside_the_real_ones() {
    for name in ["future", "slice-pads"] {
        let mut raw: Value = serde_json::from_str(include_str!("songs/4-slices.json")).unwrap();
        raw["needs"] = json!(name);
        for _ in 0..3 {
            let opened = Project::read(&raw.to_string()).unwrap();
            assert_eq!(
                opened.mended,
                ["something the song needs that can't be read"]
            );
            assert_eq!(opened.project.banks.len(), 1);
            assert_eq!(opened.project.maps.len(), 1);
            raw = serde_json::from_str(&opened.project.to_text()).unwrap();
            assert_eq!(raw["needs"], json!(["beat-map", "slice-pads", [name]]));
        }
    }
}
