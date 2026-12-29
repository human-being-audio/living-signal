//! The plugin has already turned its own knob. Check the frames
//! where the host actually tells it anything, then replay Capture.

use crate::{
    LIVE, RATE, Rack,
    jumps::{open, rig, sweep},
    q,
};
use engine::{
    Gesture,
    Movement::{self, Begin, End, Value},
    Origin,
};
use headless::{Quantize, Session, Setup, Which};
use project::Project;

// Present one grid interval in the piece that reports the turn.
// CLAP cannot withdraw a later point from inside the same input
// list. Its adapter reports that ambiguity in the worker tests.
fn piece(stage: &mut headless::Stage, n: usize) {
    let frames = match n {
        1 | 3 => 64,
        2 | 4 => 448,
        _ => 256,
    };
    stage.play(&mut [[0.0; 2]; 448][..frames]);
}

fn movement(at: u32, change: Movement) -> Gesture {
    Gesture {
        setting: 1,
        at,
        origin: Origin::Process,
        movement: change,
    }
}

#[test]
fn touch_holds_back_the_prepared_sweep_and_capture_starts_at_the_input_sample() {
    let project = sweep(q(2, 1), false);
    for latency in [0, 3_000] {
        let rack = Rack::new(&[(1, latency)]);
        let (mut player, mut stage) = open(&project, &rack);
        let id = player.song().control_id(0);
        player.editor_touch(id, true);
        // Turn on input frame 273. Ask to let go near the end of the
        // piece. The preceding keep-up handed over through frame 2655.
        rack.state(1).edits.insert(
            2,
            vec![
                movement(12, Begin),
                movement(17, Value(0.75)),
                movement(60, End),
            ],
        );
        for n in 0..24 {
            player.keep_up().unwrap();
            piece(&mut stage, n);
        }
        let changes = player.editor_changes();
        assert!(!changes.lost);
        assert_eq!(changes.taken.len(), 1);
        assert!(changes.taken.contains(&id));
        assert_eq!(player.held_control(0), None);
        let sent = rack.turned(1, 1);
        let around: Vec<_> = sent
            .into_iter()
            .filter(|(at, _)| (256..=2_688).contains(at))
            .collect();
        assert_eq!(
            around,
            [
                (256, 256.0 / 48_000.0),
                (2_656, 2_656.0 / 48_000.0),
                (2_688, 2_688.0 / 48_000.0)
            ]
        );
        let take = player.capture(q(1, 1)).unwrap();
        let saved = project.with_take(&take).to_text();
        let reopened = Project::from_text(&saved).unwrap();
        for engine in [Which::Reference, Which::Live] {
            let other = Rack::new(&[(1, latency)]);
            let mut play = Session::new(
                reopened.song(RATE).unwrap(),
                rig(&reopened, &other),
                Setup { engine, ..LIVE },
            )
            .unwrap();
            for _ in 0..15 {
                play.render(256).unwrap();
            }
            let sent = other.turned(1, 1);
            let replay: Vec<_> = sent
                .into_iter()
                .filter(|(at, _)| (256..=2_688).contains(at))
                .collect();
            assert_eq!(
                replay,
                [
                    (256, 256.0 / 48_000.0),
                    (273, 0.75),
                    (2_656, 2_656.0 / 48_000.0),
                    (2_688, 2_688.0 / 48_000.0)
                ]
            );
        }
    }
}

#[test]
fn a_latch_is_not_echoed_and_a_late_end_cannot_release_a_physical_fader() {
    let project = sweep(q(2, 1), false);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(&project, &rack);
    rack.state(1)
        .edits
        .insert(2, vec![movement(0, Begin), movement(17, Value(0.75))]);
    rack.state(1).edits.insert(15, vec![movement(0, End)]);
    for n in 0..30 {
        player.keep_up().unwrap();
        if n == 13 {
            assert_eq!(player.held_control(0), Some(0.75));
            player.editor_touch(player.song().control_id(0), true);
            player.turn(0, 0.25, Quantize::Off).unwrap();
        }
        piece(&mut stage, n);
    }
    let sent = rack.turned(1, 1);
    let turns: Vec<_> = sent.into_iter().filter(|(at, _)| *at > 256).collect();
    assert_eq!(turns, [(5_728, 0.25)]);
    assert_eq!(player.held_control(0), Some(0.25));
}

#[test]
fn a_second_press_before_the_first_lift_is_scheduled_owns_the_setting() {
    let project = sweep(q(2, 1), false);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(&project, &rack);
    player.editor_touch(player.song().control_id(0), true);
    rack.state(1).edits.insert(
        2,
        vec![
            movement(0, Begin),
            movement(17, Value(0.75)),
            movement(18, End),
        ],
    );
    rack.state(1)
        .edits
        .insert(4, vec![movement(0, Begin), movement(19, Value(0.625))]);
    for n in 0..20 {
        player.keep_up().unwrap();
        piece(&mut stage, n);
    }
    let take = player.capture(q(1, 1)).unwrap();
    assert_eq!(take.value_at(0, q(786, 24_000)), Some(0.75));
    assert_eq!(take.value_at(0, q(787, 24_000)), Some(0.625));
    assert_eq!(take.value_at(0, q(3_000, 24_000)), Some(0.625));
    assert_eq!(player.held_control(0), Some(0.625));
}

#[test]
fn a_worker_lost_with_a_hand_down_leaves_an_audible_return_and_a_warning() {
    let project = sweep(q(2, 1), false);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(&project, &rack);
    player.editor_touch(player.song().control_id(0), true);
    rack.state(1)
        .edits
        .insert(2, vec![movement(0, Begin), movement(17, Value(0.75))]);
    for n in 0..20 {
        player.keep_up().unwrap();
        if n == 2 {
            assert_eq!(player.held_control(0), Some(0.75));
        }
        rack.state(1).is_dead = n == 2;
        piece(&mut stage, n);
    }
    assert!(player.editor_changes().lost);
    assert!(!player.editor_changes().lost);
    assert_eq!(player.held_control(0), None);
    let take = player.capture(q(1, 1)).unwrap();
    assert_eq!(take.value_at(0, q(300, 24_000)), Some(0.75));
    assert_eq!(take.value_at(0, q(3_000, 24_000)), Some(0.0625));
    assert!(rack.turned(1, 1).contains(&(2_720, 2_720.0 / 48_000.0)));
}

#[test]
fn nudge_moves_the_input_clock_and_a_loop_return_keeps_the_pass() {
    for (micros, input) in [(5_000, 33), (-5_000, 273)] {
        let mut project = sweep(q(1, 1), true);
        project.tracks[0].nudge_microseconds = micros;
        let rack = Rack::new(&[(1, 0)]);
        let (mut player, mut stage) = open(&project, &rack);
        for n in 0..6 {
            if n == 1 {
                let mut plugin = rack.state(1);
                assert_eq!(plugin.next, 256);
                let ticket = plugin.tickets + 1;
                plugin
                    .edits
                    .insert(ticket, vec![movement(0, Begin), movement(17, Value(0.75))]);
            }
            player.keep_up().unwrap();
            piece(&mut stage, n);
        }
        assert_eq!(player.held_control(0), Some(0.75));
        let take = player.capture(q(1, 1)).unwrap();
        let change = take
            .control(0)
            .iter()
            .find(|step| step.value.to_bits() == 0.75_f64.to_bits());
        assert_eq!(change.unwrap().at, q(input, 24_000));
    }
    let project = sweep(q(1, 1), true);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(&project, &rack);
    for n in 0..400 {
        if n == 376 {
            let mut plugin = rack.state(1);
            let ticket = plugin.tickets + 1;
            plugin
                .edits
                .insert(ticket, vec![movement(0, Begin), movement(11, Value(0.75))]);
        }
        player.keep_up().unwrap();
        stage.play(&mut [[0.0; 2]; 64]);
    }
    let take = player.capture(q(2, 1)).unwrap();
    let change = take
        .control(0)
        .iter()
        .find(|step| step.value.to_bits() == 0.75_f64.to_bits());
    assert_eq!(change.unwrap().at, q(24_075, 24_000));
}

#[test]
fn both_engines_keep_an_editor_turn_during_a_change_of_devices() {
    let project = sweep(q(2, 1), false);
    let mut later = project.clone();
    later.tracks[0].devices.push(crate::late(3_000));
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(&project, &rack);
    for _ in 0..30 {
        player.keep_up().unwrap();
        stage.play(&mut [[0.0; 2]; 256]);
    }
    {
        let mut plugin = rack.state(1);
        let ticket = plugin.tickets + 1;
        plugin.edits.insert(
            ticket,
            vec![
                movement(0, Begin),
                movement(13, Value(0.625)),
                movement(35, End),
            ],
        );
    }
    player.keep_up().unwrap();
    player.edit(later.song(RATE).unwrap()).unwrap();
    player.change(rig(&later, &rack)).unwrap();
    stage.play(&mut [[0.0; 2]; 64]);
    let reports = player.editor_changes();
    assert!(player.is_changing());
    assert_eq!(reports.taken.len(), 1);
    assert_eq!(player.held_control(0), Some(0.625));
    for _ in 0..150 {
        player.keep_up().unwrap();
        stage.play(&mut [[0.0; 2]; 256]);
    }
    assert!(!player.is_changing());
    assert_eq!(player.held_control(0), Some(0.625));
    let take = player.capture(q(2, 1)).unwrap();
    assert_eq!(take.value_at(0, q(7_693, 24_000)), Some(0.625));
    let after: Vec<_> = rack
        .turned(1, 1)
        .into_iter()
        .filter(|(at, _)| *at > 7_680)
        .collect();
    assert_eq!(after, []);
}
