//! The queue can take more than a single request to a plugin.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use engine::{Health, ScheduleError, What};
use headless::{Moment, Outside, Player, SessionError, Setup, Stage};
use model::NoteEvent;
use project::{Address, Control, Device, Format, Id, Project, Step, Track};
use timing::Quarters;

use crate::{Fake, LIVE, RATE, Rack};

/// The most lanes a plugin can have. Their first turns come later, so everything
/// the plugin is told in these blocks should be a note played by hand.
fn instrument() -> Project {
    let track = Track {
        id: Id::new(),
        devices: vec![Device::plugin(Format::Clap, "fake", "Fake", true)],
        ..Track::default()
    };
    let part = track.devices[0].id;
    let controls = (0_u32..128).map(|number| Control {
        id: Id::new(),
        name: format!("Control {number}"),
        turns: Address::new(part, number),
        steps: vec![Step::new(Quarters::whole(1), 0.5)],
        ..Control::default()
    });
    let project = Project {
        tracks: vec![track].into(),
        controls: controls.collect(),
        ..Project::default()
    };
    let mut project = Project::from_text(&project.to_text()).expect("a valid project");
    project.plug_in(&mut 1);
    project
}

fn start(project: &Project) -> (Player, Stage, Rack) {
    let fake = Arc::new(Fake {
        latency: 0,
        now: Mutex::default(),
    });
    let outside = Arc::new(Outside::new(Arc::clone(&fake) as _, 240_000));
    let rack = Rack(HashMap::from([(1, (fake, outside))]));
    let setup = Setup {
        warm_up: Some(480_000),
        ..LIVE
    };
    let song = project.song(RATE).expect("a valid song");
    let (player, stage) = Player::live(song, rack.rig(project), setup).expect("it fits");
    (player, stage, rack)
}

/// Five keys played 410 times would take 4,100 messages in one block. The last
/// four releases used to vanish, even though the presses were all accepted.
#[test]
fn every_accepted_key_reaches_the_plugin_and_comes_up() {
    play(1, 5);
}

/// Before the first handover, the same presses go in with the song instead.
/// A prefix of 3,200 messages would leave six of these seven keys down.
#[test]
fn keys_waiting_to_go_in_with_the_song_also_count() {
    play(0, 7);
}

fn when(sound: i64) -> Moment {
    Moment {
        sound,
        margin: 1_120,
    }
}

fn play(first: i64, keys: u8) {
    let (mut player, mut stage, rack) = start(&instrument());
    let mut block = [[0.0; 2]; 1_024];
    if first > 0 {
        player.keep_up().expect("on time");
        stage.play(&mut block);
        player.keep_up().expect("on time");
    }
    stage.play(&mut block);
    let mut expected = vec![];
    for batch in first..first + 2 {
        let mut refused = false;
        for chord in 0..410 {
            let sound = batch * 1_024 + chord * 2;
            let mut down = vec![];
            for key in 60..60 + keys {
                match player.press(0, NoteEvent::on(key), Some(when(sound))) {
                    Ok(()) => {
                        down.push(key);
                        expected.push(What::on(key));
                    }
                    Err(error) => {
                        assert_eq!(error, SessionError::Schedule(ScheduleError::Full));
                        refused = true;
                    }
                }
            }
            if chord == 0 {
                assert_eq!(
                    down.len(),
                    usize::from(keys),
                    "room again after the previous block"
                );
            }
            for key in down {
                player
                    .press(0, NoteEvent::off(key), Some(when(sound + 1)))
                    .expect("a release is always accepted");
                expected.push(What::off(key));
            }
        }
        player.keep_up().expect("on time");
        stage.play(&mut block);
        assert_eq!(player.health(), Health::default());
        assert_eq!(rack.state(1).keys, 0);
        let told: Vec<_> = rack.told(1).into_iter().map(|(_, what)| what).collect();
        assert_eq!(told.len(), expected.len());
        assert_eq!(told, expected);
        assert!(refused);
    }
    let take = player.take(Quarters::whole(1)).expect("a take");
    let notes = take
        .clips()
        .iter()
        .map(|clip| clip.notes().len())
        .sum::<usize>();
    assert_eq!(notes * 2, expected.len());
}

/// All 128 lanes turn on the grid. After a burst there is still room for every
/// key to go down and come up, whether by hand or together when the song stops.
#[test]
fn all_keys_can_come_up_with_every_lane_in_motion() {
    let mut project = instrument();
    for control in &mut project.controls {
        control.steps.insert(0, Step::line(Quarters::ZERO, 0.0));
    }
    for stop in [false, true] {
        let (mut player, mut stage, rack) = start(&project);
        let mut block = [[0.0; 2]; 1_024];
        for _ in 0..2 {
            player.keep_up().unwrap();
            stage.play(&mut block);
        }
        for tap in 0..190 {
            let sound = 1_024 + 2 * tap;
            player
                .press(0, NoteEvent::on(63), Some(when(sound)))
                .unwrap();
            player
                .press(0, NoteEvent::off(63), Some(when(sound + 1)))
                .unwrap();
        }
        for key in 0..128 {
            player
                .press(0, NoteEvent::on(key), Some(when(1_424)))
                .unwrap();
        }
        if !stop {
            for key in 0..128 {
                player
                    .press(0, NoteEvent::off(key), Some(when(1_425)))
                    .unwrap();
            }
        }
        player.keep_up().unwrap();
        stage.play(&mut block);
        if stop {
            assert_eq!(rack.state(1).keys, u128::MAX);
            assert!(!player.stop());
            player.keep_up().unwrap();
            stage.play(&mut block);
        }
        let mut turns = 0;
        let mut notes = 0;
        for (at, what) in rack.told(1) {
            match what {
                What::Set { .. } => turns += usize::from((2_048..3_072).contains(&at)),
                What::NoteOn { .. } | What::NoteOff { .. } => notes += 1,
            }
        }
        assert_eq!(turns, 128 * 16);
        assert_eq!(notes, 2 * (190 + 128));
        assert_eq!(rack.state(1).keys, 0);
        assert_eq!(player.health(), Health::default());
    }
}

/// The song can fill its entire 3,200 places without the two hand events.
/// The press comes before the last turn and its release after it.
#[test]
fn a_key_waiting_for_handover_keeps_its_room_even_when_the_song_is_full() {
    at_capacity(false);
}

#[test]
fn a_song_that_is_too_dense_still_lets_go_of_accepted_keys() {
    at_capacity(true);
}

fn at_capacity(over: bool) {
    let mut project = instrument();
    for control in &mut project.controls {
        control.steps = (0..25_u8)
            .map(|index| {
                let frame = 1_120 + 30 * i64::from(index);
                Step::new(crate::q(frame, 24_000), f64::from(index + 1) / 25.0)
            })
            .collect();
    }
    if over {
        // One point too many, between the key going down and coming up.
        let extra = Step::new(crate::q(1_880, 24_000), 0.3);
        project.controls[0].steps.push(extra);
    }
    let (mut player, mut stage, rack) = start(&project);
    let mut block = [[0.0; 2]; 1_024];
    stage.play(&mut block);
    player
        .press(0, NoteEvent::on(60), Some(when(680)))
        .expect("the key is accepted");
    player
        .press(0, NoteEvent::off(60), Some(when(819)))
        .expect("the key is accepted");
    let expected = if over {
        Err(SessionError::Schedule(ScheduleError::Full))
    } else {
        Ok(())
    };
    assert_eq!(player.keep_up(), expected);
    stage.play(&mut block);
    let told = rack.told(1);
    assert_eq!(told.len(), 3_202);
    let notes: Vec<_> = told
        .into_iter()
        .filter(|(_, what)| !matches!(what, What::Set { .. }))
        .collect();
    assert_eq!(notes, [(1_800, What::on(60)), (1_939, What::off(60))]);
    assert_eq!(rack.state(1).keys, 0);
    assert_eq!(player.health(), Health::default());
}

/// After 471 blocks the new device starts its ten-second warmup at frame
/// 2,304. The keys went down at 2,144 and the song fills its first block.
#[test]
fn a_new_plugin_picks_up_every_held_key_even_with_a_full_song() {
    let mut project = instrument();
    for control in &mut project.controls {
        control.steps = (0..25_u8)
            .map(|index| {
                let frame = 2_304 + 30 * i64::from(index);
                Step::new(crate::q(frame, 24_000), f64::from(index + 1) / 25.0)
            })
            .collect();
    }
    let (mut player, mut stage, rack) = start(&project);
    let mut block = [[0.0; 2]; 1_024];
    for n in 0..471 {
        player.keep_up().unwrap();
        if n == 2 {
            for key in 0..128 {
                player
                    .press(0, NoteEvent::on(key), Some(when(1_024)))
                    .unwrap();
            }
        }
        stage.play(&mut block);
    }
    assert_eq!(rack.state(1).keys, u128::MAX);
    let fake = Arc::new(Fake {
        latency: 0,
        now: Mutex::default(),
    });
    let outside = Arc::new(Outside::new(Arc::clone(&fake) as _, 240_000));
    let other = Rack(HashMap::from([(1, (fake, outside))]));
    player.change(other.rig(&project)).unwrap();
    for _ in 0..1_024 {
        player.keep_up().unwrap();
        assert_eq!(player.refused(), None);
        stage.play(&mut block);
        if !player.is_changing() {
            break;
        }
    }
    assert!(!player.is_changing());
    assert_eq!(other.state(1).keys, u128::MAX);
    for key in 0..128 {
        player.press(0, NoteEvent::off(key), None).unwrap();
    }
    player.keep_up().unwrap();
    stage.play(&mut block);
    assert_eq!(other.state(1).keys, 0);
    assert_eq!(player.health(), Health::default());
}
