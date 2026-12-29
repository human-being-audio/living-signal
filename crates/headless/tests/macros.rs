//! Compare a performed assignment with hand-written settings in
//! the same places. There is no macro in the expected signal path.

use headless::{Bases, Frame, Player, Quantize, Session, Setup, Stage, Which, build, export};
use project::{
    Address, Clip, Control, Device, Edit, Id, Layer, Macro, Note, Placement, Project, Push, Region,
    Settings, Step, Track, racks::INSTRUMENT,
};
use timing::Quarters;

const RATE: u32 = 48_000;
const STUDIO: Setup = Setup {
    ahead: 2_400,
    from: Quarters::ZERO,
    looping: None,
    warm_up: Some(480_000),
    engine: Which::Live,
};

fn q(at: i64) -> Quarters {
    Quarters::new(at, 24_000).expect("beat at 120 BPM")
}

fn device(kind: &str) -> Device {
    Device::new(kind, Settings::new())
}

fn phrase(delay: u32, mapped: bool) -> Project {
    let layer = Layer::new("Low");
    let bass = device("bass").inside(&layer);
    let mut late = device("lookahead").inside(&layer);
    late.settings.insert("frames".into(), delay.into());
    let drive = device("drive").inside(&layer);
    let mut rack = Device::rack(INSTRUMENT, vec![layer]);
    if mapped {
        let mut dirt = Macro::new("Dirt");
        dirt.routes = vec![
            Push::new(bass.id, "cutoff", 0.0, 600.0),
            Push::new(drive.id, "drive", 0.0, 4.0),
            Push::new(drive.id, "oversampling", 0.0, 1.0),
        ];
        let mut trim = Macro::new("Trim");
        trim.routes.push(Push::new(bass.id, "cutoff", -50.0, -50.0));
        rack.rack.as_mut().expect("rack").macros = vec![dirt, trim];
    }
    let clip = Clip {
        length: q(24_000),
        notes: vec![Note {
            length: q(23_222),
            key: 43,
            ..Note::default()
        }],
        ..Clip::default()
    };
    Project {
        speed: Quarters::whole(120),
        tracks: vec![Track {
            name: "Bass".into(),
            devices: vec![rack, bass, late, drive],
            placements: vec![Placement {
                length: q(144_000),
                ..Placement::default()
            }],
            ..Track::default()
        }]
        .into(),
        clips: vec![clip].into(),
        ..Project::default()
    }
}

fn lane(p: &mut Project, id: Id, key: &str, steps: &[(i64, f64)]) {
    p.controls.push(Control {
        name: key.into(),
        turns: Address::new(id, key),
        steps: steps.iter().map(|&(at, v)| Step::new(q(at), v)).collect(),
        ..Control::default()
    });
}

fn score(delay: u32, mapped: bool) -> Project {
    let mut p = phrase(delay, mapped);
    let d = &p.tracks[0].devices;
    let (bass, drive) = (d[1].id, d[3].id);
    if mapped {
        let knob = d[0].macros()[0].id;
        lane(
            &mut p,
            knob,
            "amount",
            &[
                (0, 0.0),
                (7073, 0.5),
                (11999, 1.0),
                (14400, 0.0),
                (24000, 0.25),
            ],
        );
        lane(
            &mut p,
            bass,
            "cutoff",
            &[(0, 1000.0), (7073, 1200.0), (18000, 900.0)],
        );
        lane(
            &mut p,
            drive,
            "drive",
            &[(0, 1.0), (6021, 3.0), (12000, 2.0)],
        );
    } else {
        lane(
            &mut p,
            bass,
            "cutoff",
            &[
                (0, 950.0),
                (7073, 1450.0),
                (11999, 1750.0),
                (14400, 1150.0),
                (18000, 850.0),
                (24000, 1000.0),
            ],
        );
        lane(
            &mut p,
            drive,
            "drive",
            &[
                (0, 1.0),
                (6021, 3.0),
                (7073, 5.0),
                (11999, 7.0),
                (12000, 6.0),
                (14400, 2.0),
                (24000, 3.0),
            ],
        );
        lane(
            &mut p,
            drive,
            "oversampling",
            &[(0, 0.0), (7073, 1.0), (14400, 0.0)],
        );
    }
    p
}

fn session(p: &Project, setup: Setup) -> Session {
    let rig = build(p, RATE).expect("rig").rig;
    Session::new(p.song(RATE).expect("song"), rig, setup).expect("plays")
}

fn play(s: &mut Session, n: usize, block: u32) {
    let mut left = u32::try_from(n).expect("short example");
    while left > 0 {
        let now = left.min(block);
        s.render(now).expect("in time");
        left -= now;
    }
}

fn sound(p: &Project, setup: Setup, n: usize, block: u32) -> Vec<Frame> {
    let mut s = session(p, setup);
    let wait = s.wait().get() as usize;
    play(&mut s, n + wait, block);
    s.heard()[wait..].to_vec()
}

fn same(a: &[Frame], b: &[Frame]) {
    assert_eq!(a.len(), b.len());
    assert!(a.iter().any(|f| f[0].abs() > 0.01));
    for (i, (&left, &right)) in a.iter().zip(b).enumerate() {
        assert_eq!(
            left.map(f32::to_bits),
            right.map(f32::to_bits),
            "frame {i}: {left:?}, {right:?}"
        );
    }
}

#[test]
fn one_turn_reaches_the_bass_and_drive_at_their_own_input_times() {
    for nudge in [0, 10_000, -10_000] {
        let mut mapped = score(6144, true);
        let mut plain = score(6144, false);
        mapped.tracks[0].nudge_microseconds = nudge;
        plain.tracks[0].nudge_microseconds = nudge;
        for start in [0, 8400, 13_001] {
            let setup = Setup {
                from: q(start),
                engine: Which::Reference,
                ..STUDIO
            };
            let expected = sound(&plain, setup, 48_000, 1024);
            for (engine, block) in [(Which::Live, 257), (Which::Reference, 479)] {
                same(
                    &expected,
                    &sound(&mapped, Setup { engine, ..setup }, 48_000, block),
                );
            }
        }
    }
}

#[test]
fn a_loop_shorter_than_the_delay_with_a_direct_turn_between_two_pushes() {
    let mut mapped = score(30_123, true);
    let plain = score(30_123, false);
    mapped.region = Region {
        at: q(0),
        length: q(24_000),
        on: true,
    };
    let setup = Setup {
        looping: mapped.looping(),
        engine: Which::Reference,
        ..STUDIO
    };
    assert!(setup.looping.is_some());
    let expected = sound(&plain, setup, 96_000, 1024);
    for (engine, block) in [(Which::Live, 259), (Which::Reference, 477)] {
        same(
            &expected,
            &sound(&mapped, Setup { engine, ..setup }, 96_000, block),
        );
    }
}

#[test]
fn the_hand_holds_1200_while_1450_sounds_and_capture_only_writes_1200() {
    let mut mapped = phrase(6144, true);
    let d = &mapped.tracks[0].devices;
    let (dirt, bass) = (d[0].macros()[0].id, d[1].id);
    lane(&mut mapped, dirt, "amount", &[(0, 0.0)]);
    lane(&mut mapped, bass, "cutoff", &[(0, 1000.0)]);
    let mut plain = phrase(6144, false);
    let d = &plain.tracks[0].devices;
    let (bass, drive) = (d[1].id, d[3].id);
    lane(
        &mut plain,
        bass,
        "cutoff",
        &[(0, 950.0), (12000, 1450.0), (18000, 1250.0), (24000, 950.0)],
    );
    lane(
        &mut plain,
        drive,
        "drive",
        &[(0, 2.5), (12000, 4.5), (24000, 2.5)],
    );
    lane(
        &mut plain,
        drive,
        "oversampling",
        &[(0, 0.0), (12000, 1.0), (24000, 0.0)],
    );
    let expected = sound(
        &plain,
        Setup {
            engine: Which::Reference,
            ..STUDIO
        },
        48_000,
        1024,
    );
    for engine in [Which::Live, Which::Reference] {
        let mut s = session(&mapped, Setup { engine, ..STUDIO });
        let wait = s.wait().get() as usize;
        assert_eq!(wait, 6176);
        play(&mut s, 9600, 256);
        assert_eq!(s.turn(0, 0.5, Quantize::Off).unwrap().position, q(12000));
        assert_eq!(s.turn(1, 1200.0, Quantize::Off).unwrap().position, q(12000));
        assert_eq!(s.held_control(1), Some(1200.0));
        play(&mut s, 6000, 256);
        assert_eq!(s.release(1, Quantize::Off).unwrap().position, q(18_000));
        play(&mut s, 6000, 256);
        assert_eq!(s.release(0, Quantize::Off).unwrap().position, q(24_000));
        play(&mut s, 26400 + wait, 256);
        same(&expected, &s.heard()[wait..]);
        let take = s.capture(q(48_000)).unwrap();
        let reopened = Project::from_text(&mapped.with_take(&take).to_text()).unwrap();
        let song = reopened.song(RATE).unwrap();
        assert_eq!(song.control_count(), 2);
        assert_eq!(song.value_at(0, q(12_000)), Some(0.5));
        assert_eq!(song.value_at(1, q(12_000)), Some(1200.0));
        assert_eq!(song.value_at(1, q(18_000)), Some(1000.0));
        assert_eq!(song.value_at(0, q(24_000)), Some(0.0));
        let print = export(&song, build(&reopened, RATE).unwrap().rig, q(48_000)).unwrap();
        same(&expected, &print.mix[..48_000]);
        same(&expected, &print.stems[0][..48_000]);
    }
}

fn perform(p: &Project) -> (Player, Stage) {
    let rig = build(p, RATE).expect("devices").rig;
    Player::live(p.song(RATE).expect("score"), rig, STUDIO).expect("plays")
}

fn run((player, stage): &mut (Player, Stage), blocks: usize) -> Vec<Frame> {
    let mut out = vec![[0.0; 2]; blocks * 480];
    for block in out.chunks_mut(480) {
        for _ in 0..if player.is_changing() { 20 } else { 1 } {
            player.keep_up().expect("keep up");
        }
        stage.play(block);
    }
    assert_eq!(player.health(), engine::Health::default());
    out
}

#[test]
fn a_macro_turn_without_a_lane_follows_the_held_voice_into_both_rigs() {
    let mut p = phrase(0, true);
    let knob = p.tracks[0].devices[0].macros()[0].id;
    let mut band = perform(&p);
    let mut heard = run(&mut band, 25);
    band.0.change(build(&p, RATE).unwrap().rig).unwrap();
    p.apply(&Edit::set(knob, "amount", 0.5));
    band.0.set_bases(&Bases::of(&p));
    heard.extend(run(&mut band, 76));
    assert!(band.0.changed_at().is_some());
    let mut plain = phrase(0, false);
    let d = &plain.tracks[0].devices;
    let (bass, drive) = (d[1].id, d[3].id);
    lane(&mut plain, bass, "cutoff", &[(0, 650.0), (12000, 950.0)]);
    lane(&mut plain, drive, "drive", &[(12000, 4.5)]);
    lane(&mut plain, drive, "oversampling", &[(12000, 1.0)]);
    let expected = sound(
        &plain,
        Setup {
            engine: Which::Reference,
            ..STUDIO
        },
        48_000,
        1024,
    );
    same(&expected, &heard[32..48_032]);
}

#[test]
fn a_rig_rejoining_between_two_turns_picks_up_each_path_separately() {
    let mut mapped = score(6144, true);
    let mut plain = score(6144, false);
    for p in [&mut mapped, &mut plain] {
        p.region = Region {
            at: q(0),
            length: q(24_000),
            on: true,
        };
    }
    let setup = Setup {
        looping: mapped.looping(),
        ..STUDIO
    };
    let mut band = Player::live(
        mapped.song(RATE).unwrap(),
        build(&mapped, RATE).unwrap().rig,
        setup,
    )
    .unwrap();
    let mut heard = run(&mut band, 83);
    band.0.change(build(&mapped, RATE).unwrap().rig).unwrap();
    heard.extend(run(&mut band, 131));
    assert!(band.0.changed_at().is_some());
    let expected = sound(
        &plain,
        Setup {
            engine: Which::Reference,
            ..setup
        },
        96_000,
        1024,
    );
    same(&expected, &heard[6176..102_176]);
}

#[test]
fn one_knob_reaches_the_selector_and_an_inner_macro_on_the_strike() {
    let mut mapped = phrase(0, true);
    let inner = mapped.tracks[0].devices[0].macros()[0].id;
    let mut layer = Layer::new("Only when bright");
    layer.selector = [64, 127];
    mapped.tracks[0].devices[0].layer = Some(layer.id);
    let mut rack = Device::rack(INSTRUMENT, vec![layer]);
    let mut knob = Macro::new("Open");
    knob.routes = vec![
        Push::new(rack.id, "selector", 63.0, 63.6),
        Push::new(inner, "amount", 0.0, 0.5),
    ];
    let id = knob.id;
    rack.rack.as_mut().unwrap().macros.push(knob);
    mapped.tracks[0].devices.insert(0, rack);
    lane(
        &mut mapped,
        id,
        "amount",
        &[(0, 0.0), (24_000, 1.0), (48_000, 0.0)],
    );
    let mut plain = phrase(0, false);
    let d = &plain.tracks[0].devices;
    let (bass, drive) = (d[1].id, d[3].id);
    // Feed the same single strike to an ordinary voice. Include
    // the frames after the strike: the oversampling filter sees
    // those inputs before its output for the last 32 frames.
    plain.tracks[0].placements[0].length = q(24_000);
    lane(&mut plain, bass, "cutoff", &[(0, 950.0), (24_000, 650.0)]);
    lane(&mut plain, drive, "drive", &[(0, 4.5), (24_000, 2.5)]);
    lane(
        &mut plain,
        drive,
        "oversampling",
        &[(0, 1.0), (24_000, 0.0)],
    );
    let expected = sound(
        &plain,
        Setup {
            engine: Which::Reference,
            ..STUDIO
        },
        24_000,
        1024,
    );
    for engine in [Which::Live, Which::Reference] {
        let got = sound(&mapped, Setup { engine, ..STUDIO }, 48_000, 513);
        assert!(got[..24_000].iter().all(|&f| f.map(f32::to_bits) == [0; 2]));
        same(&expected, &got[24_000..48_000]);
    }
}

#[test]
fn a_missing_destination_is_named_and_the_others_still_sound() {
    let mut song = score(6144, true);
    let plain = score(6144, false);
    song.tracks[0].devices[0].rack.as_mut().unwrap().macros[0]
        .routes
        .push(Push::new(Id::new(), "brightness", 0.0, 1.0));
    let saved = Project::from_text(&song.to_text()).unwrap();
    let built = build(&saved, RATE).unwrap();
    assert_eq!(built.unheard.len(), 1);
    assert_eq!(
        built.unheard[0].name,
        "mapping from Dirt to brightness on Bass"
    );
    same(
        &sound(&plain, STUDIO, 48_000, 1024),
        &sound(&saved, STUDIO, 48_000, 257),
    );
}

fn crowded() -> Project {
    let mut p = phrase(0, false);
    let outside = Layer::new("Top");
    let inside = Layer::new("Deep");
    let mut outer = Device::rack(INSTRUMENT, vec![outside.clone()]);
    let mut inner = Device::rack(INSTRUMENT, vec![inside.clone()]).inside(&outside);
    let bass = device("bass").inside(&inside);
    let mut late = device("lookahead").inside(&inside);
    late.settings.insert("frames".into(), 47_000.into());
    let after: Vec<_> = (0..8)
        .map(|_| device("soft clipper").inside(&inside))
        .collect();
    for rack in [&mut outer, &mut inner] {
        for _ in 0..8 {
            let mut knob = Macro::new("Reach");
            knob.routes.push(Push::new(bass.id, "cutoff", 0.0, 100.0));
            for effect in &after {
                knob.routes.push(Push::new(effect.id, "drive", 0.0, 0.25));
            }
            p.controls.push(Control {
                turns: Address::new(knob.id, "amount"),
                steps: vec![Step::line(q(0), 0.0), Step::new(q(65_536), 1.0)],
                ..Control::default()
            });
            rack.rack.as_mut().expect("rack").macros.push(knob);
        }
    }
    p.tracks[0].devices = vec![outer, inner, bass, late];
    p.tracks[0].devices.extend(after);
    p
}

#[test]
fn an_engine_can_hold_65536_later_deliveries_and_refuses_one_more() {
    let p = crowded();
    for engine in [Which::Live, Which::Reference] {
        let mut s = session(&p, Setup { engine, ..STUDIO });
        // One change at 0 and every 64 frames, so 512 turns by
        // each of 16 hands, each for eight later devices.
        play(&mut s, 32_768 - 2400, 256);
        assert!(matches!(
            s.render(1),
            Err(headless::SessionError::Schedule(
                engine::ScheduleError::Full
            ))
        ));
    }
}

// A driven bass behind a long lookahead in parallel with a dry
// layer. A turn adds to one cutoff and subtracts from the other.
fn layered() -> Project {
    let mut p = phrase(6144, true);
    p.tracks[0].placements[0].length = q(96_000);
    let dry = Layer::new("Air");
    let mut top = device("bass").inside(&dry);
    top.settings.insert("cutoff".into(), 1300.into());
    top.settings.insert("spread".into(), 2.into());
    let d = &mut p.tracks[0].devices;
    let rack = d[0].rack.as_mut().expect("rack");
    rack.layers.push(dry);
    rack.macros[0].value = 0.5;
    rack.macros[0]
        .routes
        .push(Push::new(top.id, "cutoff", -50., -150.));
    d.push(top);
    p
}

// No macros, racks or lookahead on either of these two tracks.
fn two_tracks() -> Project {
    let mut plain = phrase(0, false);
    plain.tracks[0].placements[0].length = q(96_000);
    let mut bass = device("bass");
    bass.settings.insert("cutoff".into(), 950.into());
    let mut drive = device("drive");
    drive.settings.insert("drive".into(), 4.5.into());
    drive.settings.insert("oversampling".into(), 1.into());
    plain.tracks[0].devices = vec![bass, drive];
    let mut dry = device("bass");
    dry.settings.insert("cutoff".into(), 1200.into());
    dry.settings.insert("spread".into(), 2.into());
    plain.tracks.push(Track {
        name: "Dry".into(),
        devices: vec![dry],
        placements: vec![Placement {
            length: q(96_000),
            ..Placement::default()
        }],
        ..Track::default()
    });
    plain
}

#[test]
fn save_the_layered_bass_and_recall_it_in_another_song() {
    use project::{RackEdit, RackPreset};
    let original = layered();
    let rack = original.tracks[0].devices[0].id;
    let (preset, left) = original
        .rack_preset(rack, &std::collections::HashMap::new())
        .unwrap();
    assert_eq!(left, Vec::<String>::new());
    let preset = RackPreset::from_text(&preset.to_text().unwrap()).unwrap();
    let mut other = phrase(0, false);
    other.tracks[0].placements[0].length = q(96_000);
    other.tracks[0].devices.clear();
    let on = Some(other.tracks[0].id);
    other
        .try_apply(&Edit::Rack(RackEdit::Recall { on, preset }))
        .unwrap();
    let reopened = Project::from_text(&other.to_text()).unwrap();
    let plain = two_tracks();
    let reference = Setup {
        engine: Which::Reference,
        ..STUDIO
    };
    let expected = sound(&plain, reference, 96_000, 1024);
    let mut later = two_tracks();
    for track in later.tracks.iter_mut() {
        track.placements[0].at = q(512);
    }
    // Leave more than the entire filter history and the fade in
    // silence. The very first note must sound the same either way.
    same(&expected, &sound(&later, reference, 96_512, 113)[512..]);
    for p in [&original, &reopened] {
        same(&expected, &sound(p, STUDIO, 96_000, 257));
        same(&expected, &sound(p, reference, 96_000, 479));
        let printed = export(
            &p.song(RATE).unwrap(),
            build(p, RATE).unwrap().rig,
            q(96_000),
        )
        .unwrap();
        same(&expected, &printed.mix[..96_000]);
        same(&expected, &printed.stems[0][..96_000]);
    }
}
