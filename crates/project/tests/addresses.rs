//! An address names a part by its id, so it stays true whatever happens around that part.
//! Every id here is written down by hand.

use project::{
    Address, Chain, Control, Device, Does, Edit, Format, History, Id, LaneEdit, Mapping, Project,
    Send, Settings, Step, Track, Trigger, What,
};
use serde_json::{Value, json};
use timing::Quarters;

const DRUMS: Id = Id::numbered(0x10);
const KICK: Id = Id::numbered(0x11);
const BASS: Id = Id::numbered(0x20);
const SYNTH: Id = Id::numbered(0x21);
const DRIVE: Id = Id::numbered(0x22);
const SHARE: Id = Id::numbered(0x23);
const ROOM: Id = Id::numbered(0x30);
const CLIPPER: Id = Id::numbered(0x40);
const NOBODY: Id = Id::numbered(0x99);

const DRIVEN: Id = Id::numbered(0x51);
const SWEPT: Id = Id::numbered(0x52);
const ROUNDED: Id = Id::numbered(0x53);

const VOLUME: &str = "volume";
const CUTOFF: u32 = 7;

/// Drums with a kick. A bass with a plugin and a drive, of which a share goes to a room.
/// Two lanes on the bass and one on the master, and a pad for each and for two faders.
fn song() -> Project {
    let device = |id, kind: &str| Device {
        id,
        ..Device::new(kind, Settings::new())
    };
    let synth = Device {
        id: SYNTH,
        ..Device::plugin(Format::Clap, "test.synth", "Synth", true)
    };
    let track = |id, name: &str, devices| Track {
        id,
        name: name.into(),
        devices,
        ..Track::default()
    };
    let share = Send {
        id: SHARE,
        to: 2,
        volume: -12.0,
        before_volume: true,
    };
    let control = |id, part, what: What| Control {
        id,
        turns: Address { part, what },
        steps: vec![Step::new(Quarters::ZERO, 0.5)],
        ..Control::default()
    };
    let pads = [
        Does::Turn(0),
        Does::Turn(1),
        Does::Turn(2),
        Does::Volume(Some(1)),
        Does::Mute(None),
    ];
    let pads = (0..).zip(pads).map(|(key, does)| Mapping {
        trigger: Trigger::Note { channel: 0, key },
        does,
    });
    Project {
        tracks: vec![
            track(DRUMS, "Drums", vec![device(KICK, "kick")]),
            Track {
                sends: vec![share],
                ..track(BASS, "Bass", vec![synth, device(DRIVE, "drive")])
            },
            track(ROOM, "Room", vec![]),
        ]
        .into(),
        master: Track {
            devices: vec![device(CLIPPER, "drive")],
            ..Project::default().master
        },
        controls: vec![
            control(DRIVEN, DRIVE, "oversampling".into()),
            control(SWEPT, SYNTH, CUTOFF.into()),
            control(ROUNDED, CLIPPER, "oversampling".into()),
        ],
        mappings: pads.collect(),
        ..Project::default()
    }
}

fn after(before: &Project, edit: &Edit) -> Project {
    let mut song = before.clone();
    song.apply(edit);
    let again = Project::from_text(&song.to_text());
    assert_eq!(again.as_ref(), Ok(&song), "{edit:?}");
    song
}

fn chain(track: usize, change: Chain) -> Edit {
    Edit::Chain { track, change }
}

/// A lane, the device that it turns, and the track and place where that is now.
type Lane = (Id, Id, Option<(usize, usize)>);

fn lanes(song: &Project) -> Vec<Lane> {
    let controls = song.controls.iter();
    let lanes = controls.map(|on| (on.id, on.turns.part, song.device_at(on.turns.part)));
    lanes.collect()
}

fn pads(song: &Project) -> Vec<Does> {
    song.mappings.iter().map(|pad| pad.does).collect()
}

#[test]
fn an_address_sets_what_it_names_and_nothing_else() {
    let before = song();
    let mut expected = before.clone();
    expected.tracks[1].mix.volume = -8.1;
    let set = |part, what, value: Value| after(&before, &Edit::set(part, what, value));
    assert_eq!(set(BASS, VOLUME, json!(-8.1)), expected);

    let mut expected = before.clone();
    expected.tracks[0].mix.pan = -0.3;
    assert_eq!(set(DRUMS, "pan", json!(-0.3)), expected);

    let mut expected = before.clone();
    expected.tracks[2].mix.muted = true;
    assert_eq!(set(ROOM, "muted", json!(true)), expected);
    let mute = Edit::set(ROOM, "muted", false);
    assert_eq!(after(&expected, &mute), before);

    let mut expected = before.clone();
    expected.master.mix.volume = 3.0;
    assert_eq!(set(before.master.id, VOLUME, json!(3)), expected);

    let mut expected = before.clone();
    expected.tracks[1].sends[0].volume = -4.5;
    assert_eq!(set(SHARE, VOLUME, json!(-4.5)), expected);

    let mut expected = before.clone();
    let settings = &mut expected.tracks[1].devices[1].settings;
    settings.insert("amount".into(), json!("3/4"));
    let driven = set(DRIVE, "amount", json!("3/4"));
    assert_eq!(driven, expected);
    let at = Address::new(DRIVE, "amount");
    let forget = Edit::Set { at, value: None };
    assert_eq!(after(&driven, &forget), before);
}

#[test]
fn nothing_is_set_further_than_it_goes() {
    let before = song();
    let set = |part, what, value: f64| after(&before, &Edit::set(part, what, value));
    let bits = |value: f32| value.to_bits();
    for (value, expected) in [(1e300, 6.0), (-1e300, -60.0)] {
        let (track, send) = (set(BASS, VOLUME, value), set(SHARE, VOLUME, value));
        assert_eq!(bits(track.tracks[1].mix.volume), bits(expected));
        assert_eq!(bits(send.tracks[1].sends[0].volume), bits(expected));
    }
    for (value, expected) in [(7.0, 1.0), (-7.0, -1.0)] {
        assert_eq!(
            bits(set(BASS, "pan", value).tracks[1].mix.pan),
            bits(expected)
        );
    }
}

/// A fader has a shorter number than an address carries. None is changed on its way.
#[test]
fn a_fader_ends_up_exactly_where_it_was_put() {
    let mut song = song();
    for step in 0..=6_600_u16 {
        let volume = f32::from(step) / 100.0 - 60.0;
        for value in [Value::from(f64::from(volume)), Value::from(volume)] {
            song.apply(&Edit::set(BASS, VOLUME, value));
            assert_eq!(song.tracks[1].mix.volume.to_bits(), volume.to_bits());
        }
    }
}

#[test]
fn an_address_that_names_nothing_does_nothing() {
    let before = song();
    let set = |part, what: What, value: Value| {
        let at = Address { part, what };
        let value = Some(value);
        assert_eq!(after(&before, &Edit::Set { at, value }), before);
    };
    set(NOBODY, VOLUME.into(), json!(-3));
    set(Id::NOBODY, "muted".into(), json!(true));
    // Neither a lane nor a pad can be turned.
    set(DRIVEN, VOLUME.into(), json!(-3));
    set(BASS, "warmth".into(), json!(1));
    set(BASS, "soloed".into(), json!(true));
    set(SHARE, "pan".into(), json!(1));
    set(BASS, 3.into(), json!(1));
    // Only a plugin knows its settings.
    set(SYNTH, CUTOFF.into(), json!(1));
    set(DRIVE, 0.into(), json!(1));
    for wrong in [json!("loud"), json!(null), json!(true), f64::NAN.into()] {
        set(BASS, VOLUME.into(), wrong.clone());
        set(BASS, "pan".into(), wrong.clone());
        set(SHARE, VOLUME.into(), wrong);
    }
    set(BASS, "muted".into(), json!(1));
    for part in [BASS, SHARE] {
        let at = Address::new(part, VOLUME);
        let forget = Edit::Set { at, value: None };
        assert_eq!(after(&before, &forget), before);
    }
    let nothing = Edit::Lane {
        control: NOBODY,
        edit: LaneEdit::Remove(0),
    };
    assert_eq!(after(&before, &nothing), before);
    assert_eq!(after(&before, &Edit::RemoveControl(NOBODY)), before);
    let at = Address::new(NOBODY, CUTOFF);
    let (name, value, line) = ("Cutoff".into(), 1.0, true);
    let nothing = Edit::Automate {
        at,
        name,
        value,
        line,
    };
    assert_eq!(after(&before, &nothing), before);
}

/// The same edits before and after everything has another place.
#[test]
fn an_address_follows_its_part_wherever_that_goes() {
    let first = Device {
        id: Id::numbered(0x60),
        ..Device::new("bass", Settings::new())
    };
    let add = Chain::Add {
        at: 0,
        device: first,
        control: None,
    };
    let turned = |song: &Project| {
        let edits = [
            Edit::set(BASS, VOLUME, -7.0),
            Edit::set(SHARE, VOLUME, -9.0),
            Edit::set(DRIVE, "amount", 2),
            Edit::Lane {
                control: SWEPT,
                edit: LaneEdit::Add(Step::new(Quarters::whole(4), 0.75)),
            },
        ];
        edits
            .iter()
            .fold(song.clone(), |song, edit| after(&song, edit))
    };
    // Where the bass is, then the drive, the synth and the drive of the master.
    for (edit, bass, drive, synth, whole) in [
        (Edit::Group(vec![0]), 2, (2, 1), (2, 0), (4, 0)),
        (Edit::RemoveTrack(0), 0, (0, 1), (0, 0), (2, 0)),
        (Edit::AddTrack, 1, (1, 1), (1, 0), (4, 0)),
        (
            chain(1, Chain::Move { from: 1, to: 0 }),
            1,
            (1, 0),
            (1, 1),
            (3, 0),
        ),
        (chain(1, add), 1, (1, 2), (1, 1), (3, 0)),
    ] {
        let moved = turned(&after(&song(), &edit));
        let expected = [
            (DRIVEN, DRIVE, Some(drive)),
            (SWEPT, SYNTH, Some(synth)),
            (ROUNDED, CLIPPER, Some(whole)),
        ];
        assert_eq!(lanes(&moved), expected, "{edit:?}");
        let turns = [Does::Turn(0), Does::Turn(1), Does::Turn(2)];
        assert_eq!(pads(&moved)[..3], turns, "{edit:?}");
        let track = &moved.tracks[bass];
        assert_eq!(track.id, BASS);
        assert_eq!(track.mix.volume.to_bits(), (-7.0_f32).to_bits());
        assert_eq!(track.sends[0].volume.to_bits(), (-9.0_f32).to_bits());
        assert_eq!(track.devices[drive.1].settings["amount"], json!(2));
        assert_eq!(moved.controls[1].steps.len(), 2);
        // It doesn't matter which came first.
        assert_eq!(after(&turned(&song()), &edit).controls, moved.controls);
    }
}

/// What turned a part goes with it, in one step, and comes back with it.
#[test]
fn deleting_a_part_takes_its_lanes_and_pads_along() {
    let fader = Does::Volume(Some(1));
    let whole = Does::Mute(None);
    for (edit, left, turns) in [
        (
            Edit::RemoveTrack(1),
            vec![(ROUNDED, CLIPPER, Some((2, 0)))],
            vec![Does::Turn(0), whole],
        ),
        (
            chain(1, Chain::Remove(1)),
            vec![
                (SWEPT, SYNTH, Some((1, 0))),
                (ROUNDED, CLIPPER, Some((3, 0))),
            ],
            vec![Does::Turn(0), Does::Turn(1), fader, whole],
        ),
        (
            chain(3, Chain::Remove(0)),
            vec![(DRIVEN, DRIVE, Some((1, 1))), (SWEPT, SYNTH, Some((1, 0)))],
            vec![Does::Turn(0), Does::Turn(1), fader, whole],
        ),
        (
            Edit::RemoveControl(DRIVEN),
            vec![
                (SWEPT, SYNTH, Some((1, 0))),
                (ROUNDED, CLIPPER, Some((3, 0))),
            ],
            vec![Does::Turn(0), Does::Turn(1), fader, whole],
        ),
    ] {
        let mut history = History::new(song());
        history.edit("Delete", |song| song.apply(&edit));
        assert_eq!(lanes(history.now()), left, "{edit:?}");
        assert_eq!(pads(history.now()), turns, "{edit:?}");
        assert!(history.undo());
        assert_eq!(history.now(), &song(), "{edit:?}");
    }
}

/// No lane can be about a send yet. One day it can, and then it goes the same way.
#[test]
fn a_send_that_is_deleted_takes_what_turned_it_along() {
    let mut before = song();
    before.controls[0].turns = Address::new(SHARE, VOLUME);
    let left = [SWEPT, ROUNDED];
    let nothing = Edit::Send {
        track: 1,
        to: 2,
        volume: None,
        before_volume: false,
    };
    // Its own track, the one that it goes to, and the send itself.
    for (edit, left) in [
        (nothing, &left[..]),
        (Edit::RemoveTrack(2), &left[..]),
        (Edit::RemoveTrack(1), &left[1..]),
    ] {
        let mut song = before.clone();
        song.apply(&edit);
        let ids: Vec<_> = song.controls.iter().map(|on| on.id).collect();
        assert_eq!(ids, left, "{edit:?}");
        let was = song.clone();
        song.apply(&Edit::set(SHARE, VOLUME, -3.0));
        assert_eq!(song, was, "{edit:?}");
    }
}

#[test]
fn a_copy_of_a_device_is_another_one_wherever_it_is_put() {
    let before = song();
    let copy = before.tracks[1].devices[1].clone();
    for (track, at, drive) in [(0, 0, (1, 1)), (1, 0, (1, 2)), (1, 2, (1, 1))] {
        let device = copy.clone();
        let control = Some("Copy".into());
        let add = Chain::Add {
            at,
            device,
            control,
        };
        let copied = after(&before, &chain(track, add));
        assert_eq!(copied.device_at(DRIVE), Some(drive));
        let new = &copied.controls[3].turns.part;
        assert_eq!(copied.device_at(*new), Some((track, at)));
        assert_eq!(lanes(&copied)[0], (DRIVEN, DRIVE, Some(drive)));
        let turned = after(&copied, &Edit::set(DRIVE, "amount", 2));
        assert_eq!(turned.tracks[track].devices[at].settings, copy.settings);
    }
    // In place of itself it is still the same, but nothing turns it any more.
    let itself = Chain::Replace {
        at: 1,
        device: copy.clone(),
    };
    let replaced = after(&before, &chain(1, itself));
    assert_eq!(replaced.tracks, before.tracks);
    assert_eq!(replaced.controls, before.controls[1..]);
    // In place of another it is a copy.
    let other = Chain::Replace {
        at: 0,
        device: copy,
    };
    let replaced = after(&before, &chain(0, other));
    assert_eq!(replaced.device_at(DRIVE), Some((1, 1)));
    assert_eq!(replaced.device_at(KICK), None);
}

#[test]
fn undoing_says_what_was_turned() {
    let song = song();
    for (part, what, name) in [
        (BASS, VOLUME, "Volume"),
        (song.master.id, "pan", "Pan"),
        (DRUMS, "muted", "Mute"),
        (SHARE, VOLUME, "Send"),
        (DRIVE, "amount", "Device setting"),
        // One of a device can have any name.
        (DRIVE, VOLUME, "Device setting"),
    ] {
        assert_eq!(song.called(&Edit::set(part, what, 0)), name);
    }
    let solo = Edit::Solo { track: 0, on: true };
    assert_eq!(song.called(&solo), "Solo");
}

#[test]
fn a_duplicate_cannot_take_over_a_new_lane_on_the_same_setting() {
    let mut file: Value = serde_json::from_str(&song().to_text()).unwrap();
    let controls = file["controls"].as_array_mut().unwrap();
    let mut again = controls[1].clone();
    again["id"] = json!("0000000000000054");
    again["steps"][0]["value"] = json!(0.75);
    again["steps"][0]["shape"] = json!("future");
    again["turns"]["unit"] = json!("cycles");
    again["name"] = json!("Other");
    controls.insert(2, again);
    let mut project = Project::from_text(&file.to_string()).unwrap();
    assert_eq!(project.controls.len(), 3);
    project.apply(&Edit::RemoveControl(SWEPT));
    let at = Address::new(SYNTH, CUTOFF);
    project.apply(&Edit::Automate {
        at: at.clone(),
        name: "New".into(),
        value: 0.25,
        line: false,
    });
    let saved = project.to_text();
    let opened = Project::read(&saved).unwrap();
    let setting = |p: &Project| {
        p.controls
            .iter()
            .find(|c| c.turns == at)
            .and_then(|c| c.value_at(Quarters::ZERO))
    };
    assert_eq!(setting(&project), Some(0.25));
    assert_eq!(setting(&opened.project), Some(0.25));
    assert_eq!(opened.project.controls, project.controls);
    assert_eq!(opened.mended.len(), 1);
    assert!(opened.mended[0].contains("Other"));
    assert_eq!(opened.project.to_text(), saved);
    assert!(saved.contains("future"));
    assert!(saved.contains("cycles"));
}

#[test]
fn adding_a_lane_never_enables_an_old_mapping() {
    let mut file: Value = serde_json::from_str(&song().to_text()).unwrap();
    file["controls"].as_array_mut().unwrap().remove(1);
    let mut project = Project::from_text(&file.to_string()).unwrap();
    let before = project.mappings.clone();
    assert_eq!(before.len(), 4);
    project.apply(&Edit::Automate {
        at: Address::new(SYNTH, CUTOFF),
        name: "New".into(),
        value: 0.25,
        line: false,
    });
    let saved = project.to_text();
    let opened = Project::read(&saved).unwrap();
    assert_eq!(opened.project.mappings, before);
    assert_eq!(opened.mended.len(), 1);
    assert!(saved.contains("unbound"));
    assert_eq!(opened.project.to_text(), saved);
}
