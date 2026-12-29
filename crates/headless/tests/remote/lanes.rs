//! Settings that a song turns on a device that works somewhere else.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use engine::What;
use headless::{Find, Player, Session, Setup, build_with};
use project::{Address, Control, Device, Id, Project, Step};
use serde_json::json;

use crate::{LIVE, RATE, Rack, device, effect, late, live, play, project, q, sizes, synth};

/// The same control in every version of a song, by what it turns.
fn id_of(place: (usize, u32)) -> Id {
    static IDS: LazyLock<Mutex<HashMap<(usize, u32), Id>>> = LazyLock::new(Mutex::default);
    let mut ids = IDS.lock().expect("nobody panics");
    *ids.entry(place).or_default()
}

/// A setting of the plugin on a track, by the plugin's own number for it.
fn turns(on: &Project, track: usize, device: usize, setting: u32, steps: Vec<Step>) -> Control {
    let part = on.tracks[track].devices[device].id;
    Control {
        id: id_of((track, setting)),
        turns: Address::new(part, setting),
        steps,
        ..Control::default()
    }
}

/// Where a line is, worked out from what a line is.
fn line_at(frame: u64, (from, to): (f64, f64), (low, high): (f64, f64)) -> f64 {
    let frame = f64::from(u32::try_from(frame).expect("a short song"));
    low + (high - low) * (frame - from) / (to - from)
}

/// A beat at 174 to the minute.
const BEAT: f64 = 48_000.0 * 60.0 / 174.0;

/// A line is followed every 64 frames of the song, and a jump is on its own
/// frame. What is in front of the plugin has its sound late, so it is told as much
/// later.
#[test]
fn a_plugin_is_told_where_its_lanes_are_on_the_frame_that_it_hears() {
    let steps = || {
        vec![
            Step::line(q(1, 1), 0.25),
            Step::new(q(4, 1), 4.0),
            Step::new(q(4, 1), -3.0),
            Step::new(q(5, 1), 7.0),
        ]
    };
    for before in [0, 700] {
        let bass = device("bass", &json!({}));
        let mut project = project(vec![synth(1)], vec![bass, late(before), effect(2)]);
        project.controls = vec![
            turns(&project, 1, 2, 9, steps()),
            turns(&project, 0, 0, u32::MAX, vec![Step::new(q(1, 1), 0.5)]),
        ];
        let rack = Rack::new(&[(1, 30), (2, 100)]);
        let song = project.song(RATE).unwrap();
        let mut session = Session::new(song, rack.rig(&project), Setup::default()).unwrap();
        for _ in 0..100 {
            session.render(1_000).unwrap();
        }
        let [first, jump, last] = [16_552, 66_207, 82_759];
        let line = (0..).map(|n| n * 64).skip_while(|at| *at <= first);
        let line = line.take_while(|at| *at < jump);
        let ends = (BEAT, 4.0 * BEAT);
        let mut expected = vec![(first, 0.25)];
        expected.extend(line.map(|at| (at, line_at(at, ends, (0.25, 4.0)))));
        expected.extend([(jump, -3.0), (last, 7.0)]);
        let turned = rack.turned(2, 9);
        assert_eq!(turned.len(), expected.len());
        for ((at, value), (frame, wanted)) in turned.iter().zip(&expected) {
            assert_eq!(*at, frame + u64::from(before));
            assert!(
                (value - wanted).abs() < 1e-9,
                "{value}, not {wanted}, at {at}"
            );
        }
        // The synth needs only its own 30 frames out of the total.
        let starts = u64::from(before) + 100 - 30;
        assert_eq!(rack.turned(1, u32::MAX), [(first + starts, 0.5)]);
        assert_eq!(rack.turned(2, u32::MAX), [], "that is another plugin");
    }
}

/// Whichever engine asks it, the plugin is told the same on the same frames.
#[test]
fn a_plugin_is_told_everything_once_while_devices_change() {
    let project = |first: Vec<Device>, second: Vec<Device>| {
        let mut project = project([vec![synth(1)], first].concat(), second);
        let wave = (0..60).map(|n| Step::line(q(n, 5), f64::from(u8::try_from(n % 7).unwrap())));
        project.controls = vec![
            turns(&project, 0, 0, 3, wave.collect()),
            turns(
                &project,
                1,
                1,
                4,
                vec![Step::new(q(1, 3), 1.0), Step::new(q(13, 2), 2.0)],
            ),
        ];
        project
    };
    let bass = || device("bass", &json!({}));
    let plain = project(vec![], vec![bass(), effect(2)]);
    let steps = [
        project(vec![], vec![bass(), effect(2), late(3_000)]),
        project(vec![late(5_000)], vec![bass(), effect(2)]),
        project(vec![late(100)], vec![bass(), effect(2), late(1_500)]),
        plain.clone(),
    ];
    let told = |rack: &Rack, number, setting| {
        let mut told = rack.turned(number, setting);
        told.retain(|&(at, _)| at < 110_000);
        told
    };
    let plugins = [(1, 100), (2, 64)];
    let rack = Rack::new(&plugins);
    let mut session = Session::new(
        plain.song(RATE).unwrap(),
        rack.rig(&plain),
        Setup::default(),
    );
    for _ in 0..120 {
        session.as_mut().unwrap().render(1_000).unwrap();
    }
    let expected = [(1, 3), (2, 4)].map(|(number, setting)| told(&rack, number, setting));
    assert!(expected[0].len() > 1_000 && expected[1].len() == 2);
    for seed in 0..4 {
        let rack = Rack::new(&plugins);
        let (mut player, mut stage) = live(&plain, &rack);
        let changes = (1..).zip(&steps);
        let changes = changes.map(|(n, project)| (n * 20_000, rack.rig(project)));
        let live = (&mut player, &mut stage);
        play(live, changes.collect(), sizes(seed), 120_000);
        let heard = [(1, 3), (2, 4)].map(|(number, setting)| told(&rack, number, setting));
        assert_eq!(heard, expected, "seed {seed}");
    }
}

/// The song is edited while a new set of devices catches up. The one that plays
/// may be too far along to say it, and the new one says it to nobody.
#[test]
fn a_plugin_ends_up_where_its_lane_is_whenever_that_changes() {
    let project = |after: u32, value: f64| {
        let mut project = project(vec![synth(1), late(after)], vec![]);
        project.controls = vec![turns(&project, 0, 0, 5, vec![Step::new(q(0, 1), value)])];
        project
    };
    for later in 0..60 {
        let rack = Rack::new(&[(1, 100)]);
        let (mut player, mut stage) = live(&project(0, 0.25), &rack);
        let mut go_on = |player: &mut Player, callbacks: usize| {
            for _ in 0..callbacks {
                player.keep_up().unwrap();
                stage.play(&mut [[0.0; 2]; 256]);
            }
        };
        go_on(&mut player, 40);
        player.change(rack.rig(&project(3_000, 0.25))).unwrap();
        go_on(&mut player, later);
        player
            .edit(project(3_000, 0.75).song(RATE).unwrap())
            .unwrap();
        go_on(&mut player, 200);
        assert!(!player.is_changing());
        let values: Vec<_> = rack.turned(1, 5).iter().map(|&(_, value)| value).collect();
        assert_eq!(values, [0.25, 0.75], "{later} callbacks later");
    }
}

/// Every setting that a song can turn on one plugin moves at the same time, while
/// it plays notes. On one frame the settings come first, so that a note sounds the
/// way it is meant to.
#[test]
fn a_hundred_lanes_of_one_plugin_move_at_once_and_come_before_its_notes() {
    const LANES: u32 = 128;
    let mut project = project(vec![synth(1)], vec![]);
    let lane = |setting| {
        let high = f64::from(setting);
        let steps = vec![
            Step::new(q(0, 1), high),
            Step::line(q(3, 4), high + 0.5),
            Step::new(q(6, 1), -high),
        ];
        turns(&project, 0, 0, setting, steps)
    };
    project.controls = (0..LANES).map(lane).collect();
    let rack = Rack::new(&[(1, 10)]);
    let (mut player, mut stage) = live(&project, &rack);
    play((&mut player, &mut stage), vec![], || 1_024, 110_000);
    let told = rack.told(1);
    // Notes of the first clip are on the first beat and on the lines' first step.
    for (at, key) in [(0, 36), (12_414, 40)] {
        let on_it: Vec<_> = told.iter().filter(|(frame, _)| *frame == at).collect();
        assert_eq!(on_it.len(), LANES as usize + 1);
        assert_eq!(on_it[LANES as usize].1, What::on(key));
    }
    for setting in 0..LANES {
        let turned = rack.turned(1, setting);
        let high = f64::from(setting);
        assert_eq!(turned.len(), 2 + 99_310 / 64 - 12_414 / 64 + 1);
        assert_eq!(turned.last(), Some(&(99_311, -high)));
        assert!(turned.is_sorted_by(|one, next| one.0 < next.0));
    }
}

/// Two lanes would pull one setting back and forth, and there is only so much
/// room to remember where each of them is.
#[test]
fn a_device_has_one_control_for_each_setting_and_not_too_many() {
    let refused = |settings: Vec<(usize, u32)>| {
        let mut project = project(vec![synth(1)], vec![effect(2)]);
        let settings = settings.into_iter();
        let one = |(track, setting)| turns(&project, track, 0, setting, vec![]);
        project.controls = settings.map(one).collect();
        let nothing: &Find<'_> = &|_, _| None;
        let refused = build_with(&project, RATE, nothing).err();
        refused.map(|refused| (refused.track, refused.device, refused.reason))
    };
    let many = |track| move |setting| (track, setting);
    let twice = "two controls turn the same setting";
    let most = "too many controls turn it";
    let both = (0..128).map(many(0)).chain((0..128).map(many(1)));
    assert_eq!(refused(both.collect()), None);
    assert_eq!(refused(vec![(0, 7), (1, 7)]), None);
    let last = vec![(0, 7), (1, 7), (1, 8), (1, 7)];
    assert_eq!(refused(last), Some((1, 0, twice)));
    let last = (0..129).map(many(1));
    assert_eq!(refused(last.collect()), Some((1, 0, most)));
    // The same for a device of ours.
    let own = |count| {
        let mut project = project(vec![], vec![device("drive", &json!({}))]);
        let control = Control {
            turns: Address::new(project.tracks[1].devices[0].id, ""),
            ..Control::default()
        };
        project.controls = vec![control; count];
        let built = build_with(&project, RATE, &|_, _| None);
        built.err().map(|refused| refused.reason)
    };
    assert_eq!([own(1), own(2)], [None, Some(twice)]);
}

/// The one that was there is told what it always would have been, and the new one is
/// put where its lane is as soon as the new devices are heard.
#[test]
fn a_lane_is_added_and_deleted_while_the_song_plays() {
    let wave = |lift: u8| {
        let up = move |n| Step::line(q(i64::from(n), 5), f64::from(n % 7 + lift));
        (0..60_u8).map(up).collect::<Vec<_>>()
    };
    let mut plain = project(vec![synth(1)], vec![device("bass", &json!({}))]);
    plain.controls = vec![turns(&plain, 0, 0, 3, wave(0))];
    let mut both = plain.clone();
    // It goes in front of the other, which has another place now.
    both.controls.insert(0, turns(&plain, 0, 0, 8, wave(20)));
    let mut other = both.clone();
    other.controls.remove(1);

    let plugins = [(1, 100)];
    let rack = Rack::new(&plugins);
    let mut session =
        Session::new(both.song(RATE).unwrap(), rack.rig(&both), Setup::default()).unwrap();
    for _ in 0..200 {
        session.render(1_000).unwrap();
    }
    let [first, second] = [3, 8].map(|setting| rack.turned(1, setting));

    for callback in [64, 480, 1_024] {
        let rack = Rack::new(&plugins);
        let (mut player, mut stage) = live(&plain, &rack);
        let mut go_on = |player: &mut Player, frames: usize| {
            for _ in 0..frames / callback {
                for _ in 0..50 {
                    player.keep_up().unwrap();
                }
                stage.play(&mut vec![[0.0; 2]; callback]);
            }
        };
        go_on(&mut player, 30_000);
        for next in [&both, &other] {
            player.edit(next.song(RATE).unwrap()).unwrap();
            player.change(rack.rig(next)).unwrap();
            go_on(&mut player, 40_000);
            assert!(!player.is_changing() && player.refused().is_none());
        }
        let [heard, new] = [3, 8].map(|setting| rack.turned(1, setting));
        // The one that was deleted is left where it was.
        assert_eq!(heard, first[..heard.len()]);
        let stopped = heard.last().unwrap().0;
        assert!((70_000..80_000).contains(&stopped), "{stopped}");
        let begins = new[0].0;
        assert!((30_000..40_000).contains(&begins), "{begins}");
        let before = second.iter().rfind(|(at, _)| *at <= begins).unwrap();
        assert_eq!(new[0].1, before.1, "where its lane is");
        let rest: Vec<_> = second
            .iter()
            .filter(|(at, _)| *at > begins)
            .copied()
            .collect();
        assert_eq!(new[1..], rest[..new.len() - 1]);
        assert!(new.last().unwrap().0 > 100_000);
    }
}

/// Whoever plays a key while the song is stopped hears the lanes as they are written
/// where it would start.
#[test]
fn a_lane_that_is_edited_at_rest_is_heard_at_once() {
    let project = |first: f64, last: f64| {
        let mut project = project(vec![synth(1)], vec![]);
        let steps = vec![Step::new(q(0, 1), first), Step::new(q(8, 1), last)];
        project.controls = vec![
            turns(&project, 0, 0, 5, steps),
            turns(&project, 0, 0, 6, vec![Step::new(q(0, 1), 9.0)]),
        ];
        project
    };
    for (from, begins, edited) in [(q(0, 1), 0.25, 0.75), (q(9, 1), 0.5, 0.6)] {
        let rack = Rack::new(&[(1, 100)]);
        let song = |first, last| project(first, last).song(RATE).unwrap();
        let setup = Setup { from, ..LIVE };
        let rig = rack.rig(&project(0.25, 0.5));
        let (mut player, mut stage) = Player::at_rest(&song(0.25, 0.5), rig, setup).unwrap();
        let mut go_on = |player: &mut Player| {
            for _ in 0..20 {
                player.keep_up().unwrap();
                stage.play(&mut [[0.0; 2]; 480]);
            }
        };
        let values = |rack: &Rack, setting| -> Vec<f64> {
            let turned = rack.turned(1, setting).into_iter();
            turned.map(|(_, value)| value).collect()
        };
        go_on(&mut player);
        assert_eq!(values(&rack, 5), [begins]);
        // Only what is written there makes a difference.
        player.edit(song(0.75, 0.6)).unwrap();
        go_on(&mut player);
        assert_eq!(values(&rack, 5), [begins, edited]);
        player.edit(song(0.75, 0.6)).unwrap();
        go_on(&mut player);
        assert_eq!(values(&rack, 5), [begins, edited]);
        assert_eq!(values(&rack, 6), [9.0]);
    }
}
