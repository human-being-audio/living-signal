//! Parallel paths. The expected samples and the absolute frames
//! that the plugins report are independent of the plan.

use std::sync::Arc;

use engine::What;
use headless::{Rig, Session, Setup, Which, build_with, export};
use project::{
    Address, Control, Device, Layer, Note, Project, Step,
    racks::{EFFECT, INSTRUMENT, NOTES},
};
use touch::{Tuning, Velocity};

use crate::{LIVE, RATE, Rack, effect, late, project, q, synth};

fn note(frame: i64, length: i64, key: u8) -> Note {
    Note {
        at: q(frame, 24_000),
        length: q(length, 24_000),
        key,
        ..Note::default()
    }
}

fn phrase(devices: Vec<Device>, notes: Vec<Note>) -> Project {
    let mut song = project(devices, vec![]);
    song.speed = q(120, 1);
    song.clips[0].notes = notes;
    song.clips[1].notes.clear();
    song.tracks[1].placements.clear();
    song
}

fn select(song: &mut Project, at: usize, changes: &[(i64, f64)]) {
    let part = song.tracks[0].devices[at].id;
    song.controls.push(Control {
        turns: Address::new(part, "selector"),
        steps: changes
            .iter()
            .map(|&(at, v)| Step::new(q(at, 24_000), v))
            .collect(),
        ..Control::default()
    });
}

fn play(song: &Project, rig: Rig, setup: Setup, block: u32, count: u32) -> Session {
    let score = song.song(RATE).expect("score");
    let mut session = Session::new(score, rig, setup).expect("session");
    for _ in 0..count {
        session.render(block).expect("a complete block");
    }
    session
}

fn layers(first: Layer, second: Layer) -> Vec<Device> {
    let one = synth(1).inside(&first);
    let two = synth(2).inside(&second);
    vec![Device::rack(INSTRUMENT, vec![first, second]), one, two]
}

fn impulses() -> Project {
    let clean = Layer::new("Clean");
    let slow = Layer::new("Slow");
    let voice = Layer::new("Voice");
    let mut song = phrase(
        vec![
            Device::rack(INSTRUMENT, vec![clean.clone(), slow.clone()]),
            synth(1).inside(&clean),
            Device::rack(INSTRUMENT, vec![voice.clone()]).inside(&slow),
            synth(2).inside(&voice),
            late(6_144).inside(&slow),
            effect(3).inside(&slow),
        ],
        vec![note(63, 1, 60), note(1024, 1, 61)],
    );
    for at in [3, 5] {
        let part = song.tracks[0].devices[at].id;
        song.controls.push(Control {
            turns: Address::new(part, 42_u32),
            steps: vec![Step::new(q(0, 1), 0.0), Step::new(q(63, 24_000), 1.0)],
            ..Control::default()
        });
    }
    song
}

fn band(song: &Project) -> (Rack, Rig) {
    let band = Rack::new(&[(1, 0), (2, 0), (3, 0)]);
    band.state(1).level = Some(0.25);
    band.state(2).level = Some(0.5);
    let rig = build_with(song, RATE, &|_, at| {
        let number = match at {
            1 => 1,
            3 => 2,
            5 => 3,
            _ => return None,
        };
        Some(Arc::clone(&band.0[&number].1))
    })
    .expect("a graph")
    .rig;
    (band, rig)
}

#[test]
fn two_impulses_meet_on_6207_and_reopen_on_63_in_the_mix_and_the_stem() {
    let song = impulses();
    for engine in [Which::Reference, Which::Live] {
        let (band, rig) = band(&song);
        assert_eq!(rig.tracks.len(), 2);
        let ids: Vec<_> = rig.outlets.iter().map(|o| o.0).collect();
        assert_eq!(
            ids,
            song.tracks[0]
                .devices
                .iter()
                .map(|d| d.id.get())
                .collect::<Vec<_>>()
        );
        let session = play(&song, rig, Setup { engine, ..LIVE }, 479, 80);
        let heard = session.heard();
        assert_eq!(session.wait().get(), 6144);
        for (i, &frame) in heard[..30_144].iter().enumerate() {
            let value = if i == 6207 || i == 7168 { 0.75 } else { 0.0 };
            assert_eq!(frame, [value; 2], "frame {i}, {engine:?}");
        }
        assert!(band.turned(2, 42).contains(&(63, 1.0)));
        assert!(band.turned(3, 42).contains(&(6207, 1.0)));
        let told = band.told(2);
        let same: Vec<_> = told.into_iter().filter(|&(at, _)| at == 63).collect();
        assert_eq!(
            same,
            [
                (
                    63,
                    What::Set {
                        setting: 42,
                        value: 1.0
                    }
                ),
                (63, What::on(60))
            ]
        );
        let take = session.capture(q(1, 1)).unwrap();
        let captured = song.with_take(&take);
        let opened = Project::from_text(&captured.to_text()).unwrap();
        let (_, rig) = self::band(&opened);
        let product = export(&opened.song(RATE).unwrap(), rig, q(1, 1)).unwrap();
        assert_eq!(product.mix[63], [0.75; 2]);
        assert_eq!(product.stems[0][63], [0.75; 2]);
        assert_eq!(
            crate::differs(&heard[6144..30144], &product.mix[..24_000]),
            None
        );
        assert_eq!(
            crate::differs(&heard[6144..30144], &product.stems[0][..24_000]),
            None
        );
    }
}

#[test]
fn a_release_follows_its_strike_across_a_selector_change_on_another_strike() {
    let mut a = Layer::new("Body");
    a.selector = [0, 63];
    a.keys = [59, 60];
    a.velocity = [28_100, 28_101];
    let mut b = Layer::new("Edge");
    b.selector = [64, 127];
    b.keys = [60, 61];
    let special = |key, attack, frame, length| Note {
        velocity: Velocity::new(attack),
        release: Velocity::new(50_004),
        tuning: Tuning::new(-123),
        ..note(frame, length, key)
    };
    let notes = vec![
        special(58, 28_101, 9, 1),
        special(59, 28_099, 10, 1),
        special(60, 28_102, 12, 1),
        special(59, 28_100, 18, 1),
        special(60, 28_101, 30, 1400),
        note(1024, 300, 61),
        note(1025, 20, 62),
        note(1430, 1, 60),
    ];
    let mut song = phrase(layers(a, b), notes);
    select(&mut song, 0, &[(0, 63.0), (1024, 63.5)]);
    let hit = |key, v| What::NoteOn {
        key,
        velocity: Velocity::new(v),
        tuning: Tuning::new(-123),
    };
    let off = |key| What::NoteOff {
        key,
        velocity: Velocity::new(50_004),
    };
    for engine in [Which::Reference, Which::Live] {
        let rack = Rack::new(&[(1, 0), (2, 100)]);
        let session = play(&song, rack.rig(&song), Setup { engine, ..LIVE }, 512, 7);
        assert_eq!(session.played(0).len(), 16);
        assert_eq!(
            rack.told(1),
            [
                // The second instrument takes 100 frames. The graph
                // puts the first one's wait before it.
                (118, hit(59, 28_100)),
                (119, off(59)),
                (130, hit(60, 28_101)),
                (1530, off(60))
            ]
        );
        assert_eq!(
            rack.told(2),
            [
                (1024, What::on(61)),
                (1324, What::off(61)),
                (1430, What::on(60)),
                (1431, What::off(60))
            ]
        );
    }
}

#[test]
fn two_note_chains_can_meet_on_one_key_without_releasing_the_later_strike() {
    let mut low = Layer::new("Below");
    low.transpose = -12;
    let direct = Layer::new("Straight");
    let mut third = Layer::new("Lower");
    third.transpose = -4;
    let devices = vec![
        Device::rack(NOTES, vec![low.clone(), direct]),
        Device::rack(NOTES, vec![third]).inside(&low),
        synth(1),
    ];
    let song = phrase(
        devices,
        vec![note(0, 100, 60), note(50, 90, 76), note(140, 1, 11)],
    );
    for engine in [Which::Reference, Which::Live] {
        let rack = Rack::new(&[(1, 0)]);
        let session = play(&song, rack.rig(&song), Setup { engine, ..LIVE }, 73, 6);
        assert_eq!(session.played(0).len(), 6);
        assert_eq!(
            rack.told(1),
            [
                (0, What::on(44)),
                (0, What::on(60)),
                (50, What::off(60)),
                (50, What::on(60)),
                (50, What::on(76)),
                (100, What::off(44)),
                (140, What::off(60)),
                (140, What::off(76)),
                (140, What::on(11)),
                (141, What::off(11)),
            ]
        );
        assert_eq!(rack.state(1).keys, 0);
        let capture = session.capture(q(1, 16)).unwrap();
        let captured = song.with_take(&capture);
        let replacement = Rack::new(&[(1, 0)]);
        play(&captured, replacement.rig(&captured), LIVE, 137, 4);
        assert_eq!(replacement.told(1), rack.told(1));
    }
}

#[test]
fn effect_chains_keep_running_and_a_selector_moves_one_gain_in_five_ms() {
    let mut wet = Layer::new("Delayed");
    wet.selector = [64, 127];
    let mut song = phrase(
        vec![
            synth(1),
            Device::rack(EFFECT, vec![Layer::new("Dry"), wet.clone()]),
            late(713).inside(&wet),
            effect(2).inside(&wet),
        ],
        vec![note(0, 10_000, 47)],
    );
    select(
        &mut song,
        1,
        &[(0, 127.0), (510, 0.0), (1024, 64.0), (1144, 0.0)],
    );
    for engine in [Which::Reference, Which::Live] {
        let rack = Rack::new(&[(1, 0), (2, 0)]);
        rack.state(1).level = Some(0.25);
        let session = play(&song, rack.rig(&song), Setup { engine, ..LIVE }, 479, 12);
        let heard = session.heard();
        assert_eq!(session.wait().get(), 713);
        assert!(rack.state(2).next >= 4000);
        for (at, value) in [
            (0, 0.5),
            (509, 0.5),
            (569, 0.4375),
            (629, 0.375),
            (749, 0.25),
            (1023, 0.25),
            (1143, 0.375),
            (1203, 0.3125),
            (1263, 0.25),
        ] {
            assert_eq!(heard[713 + at], [value; 2], "frame {at} of {engine:?}");
        }
    }
}

#[test]
fn the_delay_can_be_longer_than_the_loop_and_turns_need_no_new_strike() {
    let mut song = impulses();
    song.tracks[0].devices[4]
        .settings
        .insert("frames".into(), 30_123.into());
    song.region = project::Region {
        at: q(0, 1),
        length: q(1, 1),
        on: true,
    };
    for engine in [Which::Reference, Which::Live] {
        let (_, rig) = band(&song);
        let setup = Setup {
            engine,
            looping: song.looping(),
            ..LIVE
        };
        assert!(setup.looping.is_some());
        let session = play(&song, rig, setup, 477, 270);
        assert_eq!(session.wait().get(), 30_123);
        let heard = session.heard();
        for at in 0..96_000 {
            let value = if matches!(at % 24_000, 63 | 1024) {
                0.75
            } else {
                0.0
            };
            assert_eq!(heard[30_123 + at], [value; 2], "{at} of {engine:?}");
        }
    }
}

fn run(player: &mut headless::Player, stage: &mut headless::Stage, pieces: usize) {
    for _ in 0..pieces {
        for _ in 0..if player.is_changing() { 20 } else { 1 } {
            player.keep_up().expect("handover");
        }
        stage.play(&mut [[0.0; 2]; 256]);
    }
    assert_eq!(player.health(), engine::Health::default());
}

fn selectable() -> Project {
    let mut left = Layer::new("From");
    left.selector = [0, 63];
    let mut right = Layer::new("To");
    right.selector = [64, 127];
    phrase(layers(left, right), vec![note(0, 48_000, 42)])
}

#[test]
fn held_keys_survive_a_turn_and_an_edit_that_keeps_one_plugin() {
    let mut song = selectable();
    let rack = Rack::new(&[(1, 0), (2, 100), (3, 0)]);
    let (mut player, mut stage) = crate::live(&song, &rack);
    run(&mut player, &mut stage, 21);
    assert_eq!(rack.state(1).keys, 1 << 42);
    player.stop();
    run(&mut player, &mut stage, 23);
    assert_eq!(rack.state(1).keys, 0);
    player.press(0, model::NoteEvent::on(60), None).unwrap();
    run(&mut player, &mut stage, 21);
    assert_eq!(rack.state(1).keys, 1 << 60);
    song.tracks[0].devices[0]
        .settings
        .insert("selector".into(), 100.into());
    player.set_bases(&headless::Bases::of(&song));
    run(&mut player, &mut stage, 21);
    assert_eq!(rack.state(1).keys, 1 << 60);
    assert_eq!(rack.state(2).keys, 0);
    song.tracks[0].devices[2]
        .settings
        .insert("test slot".into(), 3.into());
    song.tracks[0].devices.push(late(3000));
    player.change(rack.rig(&song)).unwrap();
    run(&mut player, &mut stage, 100);
    assert!(!player.is_changing());
    assert!(player.refused().is_none());
    assert_eq!(rack.state(1).keys, 1 << 60, "original strike");
    assert_eq!(rack.state(3).keys, 0, "no strike in the new layer");
    player.press(0, model::NoteEvent::off(60), None).unwrap();
    player.press(0, model::NoteEvent::on(72), None).unwrap();
    run(&mut player, &mut stage, 25);
    assert_eq!(rack.state(1).keys, 0);
    assert_eq!(rack.state(3).keys, 1 << 72);
    player.press(0, model::NoteEvent::off(72), None).unwrap();
    run(&mut player, &mut stage, 25);
    assert_eq!(rack.state(3).keys, 0);
}

fn chord(n: i8) -> Device {
    let stack = (0..n).map(|transpose| Layer {
        transpose,
        ..Layer::new("Voice")
    });
    Device::rack(NOTES, stack.collect())
}

#[test]
fn a_dense_chord_run_refuses_a_press_before_it_can_lose_the_release_or_the_take() {
    let song = phrase(vec![chord(16), synth(1)], vec![]);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = crate::live(&song, &rack);
    let mut block = [[0.0; 2]; 1024];
    for _ in 0..2 {
        player.keep_up().unwrap();
        stage.play(&mut block);
    }
    let mut accepted = 0;
    let mut refused = 0;
    for batch in 0..3 {
        let start = accepted;
        for tap in 0..410 {
            let sound = 1024 + batch * 1024 + tap * 2;
            let when = |sound| {
                Some(headless::Moment {
                    sound,
                    margin: 1120,
                })
            };
            match player.press(0, model::NoteEvent::on(48), when(sound)) {
                Ok(()) => {
                    accepted += 1;
                    player
                        .press(0, model::NoteEvent::off(48), when(sound + 1))
                        .unwrap();
                }
                Err(headless::SessionError::Schedule(engine::ScheduleError::Full)) => refused += 1,
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(accepted - start, 46, "room freed for another block");
        player.keep_up().unwrap();
        stage.play(&mut block);
        assert_eq!(player.health(), engine::Health::default());
        assert_eq!(rack.state(1).keys, 0);
        assert_eq!(rack.told(1).len(), accepted * 32);
    }
    assert!(refused > 0);
    let take = player.take(q(1, 1)).unwrap();
    let notes = take
        .clips()
        .iter()
        .map(|clip| clip.notes().len())
        .sum::<usize>();
    assert_eq!(notes, accepted);
}

#[test]
fn eight_short_callbacks_leave_a_take_that_an_export_can_play_in_one_block() {
    let written: Vec<_> = (0..46).map(|i| note(2100 + 2 * i, 1, 80)).collect();
    let song = phrase(vec![chord(16), synth(1)], written);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = crate::live(&song, &rack);
    run(&mut player, &mut stage, 8);
    let mut accepted = 0;
    for batch in 0..8 {
        for tap in 0..8 {
            let sound = 1024 + 128 * batch + tap * 2;
            let when = |sound| {
                Some(headless::Moment {
                    sound,
                    margin: 1120,
                })
            };
            match player.press(0, model::NoteEvent::on(48), when(sound)) {
                Ok(()) => {
                    accepted += 1;
                    player
                        .press(0, model::NoteEvent::off(48), when(sound + 1))
                        .unwrap();
                }
                Err(headless::SessionError::Schedule(engine::ScheduleError::Full)) => {}
                other => panic!("{other:?}"),
            }
        }
        player.keep_up().unwrap();
        stage.play(&mut [[0.0; 2]; 128]);
    }
    assert_eq!(accepted, 46);
    assert_eq!(rack.state(1).keys, 0);
    assert_eq!(rack.told(1).len(), 92 * 32);
    assert_eq!(player.health(), engine::Health::default());
    run(&mut player, &mut stage, 16);
    let take = player.take(q(1, 1)).unwrap();
    let captured = song.with_take(&take);
    for engine in [Which::Reference, Which::Live] {
        let other = Rack::new(&[(1, 0)]);
        play(
            &captured,
            other.rig(&captured),
            Setup { engine, ..LIVE },
            1024,
            5,
        );
        assert_eq!(other.state(1).keys, 0);
        assert_eq!(other.told(1).len(), 92 * 32);
    }
    let other = Rack::new(&[(1, 0)]);
    let _product = export(&take, other.rig(&captured), q(1, 1)).unwrap();
    assert_eq!(other.told(1).len(), 92 * 32);
}

#[test]
fn a_split_with_no_such_node_is_a_bad_rig() {
    let song = selectable();
    for engine in [Which::Live, Which::Reference] {
        let rack = Rack::new(&[(1, 0), (2, 100)]);
        let mut rig = rack.rig(&song);
        rig.tracks[0].node = timing::NodeId::new(u32::MAX);
        let made = Session::new(song.song(RATE).unwrap(), rig, Setup { engine, ..LIVE });
        assert_eq!(made.err(), Some(headless::SessionError::WrongTracks));
    }
}

#[test]
fn a_press_queued_before_the_first_handover_pays_for_the_chord_only_once() {
    let written = (0..46).map(|i| note(1120 + 2 * i, 1, 80)).collect();
    let song = phrase(vec![chord(16), synth(1)], written);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = crate::live(&song, &rack);
    stage.play(&mut [[0.0; 2]; 1024]);
    for i in 0..46 {
        let at = |sound| {
            Some(headless::Moment {
                sound,
                margin: 1120,
            })
        };
        player
            .press(0, model::NoteEvent::on(48), at(2 * i))
            .unwrap();
        player
            .press(0, model::NoteEvent::off(48), at(2 * i + 1))
            .unwrap();
    }
    run(&mut player, &mut stage, 16);
    assert_eq!(rack.state(1).keys, 0);
    assert_eq!(rack.told(1).len(), 92 * 32);
}

#[test]
fn the_score_cannot_spend_the_same_place_twice_across_a_callback_boundary() {
    for engine in [Which::Live, Which::Reference] {
        for n in [92, 93] {
            let written = (0..n).map(|i| note(950 + 2 * i, 1, 48)).collect();
            let song = phrase(vec![chord(16), synth(1)], written);
            let rack = Rack::new(&[(1, 0)]);
            let rig = rack.rig(&song);
            let result = Session::new(song.song(RATE).unwrap(), rig, Setup { engine, ..LIVE })
                .and_then(|mut session| {
                    for _ in 0..8 {
                        session.render(512)?;
                    }
                    Ok(())
                });
            if n == 92 {
                assert_eq!(result, Ok(()));
                assert_eq!(rack.state(1).keys, 0);
                assert_eq!(rack.told(1).len(), 92 * 32);
            } else {
                assert_eq!(
                    result,
                    Err(headless::SessionError::Schedule(
                        engine::ScheduleError::Full
                    ))
                );
            }
        }
    }
}
