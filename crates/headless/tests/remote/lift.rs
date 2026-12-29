//! Inspect the plain values at the plugin, including the first one after a release.

use headless::{Quantize, Session, Setup, Which, export};
use project::Project;

use crate::{
    LIVE, RATE, Rack,
    jumps::{open, rig, sweep},
    q,
};

const HANDS: [(u32, Option<f64>); 4] = [
    (12_000, Some(0.8)),
    (18_000, None),
    (30_000, Some(0.2)),
    (36_000, None),
];

/// A sweep to one in 48,000 frames ends with a jump back to zero.
/// Each hand spans part of one quarter. Neither release falls on a grid tick.
fn check(rack: &Rack) {
    let mut expected: Vec<_> = (0_u32..48_000)
        .step_by(64)
        .filter(|f| !(12_000..18_000).contains(f) && !(30_000..36_000).contains(f))
        .map(|f| (u64::from(f), f64::from(f) / 48_000.0))
        .collect();
    expected.extend([
        (12_000, 0.8),
        (18_000, 0.375),
        (30_000, 0.2),
        (36_000, 0.75),
        (48_000, 0.0),
    ]);
    expected.sort_by_key(|(frame, _)| *frame);
    let heard = rack.turned(1, 1);
    assert_eq!(
        heard.len(),
        expected.len(),
        "{:?}",
        &heard[..heard.len().min(3)]
    );
    for (got, want) in heard.into_iter().zip(expected) {
        assert_eq!(got, want);
    }
}

fn until(engine: &mut Session, end: u32, size: u32) {
    let mut now = u32::try_from(engine.next().get()).expect("before the end");
    while now < end {
        let frames = size.min(end - now);
        engine.render(frames).expect("a block");
        now += frames;
    }
}

#[test]
fn the_plugin_hears_both_releases_through_capture_and_export() {
    let project = sweep(q(2, 1), false);
    for engine in [Which::Live, Which::Reference] {
        for block in [64, 256, 1024] {
            let rack = Rack::new(&[(1, 0)]);
            let song = project.song(RATE).unwrap();
            let setup = Setup { engine, ..LIVE };
            let mut session = Session::new(song, rig(&project, &rack), setup).unwrap();
            for (frame, value) in HANDS {
                until(&mut session, frame - 2_400, block);
                let landing = match value {
                    Some(v) => session.turn(0, v, Quantize::Off),
                    None => session.release(0, Quantize::Off),
                }
                .unwrap();
                assert_eq!(landing.position, q(i64::from(frame), 24_000));
                assert_eq!(session.held_control(0), value);
            }
            until(&mut session, 54_000, block);
            check(&rack);
            let written = session.capture(q(9, 4)).unwrap();
            let saved = project.with_take(&written).to_text();
            let reopened = Project::from_text(&saved).unwrap();
            let rack = Rack::new(&[(1, 0)]);
            let output = export(
                &reopened.song(RATE).unwrap(),
                rig(&reopened, &rack),
                q(9, 4),
            )
            .unwrap();
            assert!(output.mix.len() >= 54_000);
            check(&rack);
        }
    }
}

#[test]
fn the_live_player_returns_on_the_same_frames_as_both_engines() {
    let project = sweep(q(2, 1), false);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(&project, &rack);
    let mut now = 0;
    let mut play_to = |player: &mut headless::Player, end: usize| {
        while now < end {
            let size = (end - now).min(256);
            player.keep_up().unwrap();
            stage.play(&mut [[0.0; 2]; 256][..size]);
            now += size;
        }
        player.keep_up().unwrap();
    };
    for (frame, value) in HANDS {
        play_to(&mut player, frame as usize - 2_400);
        let landing = match value {
            Some(v) => player.turn(0, v, Quantize::Off),
            None => player.release(0, Quantize::Off),
        }
        .unwrap();
        assert_eq!(landing.position, q(i64::from(frame), 24_000));
        assert_eq!(player.held_control(0), value);
    }
    play_to(&mut player, 54_000);
    check(&rack);
    assert_eq!(player.health(), engine::Health::default());
}

#[test]
fn a_release_goes_to_both_sides_of_a_device_change() {
    let mut project = sweep(q(8, 1), false);
    project.speed = q(480, 1);
    let mut changed = project.clone();
    changed.tracks[0].devices.push(crate::late(3_000));
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(&project, &rack);
    let grid = Quantize::Beats(1);
    for block in 0..270 {
        player.keep_up().unwrap();
        match block {
            30 => assert_eq!(player.turn(0, 0.8, grid).unwrap().position, q(2, 1)),
            42 => {
                player.edit(changed.song(RATE).unwrap()).unwrap();
                player.change(rig(&changed, &rack)).unwrap();
                assert!(player.is_changing());
                assert_eq!(player.held_control(0), Some(0.8));
                assert_eq!(player.release(0, grid).unwrap().position, q(3, 1));
                // The current player can still be asked for the take.
                // Check it before the new chain replaces it.
                let pending = player.capture(q(4, 1)).unwrap();
                assert_eq!(pending.value_at(0, q(3, 1)), Some(0.375));
                assert_eq!(player.held_control(0), None);
            }
            86 => assert_eq!(player.turn(0, 0.2, grid).unwrap().position, q(5, 1)),
            108 => assert_eq!(player.release(0, grid).unwrap().position, q(6, 1)),
            _ => (),
        }
        stage.play(&mut [[0.0; 2]; 256]);
    }
    assert_eq!(player.health(), engine::Health::default());
    assert!(!player.is_changing());
    assert!(player.changed_at().is_some());
    assert_eq!(player.held_control(0), None);
    check(&rack);
    let take = player.capture(q(10, 1)).unwrap();
    let saved = changed.with_take(&take);
    let reopened = Project::from_text(&saved.to_text()).unwrap();
    let rack = Rack::new(&[(1, 0)]);
    export(
        &reopened.song(RATE).unwrap(),
        rig(&reopened, &rack),
        q(10, 1),
    )
    .unwrap();
    check(&rack);
}

#[test]
fn releasing_on_a_jump_sends_only_the_departure() {
    let mut song = sweep(q(3, 1), false);
    song.speed = q(480, 1);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(&song, &rack);
    for block in 0..145 {
        player.keep_up().unwrap();
        let grid = Quantize::Beats(1);
        match block {
            30 => assert_eq!(player.turn(0, 0.9, grid).unwrap().position, q(2, 1)),
            42 => assert_eq!(player.release(0, grid).unwrap().position, q(3, 1)),
            _ => (),
        }
        stage.play(&mut [[0.0; 2]; 256]);
    }
    let late = |rack: &Rack| {
        rack.turned(1, 1)
            .into_iter()
            .filter(|&(f, _)| f >= 12_000)
            .collect::<Vec<_>>()
    };
    assert_eq!(late(&rack), [(12_000, 0.9), (18_000, 0.0)]);
    let saved = song.with_take(&player.capture(q(4, 1)).unwrap());
    let reopened = Project::from_text(&saved.to_text()).unwrap();
    let rack = Rack::new(&[(1, 0)]);
    export(
        &reopened.song(RATE).unwrap(),
        rig(&reopened, &rack),
        q(4, 1),
    )
    .unwrap();
    assert_eq!(late(&rack), [(12_000, 0.9), (18_000, 0.0)]);
}
