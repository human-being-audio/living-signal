//! What an edit does to whatever it lands on.

use project::{
    Address, Chain, Clip, Control, Device, Does, Edit, Id, Mapping, Mix, Named, Note, Placement,
    Project, Region, Row, Slot, Track, Trigger, What,
};
use serde_json::json;
use timing::{Loop, Quarters};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

#[test]
fn a_failed_or_repeated_first_clip_cannot_leave_an_extra_track() {
    let mut song = Project::default();
    let original = song.clone();
    let invalid = Edit::FirstClip { at: Some(q(-1, 1)) };
    assert!(song.try_apply(&invalid).is_err());
    assert_eq!(song, original);
    let first = Edit::FirstClip { at: None };
    for initial in [Edit::AddTrack, Edit::AddScene, first.clone()] {
        let mut song = original.clone();
        song.try_apply(&initial).unwrap();
        let before = song.clone();
        song.try_apply(&first).unwrap();
        assert_eq!(song, before);
    }
}

/// In sixteenths.
fn note(at: i64, length: i64, key: u8) -> Note {
    Note {
        at: q(at, 4),
        length: q(length, 4),
        key,
        ..Note::default()
    }
}

/// In beats.
fn placed(clip: u32, at: i64, length: i64, offset: i64) -> Placement {
    Placement {
        clip,
        at: q(at, 1),
        length: q(length, 1),
        offset: q(offset, 1),
        ..Placement::default()
    }
}

fn project(notes: &[Note], placements: Vec<Placement>) -> Project {
    let clip = || {
        let clip = Clip {
            length: q(4, 1),
            notes: notes.to_vec(),
            ..Clip::default()
        };
        clip.numbered()
    };
    Project {
        clips: vec![clip(), clip()].into(),
        tracks: vec![
            Track {
                placements,
                ..Track::default()
            },
            Track::default(),
        ]
        .into(),
        scenes: vec![Row::default()].into(),
        ..Project::default()
    }
}

/// The edited project, which can always be played.
fn edited(project: &Project, edit: &Edit) -> Project {
    let mut edited = project.clone();
    edited.apply(edit);
    edited.song(48_000).expect("it can be played");
    edited
}

fn notes_after(before: &[Note], remove: Vec<u32>, add: Vec<Note>) -> Vec<Note> {
    let edit = Edit::Notes {
        clip: 0,
        remove,
        add,
    };
    let mut notes = edited(&project(before, vec![]), &edit).clips[0]
        .notes
        .clone();
    notes.sort_by_key(|note| (note.at, note.key));
    notes
}

#[test]
fn a_new_note_wins_over_what_is_under_it() {
    let before = vec![
        note(0, 4, 60),
        note(4, 4, 60),
        note(12, 2, 60),
        note(3, 4, 64),
    ];
    let after = notes_after(&before, vec![], vec![note(2, 6, 60)]);
    let expected = [
        note(0, 2, 60),
        note(2, 6, 60),
        note(3, 4, 64),
        note(12, 2, 60),
    ];
    assert_eq!(after, expected, "cut short, replaced, or on another key");
}

#[test]
fn notes_are_moved_by_taking_them_out_and_putting_them_back() {
    let chord = vec![note(0, 4, 60), note(4, 4, 60)];
    let after = notes_after(&chord, vec![1, 2], vec![note(2, 4, 60), note(6, 4, 60)]);
    assert_eq!(after, [note(2, 4, 60), note(6, 4, 60)]);
}

#[test]
fn notes_stay_inside_their_clip() {
    let add = vec![
        note(14, 8, 60),
        note(16, 1, 61),
        note(-2, 4, 62),
        note(0, 0, 63),
        note(0, 1, 200),
    ];
    assert_eq!(notes_after(&[], vec![], add), [note(14, 2, 60)]);
}

#[test]
fn the_highest_and_the_lowest_key_are_like_any_other() {
    let before = project(&[note(2, 4, 127), note(8, 2, 0)], vec![]);
    let before = Project::from_text(&before.to_text()).unwrap();
    let length = |length| Edit::Length { clip: 0, length };
    let longer = edited(&before, &length(q(8, 1)));
    assert_eq!(longer.clips[0].notes, before.clips[0].notes);
    let shorter = edited(&before, &length(q(1, 1)));
    assert_eq!(shorter.clips[0].notes, [note(2, 2, 127)]);
}

#[test]
fn a_shorter_clip_loses_what_no_longer_fits() {
    let before = project(
        &[note(2, 4, 60), note(8, 2, 60)],
        vec![placed(0, 0, 8, 3), placed(1, 8, 8, 3)],
    );
    let length = |length| Edit::Length { clip: 0, length };
    let after = edited(&before, &length(q(1, 1)));
    assert_eq!(after.clips[0].notes, [note(2, 2, 60)]);
    // It can't start outside the clip any more.
    assert_eq!(after.tracks[0].placements[0].offset, q(0, 1));
    assert_eq!(
        after.tracks[0].placements[1].offset,
        q(3, 1),
        "another clip"
    );
    let longer = edited(&before, &length(q(8, 1)));
    assert_eq!(longer.clips[0].notes, before.clips[0].notes);
    let nonsense = edited(&before, &length(q(0, 1)));
    assert_eq!(nonsense, before);
}

fn placements_after(
    before: Vec<Placement>,
    remove: Vec<(usize, Placement)>,
    add: Vec<(usize, Placement)>,
) -> [Vec<Placement>; 2] {
    let after = edited(&project(&[], before), &Edit::Place { remove, add });
    [0, 1].map(|track: usize| after.tracks[track].placements.clone())
}

#[test]
fn a_clip_placed_in_the_middle_of_another_cuts_it_in_two() {
    let long = placed(0, 0, 16, 1);
    let [after, _] = placements_after(vec![long], vec![], vec![(0, placed(1, 6, 4, 0))]);
    let expected = [
        placed(0, 0, 6, 1),
        placed(1, 6, 4, 0),
        // It goes on where it would have been: 1 + 10 beats into 4.
        placed(0, 10, 6, 3),
    ];
    assert_eq!(after, expected);
}

#[test]
fn a_clip_covers_others_and_can_change_tracks() {
    let before = vec![placed(0, 0, 4, 0), placed(0, 4, 4, 0), placed(0, 8, 4, 0)];
    let moved = before[2];
    let [first, second] = placements_after(
        before.clone(),
        vec![(0, moved)],
        vec![(1, placed(0, 2, 4, 0))],
    );
    assert_eq!(first, before[..2]);
    assert_eq!(second, [placed(0, 2, 4, 0)]);
    let [first, _] = placements_after(before, vec![], vec![(0, placed(1, 0, 10, 0))]);
    assert_eq!(first, [placed(1, 0, 10, 0), placed(0, 10, 2, 2)]);
}

#[test]
fn clips_with_a_gap_between_them_do_not_touch() {
    let before = vec![placed(0, 0, 2, 0), placed(0, 12, 2, 0)];
    let new = placed(1, 6, 4, 0);
    let [after, _] = placements_after(before.clone(), vec![], vec![(0, new)]);
    assert_eq!(after, [before[0], new, before[1]]);
}

#[test]
fn undoing_an_edit_says_what_it_was() {
    let one = vec![note(0, 1, 60)];
    let notes = |remove: &[u32], add: &[Note]| Edit::Notes {
        clip: 0,
        remove: remove.to_vec(),
        add: add.to_vec(),
    };
    let clip = [(0, placed(0, 0, 4, 0))];
    let clips = |remove: &[(usize, Placement)], add: &[(usize, Placement)]| Edit::Place {
        remove: remove.to_vec(),
        add: add.to_vec(),
    };
    for (edit, name) in [
        (notes(&[], &one), "Add notes"),
        (notes(&[1], &[]), "Delete notes"),
        (notes(&[1], &one), "Change notes"),
        (clips(&[], &clip), "Add clips"),
        (clips(&clip, &[]), "Delete clips"),
        (clips(&clip, &clip), "Move clips"),
        (Edit::NewClip { track: 0, row: 0 }, "New clip"),
    ] {
        assert_eq!(edit.name(), name);
    }
}

#[test]
fn clips_that_make_no_sense_are_not_placed() {
    let add = vec![
        (0, placed(9, 0, 4, 0)),
        (0, placed(0, -4, 4, 0)),
        (0, placed(0, 0, 0, 0)),
        (0, placed(0, 0, 4, 4)),
        (7, placed(0, 0, 4, 0)),
    ];
    assert_eq!(placements_after(vec![], vec![], add), [vec![], vec![]]);
}

#[test]
fn a_new_clip_goes_into_its_slot_and_fills_up_the_row() {
    let before = project(&[], vec![]);
    let after = edited(&before, &Edit::NewClip { track: 1, row: 0 });
    assert_eq!(after.scenes[0].slots, [Slot::Empty, Slot::Clip(2)]);
    assert_eq!(after.clips[2].length, q(4, 1));
    assert_eq!(after.clips[2].name, "Clip 1");
    let again = edited(&after, &Edit::NewClip { track: 0, row: 0 });
    assert_eq!(again.clips[3].name, "Clip 2");
    // One that is taken keeps its clip.
    let same = edited(&again, &Edit::NewClip { track: 0, row: 0 });
    assert_eq!(same, again);
    let nowhere = edited(&before, &Edit::NewClip { track: 2, row: 0 });
    assert_eq!(nowhere, before);
    let emptied = Edit::Slot {
        track: 1,
        row: 0,
        slot: Slot::Empty,
    };
    let emptied = edited(&after, &emptied);
    assert_eq!(emptied.scenes[0].slots, [Slot::Empty; 2]);
    assert_eq!(emptied.clips.len(), 3, "a clip can be in other places too");
}

#[test]
fn a_new_clip_goes_onto_the_arrangement() {
    let before = project(&[], vec![placed(0, 0, 8, 0)]);
    let after = edited(
        &before,
        &Edit::NewClipAt {
            track: 0,
            at: q(4, 1),
        },
    );
    let expected = [placed(0, 0, 4, 0), placed(2, 4, 4, 0)];
    assert_eq!(after.tracks[0].placements, expected);
    assert_eq!(after.clips[2].name, "Clip 1");
    let nowhere = edited(
        &before,
        &Edit::NewClipAt {
            track: 7,
            at: q(4, 1),
        },
    );
    assert_eq!(nowhere, before);
}

#[test]
fn scenes_and_tracks_are_added_at_the_end() {
    let before = project(&[], vec![]);
    let after = edited(&before, &Edit::AddScene);
    assert_eq!(
        (after.scenes.len(), after.scenes[1].name.as_str()),
        (2, "Scene 2")
    );
    let after = edited(&before, &Edit::AddTrack);
    assert_eq!(
        (after.tracks.len(), after.tracks[2].name.as_str()),
        (3, "Track 3")
    );
    assert_eq!(after.tracks[2].devices[0].kind, "bass", "it makes a sound");
}

#[test]
fn the_arrangement_ends_with_its_last_clip() {
    assert_eq!(project(&[], vec![]).end(), q(0, 1));
    let project = project(&[], vec![placed(0, 8, 4, 0), placed(0, 0, 4, 0)]);
    assert_eq!(project.end(), q(12, 1));
}

#[test]
fn the_middle_of_the_mix_leaves_sound_exactly_as_it_was() {
    let before = project(&[], vec![]);
    assert_eq!(before.gains(), [[1.0; 2]; 3], "two tracks and the whole");
    let [one, two] = [0, 1].map(|track| before.tracks[track].id);
    let set = |project: &Project, part, what, to: f64| edited(project, &Edit::set(part, what, to));
    let near = |gains: Vec<[f32; 2]>, expected: [[f32; 2]; 3]| {
        let pairs = gains.iter().flatten().zip(expected.iter().flatten());
        for (gain, expected) in pairs {
            assert!((gain - expected).abs() < 1e-3, "{gains:?} {expected}");
        }
    };
    let quieter = set(&before, one, What::VOLUME, -6.0206);
    near(quieter.gains(), [[0.5; 2], [1.0; 2], [1.0; 2]]);
    let right = set(&quieter, one, What::PAN, 0.5);
    near(right.gains(), [[0.25, 0.5], [1.0; 2], [1.0; 2]]);
    let left = set(&before, before.master.id, What::PAN, -1.0);
    near(left.gains(), [[1.0; 2], [1.0; 2], [1.0, 0.0]]);
    let silent = set(&before, two, What::VOLUME, -200.0);
    assert_eq!(silent.tracks[1].mix.volume, Mix::QUIETEST);
    near(silent.gains(), [[1.0; 2], [0.0; 2], [1.0; 2]]);
    let loud = set(&before, two, What::VOLUME, 200.0);
    assert_eq!(loud.tracks[1].mix.volume, Mix::LOUDEST);
    assert_eq!(set(&before, two, What::VOLUME, f64::NAN), before);
    assert_eq!(set(&before, two, What::PAN, f64::NAN), before);
    let nobody = Edit::set(Id::new(), What::MUTED, true);
    assert_eq!(edited(&before, &nobody), before);
}

#[test]
fn solo_silences_the_others_and_mute_wins() {
    let mut project = project(&[], vec![]);
    let heard = |project: &Project| -> Vec<bool> {
        project.gains().iter().map(|gain| gain[0] > 0.0).collect()
    };
    let first = project.tracks[0].id;
    let mute = |on: bool| Edit::set(first, What::MUTED, on);
    let solo = |track| Edit::Solo { track, on: true };
    let mut set = |edit| {
        project.apply(&edit);
        heard(&project)
    };
    assert_eq!(set(mute(true)), [false, true, true]);
    assert_eq!(set(mute(false)), [true; 3]);
    assert_eq!(set(solo(1)), [false, true, true]);
    assert_eq!(set(solo(0)), [true; 3]);
    assert_eq!(set(mute(true)), [false, true, true]);
}

#[test]
fn a_mix_that_could_hurt_ears_is_not_opened() {
    let mut project = project(&[], vec![]);
    project.tracks[0].mix.volume = 60.0;
    Project::from_text(&project.to_text()).unwrap_err();
    project.tracks[0].mix.volume = 6.0;
    project.tracks[0].mix.pan = -3.0;
    Project::from_text(&project.to_text()).unwrap_err();
    project.tracks[0].mix.pan = -1.0;
    assert_eq!(Project::from_text(&project.to_text()).unwrap(), project);
}

#[test]
fn a_loop_is_a_part_of_the_song_that_is_at_least_a_beat_long() {
    let region = |at, length, on| Region {
        at: q(at, 1),
        length: q(length, 1),
        on,
    };
    let set = |region| edited(&project(&[], vec![]), &Edit::Loop(region));
    let project = set(region(8, 16, true));
    assert_eq!(project.looping(), Loop::new(q(8, 1), q(24, 1)));
    assert_eq!(Project::from_text(&project.to_text()).unwrap(), project);
    assert!(project.to_text().contains("\"loop\": {"));
    assert_eq!(set(region(8, 16, false)).looping(), None);
    assert_eq!(set(region(-3, 0, true)).region, region(0, 1, true));

    for (at, length) in [(-1, 4), (0, 0), (0, -4), (i64::MAX, i64::MAX)] {
        let mut broken = project.clone();
        broken.region = region(at, length, false);
        Project::from_text(&broken.to_text()).unwrap_err();
    }
    let empty = r#"{"format": "song", "version": 4}"#;
    assert_eq!(Project::from_text(empty).unwrap().looping(), None);
}

/// Three tracks, with a control on each and pads for everything.
fn mapped() -> Project {
    let by = |track: u32| {
        Device::new(
            "ducker",
            [("by".to_owned(), json!(track))].into_iter().collect(),
        )
    };
    let track = |name: &str, devices| Track {
        name: name.into(),
        devices,
        ..Track::default()
    };
    let tracks = vec![
        track("One", vec![by(1), by(2)]),
        track("Two", vec![Device::new("gate", serde_json::Map::new())]),
        track("Three", vec![by(0)]),
    ];
    let control = |track: &Track| Control {
        turns: Address::new(track.devices[0].id, ""),
        ..Control::default()
    };
    let all = [
        Does::PlayOrStop,
        Does::LaunchScene(0),
        Does::LaunchScene(1),
        Does::LaunchSlot { track: 1, row: 0 },
        Does::LaunchSlot { track: 2, row: 1 },
        Does::StopTrack(0),
        Does::StopTrack(1),
        Does::BackToArrangement(None),
        Does::BackToArrangement(Some(2)),
        Does::Turn(1),
        Does::Turn(2),
        Does::Volume(None),
        Does::Volume(Some(1)),
        Does::Pan(Some(2)),
        Does::Mute(Some(1)),
        Does::Mute(Some(0)),
        Does::Solo(2),
    ];
    let mappings = (0..).zip(all).map(|(key, does)| Mapping {
        trigger: Trigger::Note { channel: 0, key },
        does,
    });
    let row = |name: &str, slots: &[Slot]| Row {
        name: name.into(),
        slots: slots.to_vec(),
        ..Row::default()
    };
    Project {
        clips: vec![Clip {
            length: q(4, 1),
            ..Clip::default()
        }]
        .into(),
        scenes: vec![
            row(
                "First",
                &[Slot::Stop, Slot::Clip(0), Slot::BackToArrangement],
            ),
            row("Second", &[Slot::Stop]),
        ]
        .into(),
        controls: tracks.iter().map(control).collect(),
        tracks: tracks.into(),
        mappings: mappings.collect(),
        ..Project::default()
    }
}

/// The track of the device that each control turns, and its place there.
fn places(project: &Project) -> Vec<(usize, usize)> {
    let controls = project.controls.iter();
    let places = controls.map(|control| project.device_at(control.turns.part));
    places.map(|place| place.expect("a device")).collect()
}

fn does(project: &Project) -> Vec<Does> {
    project.mappings.iter().map(|on| on.does).collect()
}

#[test]
fn everything_about_the_other_tracks_stays_with_them_when_one_is_removed() {
    let before = mapped();
    let after = edited(&before, &Edit::RemoveTrack(1));
    let names: Vec<_> = after.tracks.iter().map(|track| &track.name).collect();
    assert_eq!(names, ["One", "Three"]);
    let slots = [Slot::Stop, Slot::BackToArrangement];
    assert_eq!(after.scenes[0].slots, slots);
    assert_eq!(after.scenes[1].slots, [Slot::Stop]);
    assert_eq!(places(&after), [(0, 0), (1, 0)]);
    let left = [
        Does::PlayOrStop,
        Does::LaunchScene(0),
        Does::LaunchScene(1),
        Does::LaunchSlot { track: 1, row: 1 },
        Does::StopTrack(0),
        Does::BackToArrangement(None),
        Does::BackToArrangement(Some(1)),
        Does::Turn(1),
        Does::Volume(None),
        Does::Pan(Some(1)),
        Does::Mute(Some(0)),
        Does::Solo(1),
    ];
    assert_eq!(does(&after), left);
    let by = |track: usize, device: usize| after.tracks[track].devices[device].settings.get("by");
    let listens = [by(0, 0), by(0, 1), by(1, 0)];
    assert_eq!(listens, [None, Some(&json!(1)), Some(&json!(0))]);
    assert_eq!(edited(&before, &Edit::RemoveTrack(3)), before);
}

#[test]
fn pads_follow_their_scenes_when_one_is_removed() {
    let before = mapped();
    let after = edited(&before, &Edit::RemoveScene(0));
    assert!(after.scenes.iter().eq(before.scenes.iter().skip(1)));
    let left = [
        Does::PlayOrStop,
        Does::LaunchScene(0),
        Does::LaunchSlot { track: 2, row: 0 },
        Does::StopTrack(0),
        Does::StopTrack(1),
        Does::BackToArrangement(None),
        Does::BackToArrangement(Some(2)),
        Does::Turn(1),
        Does::Turn(2),
    ];
    assert_eq!(does(&after)[..left.len()], left);
    assert_eq!(edited(&before, &Edit::RemoveScene(2)), before);
}

#[test]
fn anything_can_be_named_and_always_has_a_name() {
    let before = mapped();
    let named = |what, name: &str| {
        let name = name.into();
        edited(&before, &Edit::Name { what, name })
    };
    let drums = named(Named::Track(1), "  Drums\n");
    assert_eq!(drums.tracks[1].name, "Drums");
    assert_eq!(named(Named::Scene(0), "Drop").scenes[0].name, "Drop");
    assert_eq!(named(Named::Clip(0), "Two\tstep").clips[0].name, "Two step");
    assert_eq!(named(Named::Track(1), " \n"), before);
    assert_eq!(named(Named::Clip(5), "Lost"), before);
    let long = named(Named::Track(0), &"é".repeat(1_000));
    assert_eq!(long.tracks[0].name, "é".repeat(100));
}

/// A chain of four, with controls on two of them.
fn chained() -> Project {
    let device = |kind: &str| {
        Device::new(
            kind,
            [("name".to_owned(), json!(kind))].into_iter().collect(),
        )
    };
    let devices = ["bass", "drive", "gate", "echo"].map(device);
    let control = |name: &str, device: usize| Control {
        name: name.into(),
        turns: Address::new(devices[device].id, ""),
        ..Control::default()
    };
    let turn = |key, control| Mapping {
        trigger: Trigger::Note { channel: 0, key },
        does: Does::Turn(control),
    };
    Project {
        controls: vec![control("Drive", 1), control("Echo", 3)],
        tracks: vec![Track {
            devices: devices.to_vec(),
            ..Track::default()
        }]
        .into(),
        mappings: vec![turn(1, 0), turn(2, 1)],
        ..Project::default()
    }
}

/// The chain, what each control turns by name, and which control each pad turns.
fn chain_of(project: &Project) -> (Vec<&str>, Vec<(&str, &str)>, Vec<Does>) {
    let devices = &project.tracks[0].devices;
    let kinds = devices.iter().map(|device| device.kind.as_str()).collect();
    let on = places(project).into_iter();
    let on = on.map(|(_, device)| devices[device].kind.as_str());
    let names = project.controls.iter().map(|control| control.name.as_str());
    let controls = names.zip(on);
    (kinds, controls.collect(), does(project))
}

#[test]
fn controls_stay_with_their_devices_when_the_chain_changes() {
    let before = chained();
    let changed = |change| edited(&before, &Edit::Chain { track: 0, change });
    let both = vec![("Drive", "drive"), ("Echo", "echo")];
    let pads = vec![Does::Turn(0), Does::Turn(1)];

    let after = changed(Chain::Move { from: 1, to: 3 });
    let order = vec!["bass", "gate", "echo", "drive"];
    assert_eq!(chain_of(&after), (order, both.clone(), pads.clone()));
    let after = changed(Chain::Move { from: 3, to: 1 });
    let order = vec!["bass", "echo", "drive", "gate"];
    assert_eq!(chain_of(&after), (order, both, pads));

    let after = changed(Chain::Remove(1));
    let order = vec!["bass", "gate", "echo"];
    let left = vec![("Echo", "echo")];
    assert_eq!(chain_of(&after), (order, left.clone(), vec![Does::Turn(0)]));
    let device = before.tracks[0].devices[2].clone();
    let after = changed(Chain::Replace {
        at: 1,
        device: device.clone(),
    });
    let order = vec!["bass", "gate", "gate", "echo"];
    assert_eq!(chain_of(&after), (order, left, vec![Does::Turn(0)]));

    let control = Some("More".to_owned());
    let after = changed(Chain::Add {
        at: 2,
        device: device.clone(),
        control,
    });
    let order = vec!["bass", "drive", "gate", "gate", "echo"];
    let all = vec![("Drive", "drive"), ("Echo", "echo"), ("More", "gate")];
    assert_eq!(
        chain_of(&after),
        (order, all, vec![Does::Turn(0), Does::Turn(1)])
    );

    for nothing in [
        Chain::Move { from: 1, to: 1 },
        Chain::Move { from: 4, to: 1 },
        Chain::Remove(4),
        Chain::Replace { at: 4, device },
    ] {
        assert_eq!(changed(nothing), before);
    }
}

#[test]
fn a_device_is_set_and_keeps_whatever_else_it_has() {
    let before = chained();
    let set = |at, name: &str, value| {
        let on = before.tracks[0].devices.get(at);
        let at = on.map_or_default(|on: &Device| Address::new(on.id, name));
        edited(&before, &Edit::Set { at, value })
    };
    let after = set(3, "beats", Some(json!("3/4")));
    let settings = json!({"name": "echo", "beats": "3/4"});
    assert_eq!(json!(after.tracks[0].devices[3].settings), settings);
    let after = set(3, "name", None);
    assert_eq!(json!(after.tracks[0].devices[3].settings), json!({}));
    assert_eq!(set(4, "name", None), before);
}

#[test]
fn a_device_brings_its_control_to_the_track_it_is_put_on() {
    let before = mapped();
    let change = Chain::Add {
        at: 0,
        device: Device::new("drive", serde_json::Map::new()),
        control: Some("More".into()),
    };
    let after = edited(&before, &Edit::Chain { track: 1, change });
    let places = places(&after);
    assert_eq!(places[3], (1, 0));
    assert_eq!(places[1], (1, 1), "the one behind it moved on");
    assert_eq!(after.controls[2], before.controls[2]);
}

#[test]
fn what_goes_on_is_one_step_with_what_it_goes_on_from() {
    let mut history = project::History::new(project(&[], vec![]));
    let name = |to: &'static str| move |project: &mut Project| project.name = to.into();
    history.edit("Rename", name("one"));
    history.undo();
    history.edit("Rename", name("two"));
    history.go_on(name("three"));
    assert_eq!(history.now().name, "three");
    assert!(history.undo());
    assert_eq!(history.now().name, "");
    assert!(!history.undo());
    history.redo();
    assert_eq!(history.now().name, "three");
}
