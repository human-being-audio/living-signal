//! The value arriving at a jump belongs to the preceding line.

use std::sync::Arc;

use headless::{Player, Quantize, Setup, Stage, build_with};
use project::{Address, Control, Device, Format, Project, Region, Step};
use timing::Quarters;

use crate::{LIVE, RATE, Rack, project, q};

pub(super) fn sweep(end: Quarters, looping: bool) -> Project {
    let instrument = Device::plugin(Format::Clap, "test.Sweep", "Sweep", true);
    let turns = Address::new(instrument.id, 1);
    let mut project = project(vec![instrument], vec![]);
    project.speed = q(120, 1);
    project.region = Region {
        at: Quarters::ZERO,
        length: end,
        on: looping,
    };
    project.controls = vec![Control {
        turns,
        steps: vec![
            Step::line(q(0, 1), 0.0),
            Step::new(end, 1.0),
            Step::new(end, 0.0),
        ],
        ..Control::default()
    }];
    project
}

pub(super) fn rig(project: &Project, rack: &Rack) -> headless::Rig {
    let find = |track, device| ((track, device) == (0, 0)).then(|| Arc::clone(&rack.0[&1].1));
    build_with(project, RATE, &find)
        .expect("one remote instrument")
        .rig
}

pub(super) fn open(project: &Project, rack: &Rack) -> (Player, Stage) {
    let rig = rig(project, rack);
    let setup = Setup {
        looping: project.looping(),
        warm_up: Some(10 * RATE),
        ..LIVE
    };
    Player::live(project.song(RATE).expect("a valid song"), rig, setup).expect("it fits")
}

/// At 120 BPM, the 375th point of the 64-frame grid is exactly one quarter in.
fn first_quarter(rack: &Rack) -> (u64, f64) {
    rack.turned(1, 1)
        .into_iter()
        .rfind(|(at, _)| *at <= 24_000)
        .expect("a setting")
}

fn hear(project: &Project) -> (u64, f64) {
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(project, &rack);
    for _ in 0..200 {
        player.keep_up().expect("on time");
        stage.play(&mut [[0.0; 2]; 256]);
    }
    assert_eq!(player.health(), engine::Health::default());
    first_quarter(&rack)
}

#[test]
fn a_jump_on_the_end_of_a_loop_cannot_change_the_line_the_plugin_hears() {
    for looping in [false, true] {
        assert_eq!(hear(&sweep(q(2, 1), looping)), (24_000, 0.5));
    }
}

#[test]
fn a_turn_on_a_jump_preserves_the_plugins_earlier_values_after_capture_and_reopen() {
    let project = sweep(q(5, 2), false);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(&project, &rack);
    for block in 0..320 {
        player.keep_up().unwrap();
        if block == 225 {
            // 225 callbacks plus the desktop lead of 2,400 frames is 60,000.
            let launch = player.turn(0, 0.75, Quantize::Off).unwrap();
            assert_eq!(launch.position, q(5, 2));
        }
        stage.play(&mut [[0.0; 2]; 256]);
    }
    assert_eq!(player.health(), engine::Health::default());
    assert_eq!(first_quarter(&rack), (24_000, 0.4));
    let turns = rack.turned(1, 1);
    let on_jump: Vec<_> = turns
        .iter()
        .copied()
        .filter(|&(at, _)| at == 60_000)
        .collect();
    assert_eq!(on_jump, [(60_000, 0.75)]);
    let saved = project.with_take(&player.take(q(3, 1)).unwrap()).to_text();
    let reopened = Project::from_text(&saved).unwrap();
    assert_eq!(hear(&reopened), (24_000, 0.4));
}

fn hear_late_line(project: &Project, size: usize) -> Player {
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = open(project, &rack);
    let mut block = vec![[0.0; 2]; size];
    for _ in 0..90_000_usize.div_ceil(size) {
        player.keep_up().expect("on time");
        stage.play(&mut block);
    }
    assert_eq!(player.health(), engine::Health::default());
    assert_eq!(rack.turned(1, 1), [(47_954, 0.0)], "block {size}");
    player
}

#[test]
fn the_plugin_gets_no_reset_when_only_it_knows_the_start_of_the_loop() {
    let mut project = sweep(q(2, 1), true);
    // The last 1/512 of a quarter lasts 46.875 frames. The first point
    // falls after the last tick at 47,936. The jump at 48,000 is outside.
    project.controls[0].steps[0] = Step::line(q(1023, 512), 0.0);
    assert_eq!(
        project.song(RATE).unwrap().value_at(0, Quarters::ZERO),
        None
    );
    for size in [64, 256, 1024] {
        let player = hear_late_line(&project, size);
        let written = player.capture(q(15, 4)).unwrap();
        let saved = project
            .try_with_recorded(&written, &std::collections::HashMap::new())
            .unwrap();
        assert!(!saved.region.on);
        let reopened = Project::from_text(&saved.to_text()).unwrap();
        hear_late_line(&reopened, size);
    }
}

#[test]
fn moving_part_of_a_ramp_reaches_the_plugin_in_playback_capture_and_export() {
    let mut original = sweep(q(4, 1), false);
    let p = &mut original.tracks[0].placements[0];
    p.at = q(1, 1);
    p.length = q(3, 2);
    let edit = project::Edit::Place {
        remove: vec![(0, *p)],
        add: vec![(0, project::Placement { at: q(5, 1), ..*p })],
    };
    original.apply(&original.follow(edit).unwrap());
    let saved = Project::from_text(&original.to_text()).unwrap();
    let check = |rack: &Rack| {
        let events = rack.turned(1, 1);
        // 24,000 frames per quarter. Beat 6.5 falls halfway between ticks.
        for expected in [
            (24_000, 0.25),
            (60_000, 0.625),
            (120_000, 0.25),
            (144_000, 0.5),
            (156_000, 0.0),
        ] {
            let actual = events.iter().copied().rfind(|e| e.0 <= expected.0);
            assert_eq!(actual, Some(expected));
        }
        assert!(!events.iter().any(|e| e.0 > 24_000 && e.0 < 60_000));
        assert!(!events.iter().any(|e| e.0 == 156_000 && e.1 != 0.0));
    };
    for size in [32, 128, 256, 1024] {
        let rack = Rack::new(&[(1, 0)]);
        let (mut player, mut stage) = open(&saved, &rack);
        let mut buffer = vec![[0.0; 2]; size];
        for _ in (0..172_800).step_by(size) {
            player.keep_up().unwrap();
            stage.play(&mut buffer);
        }
        assert_eq!(player.health(), engine::Health::default());
        check(&rack);

        let take = player.capture(q(7, 1)).unwrap();
        let project = saved
            .try_with_recorded(&take, &std::collections::HashMap::new())
            .unwrap();
        let project = Project::from_text(&project.to_text()).unwrap();
        let rack = Rack::new(&[(1, 0)]);
        let rig = rig(&project, &rack);
        let rendered = headless::export(&project.song(RATE).unwrap(), rig, q(7, 1)).unwrap();
        assert!(rendered.mix.len() >= 168_000);
        check(&rack);
    }
}
