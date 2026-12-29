//! A name is for a device of ours. Only a plugin knows what a number means.

use headless::{Session, SessionError, Setup, Which};
use project::{Address, Control, Device, Format, Project, Step, What};
use serde_json::json;
use timing::Quarters;

use crate::{RATE, Rack, device, differs, project, q};

fn lane(on: &Device, what: What, value: f64) -> Control {
    Control {
        turns: Address { part: on.id, what },
        steps: vec![Step::new(q(0, 1), value)],
        ..Control::default()
    }
}

fn start(song: &Project, rack: &Rack, engine: Which, from: Quarters) -> Session {
    let setup = Setup {
        engine,
        from,
        ..Setup::default()
    };
    let rig = rack.rig(song);
    let song = song.song(RATE).expect("a valid song");
    Session::new(song, rig, setup).expect("it fits")
}

#[test]
fn only_the_named_switch_turns_oversampling_on() {
    let bass = device("bass", &json!({}));
    let drive = device("drive", &json!({}));
    let mut song = project(vec![], vec![bass, drive]);
    song.speed = q(120, 1);
    let results = [Which::Live, Which::Reference].map(|engine| {
        let hear = |what: Option<What>| {
            let mut song = song.clone();
            if let Some(what) = what {
                let drive = lane(&song.tracks[1].devices[1], what, 1.0);
                song.controls.push(drive);
            }
            let mut session = start(&song, &Rack::default(), engine, Quarters::ZERO);
            for _ in 0..48 {
                session.render(1_000).unwrap();
            }
            let frames = session.heard();
            assert_eq!(frames.len(), 48_000);
            frames
        };
        let plain = hear(None);
        let named = hear(Some(What::oversampling()));
        let numbered = hear(Some(What::Number(0)));
        assert!(differs(&named, &plain).is_some());
        let changed = numbered
            .iter()
            .zip(&plain)
            .filter(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits))
            .count();
        (changed, differs(&numbered, &named).is_none())
    });
    assert_eq!(results, [(0, false); 2]);
}

fn with_plugin() -> Project {
    let plugin = Device::plugin(Format::Clap, "test", "Test", false);
    let mut song = project(vec![plugin], vec![]);
    song.plug_in(&mut 1);
    song.speed = q(120, 1);
    song.controls = vec![lane(&song.tracks[0].devices[0], "warmth".into(), 1.0)];
    song
}

/// Another lane of the plugin.
fn another(song: &Project, what: What, value: f64) -> Control {
    lane(&song.tracks[0].devices[0], what, value)
}

#[test]
fn no_name_can_turn_the_last_plugin_setting() {
    let results = [Which::Live, Which::Reference].map(|engine| {
        let hear = |what| {
            let mut song = with_plugin();
            song.controls[0].turns.what = what;
            let rack = Rack::new(&[(1, 0)]);
            let mut session = start(&song, &rack, engine, Quarters::ZERO);
            session.render(64).unwrap();
            rack.told(1)
        };
        for setting in [0, u32::MAX] {
            let command = engine::What::Set {
                setting,
                value: 1.0,
            };
            assert_eq!(hear(What::Number(setting)), [(0, command)]);
        }
        hear(What::Name("warmth".into()))
    });
    assert_eq!(results, [vec![], vec![]]);
}

#[test]
fn an_unbound_lane_cannot_share_the_id_of_a_bound_one() {
    let mut song = with_plugin();
    song.controls.push(Control {
        id: song.controls[0].id,
        ..another(&song, What::Number(5), 0.25)
    });
    let rig = Rack::new(&[(1, 0)]).rig(&song);
    let session = Session::new(song.song(RATE).unwrap(), rig, Setup::default());
    assert_eq!(session.err(), Some(SessionError::WrongTracks));
}

/// At 120 BPM a quarter is 24,000 frames. Seek to half a quarter, so the
/// second point arrives on frame 12,000 of the plugin's run.
#[test]
fn seeking_past_an_unbound_lane_still_finds_the_right_setting() {
    let mut song = with_plugin();
    song.controls[0].steps.push(Step::new(q(3, 4), 0.5));
    let mut last = another(&song, What::Number(u32::MAX), 0.25);
    last.steps.push(Step::new(q(1, 1), 0.75));
    song.controls.push(last);
    for engine in [Which::Live, Which::Reference] {
        let rack = Rack::new(&[(1, 0)]);
        let mut session = start(&song, &rack, engine, q(1, 2));
        for _ in 0..48 {
            session.render(256).unwrap();
        }
        assert_eq!(rack.turned(1, u32::MAX), [(0, 0.25), (12_000, 0.75)]);
    }
}

#[test]
fn a_missing_plugin_can_pick_up_its_lane_after_an_edit_and_capture() {
    let mut song = with_plugin();
    let mut last = another(&song, What::Number(u32::MAX), 0.25);
    last.steps[0].at = q(1, 1);
    song.controls.push(last);
    let missing = Rack::default();
    let (mut player, mut stage) = crate::live(&song, &missing);
    song.controls[1].steps[0].value = 0.75;
    player.edit(song.song(RATE).unwrap()).unwrap();
    player.turn(0, 0.5, headless::Quantize::Off).unwrap();
    let rack = Rack::new(&[(1, 0)]);
    let changes = vec![(4_096, rack.rig(&song))];
    let (_, at) = crate::play((&mut player, &mut stage), changes, || 256, 48_000);
    assert_eq!(at.len(), 1);
    let take = player.capture(q(2, 1)).unwrap();
    let taken = song
        .try_with_recorded(&take, &std::collections::HashMap::new())
        .unwrap();
    let mut saved = Project::from_text(&taken.to_text()).unwrap();
    assert_eq!(saved.controls, taken.controls);
    assert_eq!(saved.controls[0].turns.what, What::Name("warmth".into()));
    assert_eq!(saved.controls[0].value_at(q(1, 1)), Some(0.5));
    let heard = rack.turned(1, u32::MAX);
    saved.plug_in(&mut 1);
    let rack = Rack::new(&[(1, 0)]);
    headless::export(&saved.song(RATE).unwrap(), rack.rig(&saved), q(2, 1)).unwrap();
    assert_eq!(heard, [(24_000, 0.75)]);
    assert_eq!(rack.turned(1, u32::MAX), [(24_000, 0.75)]);
}

#[test]
fn a_dormant_lane_cannot_borrow_an_existing_control_id_on_edit() {
    let mut song = with_plugin();
    song.controls[0] = another(&song, What::Number(5), 0.25);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = crate::live(&song, &rack);
    song.controls.push(Control {
        id: song.controls[0].id,
        ..another(&song, What::Name("warmth".into()), 0.5)
    });
    assert_eq!(
        player.edit(song.song(RATE).unwrap()),
        Err(SessionError::WrongTracks)
    );
    player.keep_up().unwrap();
    stage.play(&mut [[0.0; 2]; 256]);
    assert_eq!(rack.turned(1, 5), [(0, 0.25)]);
}

#[test]
fn unknown_and_missing_devices_bind_no_settings() {
    let mut song = with_plugin();
    let last = another(&song, What::Number(u32::MAX), 0.25);
    song.controls.push(last);
    let rack = Rack::default();
    assert_eq!(rack.rig(&song).controls, []);
    let id = song.tracks[0].devices[0].id;
    song.tracks[0].devices[0] = Device {
        id,
        ..device("drive", &json!({}))
    };
    assert_eq!(rack.rig(&song).controls, []);
    song.controls[0].turns.what = What::oversampling();
    song.tracks[0].devices[0].sound = 99;
    assert_eq!(rack.rig(&song).controls, []);
}

#[test]
fn a_duplicate_cannot_take_over_when_the_first_lane_goes() {
    let bass = device("bass", &json!({}));
    let drive = device("drive", &json!({}));
    let mut song = project(vec![], vec![bass, drive]);
    song.speed = q(120, 1);
    let on = &song.tracks[1].devices[1];
    song.controls = vec![
        lane(on, What::oversampling(), 0.0),
        lane(on, What::oversampling(), 1.0),
    ];
    let mut opened = Project::read(&song.to_text()).unwrap();
    assert_eq!(opened.project.controls.len(), 1);
    assert_eq!(opened.mended.len(), 1);
    let id = opened.project.controls[0].id;
    opened.project.apply(&project::Edit::RemoveControl(id));
    assert_eq!(opened.project.controls, []);
    let saved = opened.project.to_text();
    let again = Project::read(&saved).unwrap();
    let results = [Which::Live, Which::Reference].map(|engine| {
        let hear = |project| {
            let mut session = start(project, &Rack::default(), engine, Quarters::ZERO);
            for _ in 0..48 {
                session.render(1_000).unwrap();
            }
            session.heard()
        };
        let plain = hear(&opened.project);
        assert!(plain.iter().any(|frame| frame[0].abs() > 0.1));
        let heard = hear(&again.project);
        assert_eq!(heard.len(), 48_000);
        heard
            .iter()
            .zip(plain)
            .filter(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits))
            .count()
    });
    assert_eq!(results, [0, 0]);
    assert_eq!(again.project.controls, []);
    assert_eq!(again.mended.len(), 1);
    assert_eq!(again.project.to_text(), saved);
}

#[test]
fn zero_is_no_version_of_a_device() {
    let mut song = project(
        vec![],
        vec![device("bass", &json!({})), device("drive", &json!({}))],
    );
    let on = &mut song.tracks[1].devices[1];
    on.sound = 0;
    song.controls = vec![lane(on, What::oversampling(), 1.0)];
    let opened = Project::from_text(&song.to_text()).unwrap();
    assert_eq!(opened.tracks[1].devices[1].sound, 0);
    let built = headless::build(&opened, RATE).unwrap();
    assert_eq!(built.missing, [(1, 1)]);
    assert_eq!(built.rig.controls, []);
}

/// Seek into the quiet part of a lane, before its first point. Only
/// the control whose base was saved is allowed to touch the plugin.
#[test]
fn a_plugin_lane_remembers_its_value_before_the_first_point() {
    let mut song = with_plugin();
    let mut known = another(&song, What::Number(5), 0.75);
    known.base = Some(0.375);
    known.steps[0].at = q(1, 1);
    let mut unknown = another(&song, What::Number(8), 0.0);
    unknown.steps[0].at = q(1, 1);
    song.controls = vec![known, unknown];
    let mut reopened = Project::from_text(&song.to_text()).unwrap();
    reopened.plug_in(&mut 1);
    for engine in [Which::Live, Which::Reference] {
        let rack = Rack::new(&[(1, 0)]);
        let mut session = start(&reopened, &rack, engine, q(1, 2));
        for _ in 0..48 {
            session.render(256).unwrap();
        }
        assert_eq!(rack.turned(1, 5), [(0, 0.375), (12_000, 0.75)]);
        assert_eq!(rack.turned(1, 8), [(12_000, 0.0)]);
    }
}

#[test]
fn a_loaded_worker_cannot_stand_in_for_an_unknown_plugin_device() {
    let mut song = with_plugin();
    song.controls[0].turns.what = What::Number(7);
    let rack = Rack::new(&[(1, 512)]);
    for version in [2, u32::MAX, 0, 1] {
        song.tracks[0].devices[0].sound = version;
        let asked = std::cell::Cell::new(0);
        let find = |track, device| {
            assert_eq!((track, device), (0, 0));
            asked.set(asked.get() + 1);
            Some(std::sync::Arc::clone(&rack.0[&1].1))
        };
        let built = headless::build_with(&song, RATE, &find).unwrap();
        if version == 1 {
            assert_eq!(asked.get(), 1);
            assert_eq!(built.missing, []);
            assert_eq!(built.rig.controls.len(), 1);
        } else {
            assert_eq!(asked.get(), 0, "version {version}");
            assert_eq!(built.missing, [(0, 0)]);
            assert_eq!(built.rig.controls, []);
        }
    }
}
