//! Independently chosen settings of our devices and when they can be heard.

use headless::{Bases, Frame, Player, Quantize, Session, Setup, Stage, Which, build, export};
use project::{
    Address, Clip, Control, Device, Edit, Note, Placement, Project, Settings, Step, Track,
};
use timing::Quarters;

const RATE: u32 = 48_000;
const QUARTER: usize = 24_000;

fn beat(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn device(kind: &str) -> Device {
    let mut on = Device::new(kind, Settings::new());
    if kind == "echo" {
        on.settings.insert("beats".into(), "1/4".into());
    }
    if kind == "ducker" {
        on.settings.insert("by".into(), 1.into());
    }
    on
}

fn song(kind: &str) -> Project {
    let clip = Clip {
        length: beat(1),
        notes: vec![Note {
            at: beat(0),
            length: beat(1),
            key: 43,
            ..Note::default()
        }],
        ..Clip::default()
    };
    let track = |devices| Track {
        devices,
        placements: vec![Placement {
            length: beat(4),
            ..Placement::default()
        }],
        ..Track::default()
    };
    let mut devices = vec![device(kind)];
    if !devices[0].is_instrument() {
        devices.insert(0, device("bass"));
    }
    let mut tracks = vec![track(devices)];
    if kind == "ducker" {
        let mut key = track(vec![device("kick")]);
        key.mix.muted = true;
        tracks.push(key);
    }
    Project {
        speed: beat(120),
        tracks: tracks.into(),
        clips: vec![clip].into(),
        ..Project::default()
    }
}

fn target(song: &Project) -> &Device {
    song.tracks[0].devices.last().expect("there is a device")
}

fn at(song: &Project, key: &str, value: f64) -> Project {
    let mut changed = song.clone();
    changed.apply(&Edit::set(target(song).id, key, value));
    changed
}

fn lane(song: &Project, key: &str, steps: Vec<Step>) -> Project {
    let mut written = song.clone();
    written.controls.push(Control {
        name: "Turn".into(),
        turns: Address::new(target(song).id, key),
        steps,
        ..Control::default()
    });
    written
}

fn session(project: &Project, engine: Which) -> Session {
    let song = project.song(RATE).expect("a song");
    let rig = build(project, RATE).expect("devices").rig;
    Session::new(
        song,
        rig,
        Setup {
            engine,
            ..Setup::default()
        },
    )
    .expect("it fits")
}

fn play(session: &mut Session, frames: usize, block: usize) {
    let mut left = frames;
    while left > 0 {
        let part = block.min(left);
        session
            .render(u32::try_from(part).expect("a block"))
            .expect("it plays");
        left -= part;
    }
}

fn sound(project: &Project, engine: Which, frames: usize) -> Vec<Frame> {
    let mut session = session(project, engine);
    let wait = session.wait().get() as usize;
    let block = match engine {
        Which::Reference => 1_024,
        Which::Live => 257,
    };
    play(&mut session, frames + wait, block);
    session.heard()[wait..].to_vec()
}

fn different(left: &[Frame], right: &[Frame]) -> Option<usize> {
    assert_eq!(left.len(), right.len());
    left.iter()
        .zip(right)
        .position(|(&a, &b)| a.map(f32::to_bits) != b.map(f32::to_bits))
}

#[test]
fn all_the_knobs_reach_their_devices_with_or_without_a_lane() {
    for (kind, key, value) in [
        ("kick", "pitch", 81.0),
        ("kick", "sweep", 2.0),
        ("kick", "decay", 41.0),
        ("bass", "cutoff", 140.0),
        ("bass", "spread", 2.0),
        ("drive", "drive", 0.25),
        ("drive", "oversampling", 1.0),
        ("gate", "depth", 30.0),
        ("ducker", "strength", 0.25),
        ("echo", "feedback", 15.0),
        ("soft clipper", "drive", 4.0),
    ] {
        let plain = song(kind);
        let changed = at(&plain, key, value);
        let expected = sound(&changed, Which::Reference, QUARTER);
        let before = sound(&plain, Which::Reference, QUARTER);
        assert!(different(&expected, &before).is_some(), "{kind} {key}");
        let written = lane(&plain, key, vec![Step::new(beat(0), value)]);
        for version in [changed.clone(), written, lane(&changed, key, vec![])] {
            let reopened = Project::from_text(&version.to_text()).unwrap();
            let heard = sound(&reopened, Which::Live, QUARTER);
            assert_eq!(different(&expected, &heard), None, "{kind} {key}");
        }
    }
}

#[test]
fn a_kick_takes_its_pitch_at_the_strike() {
    let plain = song("kick");
    let raised = at(&plain, "pitch", 90.0);
    let mut expected = sound(&plain, Which::Reference, QUARTER);
    let high = sound(&raised, Which::Reference, QUARTER);
    assert!(different(&expected, &high).is_some());
    expected.extend(high);
    for when in [Quarters::new(1, 2).unwrap(), beat(1)] {
        let kicks = lane(&plain, "pitch", vec![Step::new(when, 90.0)]);
        let live = sound(&kicks, Which::Live, 2 * QUARTER);
        assert_eq!(different(&live, &expected), None, "{when:?}");
    }
}

#[test]
fn turning_down_a_drive_leaves_the_samples_already_inside_alone() {
    for kind in ["drive", "soft clipper"] {
        let mut plain = song(kind);
        let mut delay = device("lookahead");
        delay.settings.insert("frames".into(), 6_144.into());
        plain.tracks[0].devices.insert(1, delay);
        // A beat at this speed is half a second. Neither the extra
        // lookahead nor the processor's own delay moves the change.
        let turn = lane(&plain, "drive", vec![Step::new(beat(1), 0.0)]);
        let before = sound(&plain, Which::Reference, QUARTER * 2);
        for engine in [Which::Live, Which::Reference] {
            let heard = sound(&turn, engine, QUARTER * 2);
            assert_eq!(different(&before, &heard), Some(QUARTER), "{kind}");
            assert!(heard[QUARTER..].iter().flatten().all(|&v| v == 0.0));
        }
    }
}

fn live(project: &Project) -> (Player, Stage) {
    let song = project.song(RATE).expect("a song");
    let rig = build(project, RATE).expect("a rig").rig;
    let setup = Setup {
        ahead: RATE / 20,
        warm_up: Some(10 * RATE),
        ..Setup::default()
    };
    Player::live(song, rig, setup).expect("a live player")
}

fn blocks((player, stage): &mut (Player, Stage), count: usize) -> Vec<Frame> {
    let mut out = vec![[0.0; 2]; 480 * count];
    for block in out.chunks_mut(480) {
        player.keep_up().expect("nothing is late");
        stage.play(block);
    }
    out
}

#[test]
fn a_direct_turn_keeps_a_held_note_and_the_repeats_of_an_echo() {
    for (kind, key, value) in [("bass", "cutoff", 170.0), ("echo", "feedback", 80.0)] {
        let mut plain = song(kind);
        if kind == "echo" {
            // All that is still sounding when we turn it is a repeat.
            plain.clips[0].notes[0].length = Quarters::new(1, 8).unwrap();
        }
        let change = Quarters::new(1, 2).unwrap();
        let score = lane(&plain, key, vec![Step::new(change, value)]);
        let expected = sound(&score, Which::Reference, QUARTER);
        let mut playing = live(&plain);
        let mut out = blocks(&mut playing, 25);
        assert_eq!(out.len(), 12_000);
        for new in [1.0, 50.0, value] {
            let changed = at(&plain, key, new);
            playing.0.set_bases(&Bases::of(&changed));
        }
        out.extend(blocks(&mut playing, 25));
        assert!(out[12_000..].iter().any(|p| p[0].abs() > 0.01));
        assert_eq!(different(&out, &expected), None, "{kind}");
        assert_eq!(playing.0.health(), engine::Health::default());
    }
}

#[test]
fn a_knob_follows_the_player_through_a_change_of_rig() {
    let plain = song("bass");
    let mut playing = live(&plain);
    let mut out = blocks(&mut playing, 25);
    let next = build(&plain, RATE).unwrap().rig;
    playing.0.change(next).unwrap();
    let changed = at(&plain, "cutoff", 170.0);
    playing.0.set_bases(&Bases::of(&changed));
    out.extend(blocks(&mut playing, 75));
    let change = Quarters::new(1, 2).unwrap();
    let score = lane(&plain, "cutoff", vec![Step::new(change, 170.0)]);
    let expected = sound(&score, Which::Reference, 2 * QUARTER);
    assert!(!playing.0.is_changing());
    assert!(playing.0.changed_at().is_some());
    assert_eq!(different(&out, &expected), None);
    assert_eq!(playing.0.health(), engine::Health::default());
}

#[test]
fn a_performed_filter_survives_capture_reopening_and_export() {
    let project = at(&song("bass"), "cutoff", 200.0);
    let project = lane(&project, "cutoff", vec![Step::new(beat(1), 1_370.0)]);
    let mut session = session(&project, Which::Live);
    play(&mut session, 12_000, 257);
    session.turn(0, 530.0, Quantize::Off).unwrap();
    play(&mut session, 36_000, 257);
    let heard = session.heard();
    let untouched = sound(&project, Which::Reference, 48_000);
    assert_eq!(different(&heard, &untouched), Some(12_000));
    let take = session.capture(beat(2)).unwrap();
    let written = project
        .try_with_recorded(&take, &std::collections::HashMap::new())
        .unwrap();
    let reopened = Project::from_text(&written.to_text()).unwrap();
    let song = reopened.song(RATE).unwrap();
    assert_eq!(song.value_at(0, beat(0)), Some(200.0));
    assert_eq!(song.value_at(0, beat(1)), Some(530.0));
    let printed = export(&song, build(&reopened, RATE).unwrap().rig, beat(2)).unwrap();
    assert_eq!(different(&heard, &printed.mix[..48_000]), None);
    assert_eq!(different(&heard, &printed.stems[0][..48_000]), None);
}

#[test]
fn removing_a_lane_during_play_restores_the_knob_under_it() {
    for kind in ["drive", "soft clipper"] {
        let plain = song(kind);
        for base in [plain.clone(), at(&plain, "drive", 0.5)] {
            let muted = lane(&base, "drive", vec![Step::new(beat(0), 0.0)]);
            let mut playing = live(&muted);
            let mut out = blocks(&mut playing, 25);
            assert!(out.iter().flatten().all(|&sample| sample == 0.0));
            playing.0.edit(base.song(RATE).unwrap()).unwrap();
            playing.0.change(build(&base, RATE).unwrap().rig).unwrap();
            playing.0.set_bases(&Bases::of(&base));
            out.extend(blocks(&mut playing, 75));
            assert!(!playing.0.is_changing());
            assert!(playing.0.changed_at().is_some());
            let expected = sound(&base, Which::Reference, 2 * QUARTER);
            assert!(expected[QUARTER..].iter().any(|pair| pair[0].abs() > 0.1));
            // The stage includes the delay at the front. Session::heard trims it off.
            let delay = session(&base, Which::Reference).latency().get() as usize;
            let end = 2 * QUARTER - delay;
            assert_eq!(
                different(&out[QUARTER + delay..], &expected[QUARTER..end]),
                None,
                "{kind}"
            );
            assert_eq!(playing.0.health(), engine::Health::default());
        }
    }
}
