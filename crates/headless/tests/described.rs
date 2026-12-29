//! Devices as a project file describes them.

#![expect(
    clippy::manual_assert_eq,
    reason = "a failure would print a million samples"
)]

use std::sync::LazyLock;

use headless::{Frame, Jam, KNOWN, Rig, Session, SessionError, Setup, build, export};
use model::Song;
use project::{
    Address, Clip, Control, Device, Edit, Id, Note, Placement, Project, Step, Track, What,
};
use serde_json::{Value, json};
use timing::{Latency, Quarters};

const RATE: u32 = 48_000;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn device(kind: &str, settings: &Value) -> Device {
    Device::new(kind, settings.as_object().cloned().unwrap_or_default())
}

/// The same tracks in every version of the song.
static TRACKS: LazyLock<[Id; 2]> = LazyLock::new(|| [Id::new(), Id::new()]);

/// The jam, as a project.
fn project() -> Project {
    let clip = |length, notes: &[(i64, i64, u8)]| Clip {
        length: q(length, 1),
        notes: notes
            .iter()
            .map(|&(at, length, key)| Note {
                at: q(at, 4),
                length: q(length, 4),
                key,
                ..Note::default()
            })
            .collect(),
        ..Clip::default()
    };
    let track = |clip: u32, devices| Track {
        id: TRACKS[clip as usize],
        placements: vec![Placement {
            clip,
            at: q(0, 1),
            length: q(64, 1),
            offset: q(0, 1),
            ..Placement::default()
        }],
        devices,
        ..Track::default()
    };
    let bass = vec![
        device("bass", &json!({})),
        device("drive", &json!({})),
        device("lookahead", &json!({"frames": 2_048, "name": "Equalizer"})),
        device("lookahead", &json!({"frames": 4_096, "name": "Spectral"})),
        device("gate", &json!({})),
        device("echo", &json!({"beats": "3/4"})),
        device("ducker", &json!({"by": 0})),
    ];
    let drive = bass[1].id;
    Project {
        speed: q(174, 1),
        clips: vec![
            clip(4, &[(0, 1, 36), (10, 1, 36)]),
            clip(8, &[(0, 6, 29), (6, 8, 32), (16, 14, 27)]),
        ]
        .into(),
        tracks: vec![track(0, vec![device("kick", &json!({}))]), track(1, bass)].into(),
        controls: vec![Control {
            name: "Oversampling".into(),
            turns: Address::new(drive, What::OVERSAMPLING),
            ..Control::default()
        }],
        master: Track {
            devices: vec![device("soft clipper", &json!({}))],
            ..Project::default().master
        },
        ..Project::default()
    }
}

/// Whether there is any sound in a frame.
fn is_loud(frame: Frame) -> bool {
    frame.iter().any(|&side| side != 0.0)
}

fn heard(project: &Project, rig: Rig) -> Vec<Frame> {
    render(project.song(RATE).expect("it plays"), rig)
}

fn render(song: Song, rig: Rig) -> Vec<Frame> {
    let mut session = Session::new(song, rig, Setup::default()).expect("it fits");
    for _ in 0..200 {
        session.render(1_024).expect("nothing goes wrong");
    }
    session.heard()
}

#[test]
fn a_device_with_a_sound_we_do_not_have_is_missing_and_not_something_else() {
    let mut project = project();
    project.tracks[1].devices[1].sound = 3;
    // Whatever turned it waits for it to come back.
    assert_eq!(project.controls.len(), 1);
    let built = build(&project, RATE).unwrap();
    assert_eq!(built.missing, [(1, 1)]);
    let mut without = project.clone();
    without.tracks[1].devices.remove(1);
    without.controls.clear();
    let without = heard(&without, build(&without, RATE).unwrap().rig);
    assert_eq!(
        heard(&project, built.rig),
        without,
        "the sound goes through"
    );
}

#[test]
fn the_jam_sounds_the_same_when_a_project_describes_it() {
    let project = Project::from_text(&project().to_text()).unwrap();
    let built = build(&project, RATE).unwrap();
    assert_eq!(built.missing, []);
    let ours = heard(&project, built.rig);
    // Three sixteenths at 174 BPM, rounded up to a frame.
    let jam = Jam {
        echo: Some(12_414),
        ..Jam::default()
    };
    assert!(ours.iter().any(|frame| frame[0].abs() > 0.3));
    // That one counts its tracks and its controls from 0.
    let song = project.song(RATE).expect("it plays");
    let song = song.with_track_ids(vec![0, 1]).with_control_ids(vec![0]);
    assert!(ours == render(song, jam.rig()));
}

#[test]
fn each_track_knows_what_makes_it_late() {
    let built = build(&project(), RATE).unwrap();
    let late = |frames| Latency::new(frames);
    let named = |chain: &[(String, Latency)]| -> Vec<(String, Latency)> { chain.to_vec() };
    assert_eq!(
        named(&built.latencies[1]),
        [
            ("Spectral".to_owned(), late(4_096)),
            ("Equalizer".to_owned(), late(2_048)),
            ("Drive".to_owned(), late(32)),
            ("Soft clipper".to_owned(), late(31)),
        ]
    );
    let clipper = [("Soft clipper".to_owned(), late(31))];
    assert_eq!(built.latencies[0], clipper);
    assert_eq!(built.latencies[2], clipper, "the master comes last");
}

#[test]
fn a_device_we_do_not_have_lets_the_sound_through_and_is_kept() {
    let plain = project();
    let mut project = project();
    let theirs = device("vst3", &json!({"id": "A1B2", "state": "c2VjcmV0"}));
    project.tracks[1].devices.insert(4, theirs.clone());
    let project = Project::from_text(&project.to_text()).unwrap();
    assert_eq!(project.tracks[1].devices[4], theirs);
    let built = build(&project, RATE).unwrap();
    assert_eq!(built.missing, [(1, 4)]);
    let without = build(&plain, RATE).unwrap();
    assert!(heard(&project, built.rig) == heard(&plain, without.rig));
}

#[test]
fn a_ducker_that_listens_to_nothing_lets_the_sound_through() {
    let mut project = project();
    let plain = heard(&project, build(&project, RATE).unwrap().rig);
    project.tracks[1].devices.push(device("ducker", &json!({})));
    let same = heard(&project, build(&project, RATE).unwrap().rig);
    assert!(same == plain);
}

#[test]
fn a_track_without_an_instrument_we_have_is_silent() {
    let mut project = project();
    project.tracks[0].devices = vec![];
    project.tracks[1].devices = vec![device("clap", &json!({}))];
    project.controls = vec![];
    let built = build(&project, RATE).unwrap();
    assert_eq!(built.missing, [(1, 0)]);
    assert!(
        heard(&project, built.rig)
            .iter()
            .all(|&frame| !is_loud(frame))
    );
}

/// A project can come from anyone.
#[test]
fn devices_that_make_no_sense_are_refused() {
    let with = |device: Device| {
        let mut project = project();
        project.tracks[1].devices.push(device);
        build(&project, RATE).map(|_| ())
    };
    for (kind, settings) in [
        ("lookahead", json!({"frames": 48_001})),
        ("lookahead", json!({"frames": -1})),
        ("lookahead", json!({})),
        ("echo", json!({"beats": "0"})),
        ("echo", json!({"beats": "1/0"})),
        ("echo", json!({"beats": "65"})),
        ("echo", json!({"beats": 1})),
        ("ducker", json!({"by": 2})),
        ("ducker", json!({"by": -1})),
        ("kick", json!({})),
    ] {
        let refused = with(device(kind, &settings)).unwrap_err();
        assert_eq!((refused.track, refused.device), (1, 7), "{kind} {settings}");
    }
    let mut project = project();
    project.controls[0].turns.part = Id::new();
    build(&project, RATE).unwrap_err();
}

/// A lane can be about something that a device doesn't have, or not any more. The song
/// plays on without it.
#[test]
fn a_lane_that_turns_nothing_takes_nothing_away() {
    let whole = project();
    let mut without = whole.clone();
    without.controls.clear();
    let expected = heard(&without, build(&without, RATE).unwrap().rig);
    for (device, what) in [
        (0, What::oversampling()),
        (1, What::Name("warmth".into())),
        (1, What::Number(3)),
    ] {
        let mut project = whole.clone();
        let part = project.tracks[1].devices[device].id;
        project.controls[0].turns = Address { part, what };
        project.controls[0].steps = vec![Step::new(Quarters::ZERO, 1.0)];
        let rig = build(&project, RATE).unwrap().rig;
        assert_eq!(heard(&project, rig), expected);
    }
    // And one that does turn something can be heard.
    let mut project = whole;
    project.controls[0].steps = vec![Step::new(Quarters::ZERO, 1.0)];
    let rig = build(&project, RATE).unwrap().rig;
    assert_ne!(heard(&project, rig), expected);
}

#[test]
fn tracks_that_duck_each_other_cannot_play() {
    let mut project = project();
    let ducker = device("ducker", &json!({"by": 1}));
    project.tracks[0].devices.push(ducker);
    let rig = build(&project, RATE).unwrap().rig;
    let song = project.song(RATE).unwrap();
    let refused = Session::new(song, rig, Setup::default()).unwrap_err();
    assert!(matches!(refused, SessionError::Compile(_)), "{refused}");
    let rig = build(&project, RATE).unwrap().rig;
    assert_eq!(rig.check(), Err(refused));
    project.tracks[0].devices.pop();
    assert_eq!(build(&project, RATE).unwrap().rig.check(), Ok(()));
}

#[test]
fn every_device_that_can_be_added_plays_as_it_comes() {
    for known in KNOWN {
        let mut project = project();
        let track = &mut project.tracks[0];
        let place = usize::from(!known.instrument);
        if known.instrument {
            track.devices = vec![known.device()];
        } else {
            track.devices.push(known.device());
        }
        let made = build(&project, RATE).unwrap();
        assert_eq!(made.names[0][place].0, known.name);
        assert_eq!(made.missing, []);
        let control = Control {
            turns: Address::new(project.tracks[0].devices[place].id, What::OVERSAMPLING),
            ..Control::default()
        };
        let id = control.id.get();
        project.controls.push(control);
        let rig = build(&project, RATE).unwrap().rig;
        // The bass already has a Drive. Only this control can turn the new device.
        let turns = rig.controls.iter().find(|turned| turned.control == id);
        let setting = turns.map(|turned| turned.setting);
        assert_eq!(setting, known.control.map(|_| 0), "{}", known.name);
    }
}

/// Opening a file must not be enough to use up the memory of a computer.
#[test]
fn a_song_cannot_ask_for_endless_devices() {
    let with = |device: &Device, count| {
        let mut project = project();
        let devices = std::iter::repeat_n(device.clone(), count);
        project.tracks[1].devices.splice(1..1, devices);
        project.controls = vec![];
        build(&project, RATE).map(|_| ())
    };
    // 64 beats are 22 seconds at this tempo.
    let long = device("echo", &json!({"beats": "64"}));
    with(&long, 8).unwrap();
    let refused = with(&long, 1_000).unwrap_err();
    assert_eq!(refused.reason, "the devices need too much memory");
    // There are 9 already, and the mixer needs 5 more. All of them make 1,024.
    let small = device("gate", &json!({}));
    with(&small, 1_010).unwrap();
    let refused = with(&small, 1_011).unwrap_err();
    assert_eq!(refused.reason, "there are too many devices");

    // A track without devices still takes two places.
    let empty = |tracks| Project {
        tracks: vec![Track::default(); tracks].into(),
        ..Project::default()
    };
    let most = build(&empty(510), RATE).unwrap();
    assert_eq!(most.rig.check(), Ok(()));
    let refused = build(&empty(511), RATE).unwrap_err();
    assert_eq!((refused.track, refused.device), (510, 0));
}

fn exported(project: &Project) -> headless::Export {
    let rig = build(project, RATE).expect("it can be built").rig;
    let song = project.song(RATE).expect("it plays");
    export(&song, rig, q(8, 1)).expect("it fits")
}

/// What is heard with these faders, of a track or of the whole.
fn mixed(changes: &[(Option<usize>, &str, Value)]) -> headless::Export {
    let mut project = project();
    for (track, what, value) in changes {
        let part = project.track_or_master(*track).expect("it is there").id;
        project.apply(&Edit::set(part, what, value.clone()));
    }
    exported(&project)
}

#[test]
fn a_mix_turns_tracks_up_and_down_and_nothing_else() {
    let plain = mixed(&[]);
    let changed = mixed(&[
        (Some(0), What::VOLUME, json!(-6.0)),
        (Some(1), What::PAN, json!(1.0)),
        (None, What::PAN, json!(-1.0)),
    ]);
    let half = libm::powf(10.0, -0.3);
    for (kick, before) in changed.stems[0].iter().zip(&plain.stems[0]) {
        assert!((kick[0] - before[0] * half).abs() < 1e-6);
    }
    // A sidechain listens before the mix, so the bass is ducked as before.
    let bass = changed.stems[1].iter().zip(&plain.stems[1]);
    for (bass, before) in bass {
        assert_eq!(bass[1].to_bits(), before[1].to_bits());
        assert!(!is_loud([bass[0]; 2]));
    }
    assert!(changed.mix.iter().all(|frame| frame[1] == 0.0), "all left");
    assert!(changed.mix.iter().any(|frame| frame[0].abs() > 0.1));
}

#[test]
fn a_muted_track_still_ducks_the_others() {
    let plain = mixed(&[]);
    let muted = mixed(&[(Some(0), What::MUTED, json!(true))]);
    assert!(muted.stems[0].iter().all(|&frame| !is_loud(frame)));
    assert!(muted.stems[1] == plain.stems[1]);
    let mut alone = project();
    alone.apply(&Edit::Solo { track: 1, on: true });
    let alone = exported(&alone);
    assert!(alone.mix == muted.mix);
}

/// The sound itself, on every kind of computer. A device that is improved gets
/// another version of its sound, and this one stays as it is.
#[test]
fn the_first_sound_of_every_device_is_the_same_everywhere_and_for_ever() {
    let mut first = project();
    for track in first.tracks.iter_mut().chain([&mut first.master]) {
        for device in &mut track.devices {
            device.sound = 1;
        }
    }
    for jam in [first, project()] {
        let sound = heard(&jam, build(&jam, RATE).unwrap().rig);
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for side in sound.iter().flatten() {
            for byte in side.to_bits().to_le_bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
            }
        }
        assert_eq!((sound.len(), hash), (204_800, 0x9d38_1daf_bcfe_9ab1));
    }
}

#[test]
fn a_sidechain_counts_only_the_devices_from_the_ducker_on() {
    let wait = |name, frames| device("lookahead", &json!({"name": name, "frames": frames}));
    let track = |devices| Track {
        devices,
        ..Track::default()
    };
    let late = |name: &str, frames| (name.to_owned(), Latency::new(frames));
    for (before, total) in [(600, 3_631), (4_800, 7_231)] {
        let key = track(vec![wait("Key", 1_200)]);
        let ducked = track(vec![
            wait("Before", before),
            device("ducker", &json!({"by": 0})),
            wait("After", 2_400),
        ]);
        let project = Project {
            tracks: vec![key, ducked].into(),
            master: Track {
                devices: vec![device("soft clipper", &json!({}))],
                ..Project::default().master
            },
            ..Project::default()
        };
        let built = build(&project, RATE).unwrap();
        let session =
            Session::new(project.song(RATE).unwrap(), built.rig, Setup::default()).unwrap();
        assert_eq!(session.latency(), Latency::new(total));
        let clipper = late("Soft clipper", 31);
        assert_eq!(
            built.latencies[0],
            [late("After", 2_400), late("Key", 1_200), clipper.clone()]
        );
        let mut other = [
            late("Before", before),
            late("After", 2_400),
            clipper.clone(),
        ];
        if before == 600 {
            other.swap(0, 1);
        }
        assert_eq!(built.latencies[1], other);
        assert_eq!(built.latencies[2], [clipper]);
    }
}

#[test]
fn a_ducker_never_takes_the_main_sound_in_place_of_an_unknown_port() {
    let source = project();
    let mut file: Value = serde_json::from_str(&source.to_text()).unwrap();
    let key = &mut file["tracks"][1]["devices"][6]["inputs"][0];
    assert_eq!(key["into"], "key");
    key["port"] = 3.into();
    let original = key.clone();
    let from_disk = Project::read(&file.to_string()).unwrap();
    let opened = &from_disk.project;
    let mut unplugged = source.clone();
    unplugged.tracks[1].devices[6].settings.remove("by");
    for engine in [headless::Which::Live, headless::Which::Reference] {
        let run = |project: &Project| first_second(project, engine);
        let clean = run(&unplugged);
        let main = run(&source);
        assert!(main != clean);
        assert!(run(opened) == clean);
    }
    assert_eq!(opened.tracks[1].devices[6].listens_to(), None);
    assert_eq!(from_disk.mended.len(), 1);
    let saved: Value = serde_json::from_str(&opened.to_text()).unwrap();
    assert_eq!(saved["tracks"][1]["devices"][6]["inputs"][0], original);
}

fn first_second(project: &Project, engine: headless::Which) -> Vec<Frame> {
    let setup = Setup {
        ahead: RATE / 20,
        from: Quarters::ZERO,
        looping: project.looping(),
        warm_up: Some(10 * RATE),
        engine,
    };
    let rig = build(project, RATE).expect("usable chain").rig;
    let mut play =
        Session::new(project.song(RATE).expect("song"), rig, setup).expect("the graph can play");
    for _ in 0..100 {
        play.render(480).expect("one block");
    }
    play.heard()
}

#[test]
fn a_ducker_circle_is_repaired_in_song_order_before_the_engines_see_it() {
    let mut source = project();
    source.tracks[0]
        .devices
        .push(device("ducker", &json!({"by":1})));
    let mut expected = source.clone();
    expected.tracks[1].devices[6].settings.remove("by");
    let mut other = source.clone();
    other.tracks[0].devices.pop();
    let opened = Project::read(&source.to_text()).unwrap();
    let bits = |song: &Project, engine| {
        first_second(song, engine)
            .into_iter()
            .map(|frame| frame.map(f32::to_bits))
            .collect::<Vec<_>>()
    };
    let mut with = vec![];
    for engine in [headless::Which::Live, headless::Which::Reference] {
        let wanted = bits(&expected, engine);
        let wrong = bits(&other, engine);
        let different = wanted.iter().zip(&wrong).filter(|(a, b)| a != b).count();
        assert!(different > 0);
        let heard = bits(&opened.project, engine);
        assert_eq!(heard.len(), 48_000);
        assert!(heard == wanted);
        assert!(
            bits(
                &Project::from_text(&opened.project.to_text()).unwrap(),
                engine
            ) == wanted
        );
        with.push(heard);
    }
    assert!(with[0] == with[1]);
    assert_eq!(opened.mended.len(), 1);
}

#[test]
fn an_unknown_setting_cannot_make_an_unsupported_effect_an_instrument() {
    let mut plain = project();
    plain.tracks[1].devices.remove(1);
    plain.controls.clear();
    for version in [0, 3, u32::MAX] {
        let mut song = project();
        let fx = &mut song.tracks[1].devices[1];
        fx.settings.insert("instrument".into(), true.into());
        fx.sound = version;
        let fx = fx.clone();
        let mut master = fx;
        master.id = Id::new();
        song.master.devices.push(master);
        let again = Project::from_text(&song.to_text()).unwrap();
        assert_eq!(again, song);
        let built = build(&again, RATE).unwrap();
        assert_eq!(built.missing, [(1, 1), (2, song.master.devices.len() - 1)]);
        for engine in [headless::Which::Live, headless::Which::Reference] {
            let wanted = first_second(&plain, engine);
            assert!(wanted.iter().any(|&frame| is_loud(frame)));
            assert!(first_second(&again, engine) == wanted);
        }
    }
}

#[test]
fn even_at_the_start_a_missing_effect_still_has_an_audio_input() {
    for known in KNOWN {
        let mut project = project();
        let mut unavailable = known.device();
        unavailable.sound = if known.kind == "drive" { 3 } else { 2 };
        unavailable
            .settings
            .insert("instrument".into(), (!known.instrument).into());
        project.tracks[0].devices = vec![unavailable];
        let built = build(&project, RATE).unwrap();
        assert_eq!(built.missing, [(0, 0)]);
        let node = built.rig.outlets[0].1;
        let inputs = &built.rig.graph.nodes[node.index()].inputs;
        assert_eq!(
            inputs.len(),
            usize::from(!known.instrument),
            "{}",
            known.name
        );
    }
}
