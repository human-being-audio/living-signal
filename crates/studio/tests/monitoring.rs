//! An input fed by hand. Only the feedback tests put it near a speaker.
#![cfg(not(target_family = "wasm"))]

use headless::Frame;
use project::{Chain, Device, Edit, Project, Track};
use studio::{Command, Rehearsal, Studio};

const BLOCK: usize = 480;
const INPUT: Frame = [0.125, -0.0625];
const NONE: Frame = [0.0; 2];

fn wait(frames: u32) -> Device {
    let settings = [("frames".into(), frames.into())].into_iter().collect();
    Device::new("lookahead", settings)
}

fn tracks(first: Vec<Device>, second: Vec<Device>) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    let tracks = [first, second].map(|devices| Track {
        devices,
        ..Track::default()
    });
    let song = Project {
        tracks: tracks.to_vec().into(),
        ..Project::default()
    };
    let mut studio = Studio::new(song, Box::new(room.clone()));
    studio.look();
    room.wait(BLOCK * 3);
    studio.look();
    drop(room.heard());
    (studio, room)
}

fn listen(studio: &mut Studio, track: usize, index: usize) {
    let choice = Some(studio.choices()[index].clone());
    studio.act(Command::Listen { track, choice });
}

fn monitor(studio: &mut Studio, track: usize, on: bool) {
    studio.act(Command::Monitor { track, on });
}

fn feed(studio: &mut Studio, room: &Rehearsal, audio: &[Frame]) -> Vec<Frame> {
    for block in audio.as_chunks::<BLOCK>().0 {
        room.feed(block);
        studio.look();
    }
    room.heard()
}

fn wait_for_monitor(studio: &mut Studio, room: &Rehearsal) {
    // A busy control thread can yield while the new rig is warming.
    // Establish both clocks in silence before timing the input.
    for _ in 0..20 {
        if studio.monitor_delay(0).is_some() {
            break;
        }
        let silent = feed(studio, room, &[NONE; BLOCK]);
        assert_eq!(silent, [NONE; BLOCK]);
        assert_eq!(studio.problem(), None);
    }
    assert!(studio.monitor_delay(0).is_some(), "monitor never ready");
}

fn steady(studio: &mut Studio, room: &Rehearsal, wanted: Frame) {
    let heard = feed(studio, room, &vec![INPUT; BLOCK * 20]);
    assert_eq!(studio.problem(), None);
    assert!(
        heard.ends_with(&[wanted; BLOCK]),
        "wanted {wanted:?}, heard {:?}",
        heard.last()
    );
}

#[test]
fn off_until_asked_and_heard_at_rest_on_two_tracks_through_one_input() {
    let (mut studio, room) = tracks(vec![], vec![]);
    let original = studio.project().clone();
    monitor(&mut studio, 0, true);
    assert!(!studio.is_monitoring(0));
    listen(&mut studio, 0, 2);
    listen(&mut studio, 1, 1);
    assert_eq!(room.open_inputs(), 1);
    steady(&mut studio, &room, NONE);
    monitor(&mut studio, 0, true);
    steady(&mut studio, &room, INPUT);
    monitor(&mut studio, 1, true);
    steady(&mut studio, &room, [0.0625, -0.125]);
    monitor(&mut studio, 0, false);
    steady(&mut studio, &room, [-0.0625; 2]);
    listen(&mut studio, 1, 0);
    assert!(!studio.is_monitoring(1));
    steady(&mut studio, &room, NONE);
    assert_eq!(studio.project(), &original);
    assert!(!studio.can_capture());
}

#[test]
fn only_devices_on_the_inputs_way_count_while_stopped_playing_and_after_a_stop() {
    for own in [0, 1200] {
        let (mut studio, room) = tracks(
            vec![Device::new("kick", project::Settings::new()), wait(own)],
            vec![wait(6192)],
        );
        listen(&mut studio, 0, 2);
        monitor(&mut studio, 0, true);
        wait_for_monitor(&mut studio, &room);
        for command in [None, Some(Command::Play), Some(Command::Stop)] {
            if let Some(command) = command {
                studio.act(command);
            }
            steady(&mut studio, &room, INPUT);
            let mut source = vec![NONE; BLOCK * 20];
            for (i, frame) in (0_u16..).zip(&mut source) {
                let x = f32::from(1 + i % 137) / 1024.0;
                *frame = [x, -x];
            }
            let heard = feed(&mut studio, &room, &source);
            let (ms, device) = studio.monitor_delay(0).expect("the measured delay");
            let expected = 512 + own;
            assert!((ms * 48.0 - f64::from(expected)).abs() < 0.51, "{ms} ms");
            assert_eq!(device.as_deref(), (own > 0).then_some("Lookahead"));
            let count = heard.len() - expected as usize;
            let wrong = heard[expected as usize..]
                .iter()
                .zip(&source[..count])
                .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits));
            assert_eq!(wrong, None, "{own} frames in the chain");
        }
    }
}

#[test]
fn losing_an_input_switches_it_off_and_undo_restores_the_track_by_id() {
    let (mut studio, room) = tracks(vec![], vec![]);
    listen(&mut studio, 0, 2);
    monitor(&mut studio, 0, true);
    steady(&mut studio, &room, INPUT);
    studio.act(Command::Edit(Edit::RemoveTrack(0)));
    steady(&mut studio, &room, NONE);
    assert!(!studio.is_monitoring(0));
    assert_eq!(room.open_inputs(), 0);
    studio.act(Command::Undo);
    steady(&mut studio, &room, INPUT);
    room.unplug("Disconnected");
    let heard = feed(&mut studio, &room, &vec![INPUT; BLOCK * 10]);
    assert!(heard.ends_with(&[NONE; BLOCK]));
    assert!(!studio.is_monitoring(0));
    assert!(studio.problem().unwrap().contains("Disconnected"));
}

#[test]
fn adding_a_long_wait_elsewhere_does_not_interrupt_a_live_input() {
    let (mut studio, room) = tracks(vec![], vec![]);
    listen(&mut studio, 0, 2);
    monitor(&mut studio, 0, true);
    studio.act(Command::Play);
    steady(&mut studio, &room, INPUT);
    let change = Chain::Add {
        at: 0,
        device: wait(6192),
        control: None,
    };
    for command in [
        Command::Edit(Edit::Chain { track: 1, change }),
        Command::Undo,
    ] {
        studio.act(command);
        let heard = feed(&mut studio, &room, &vec![INPUT; BLOCK * 80]);
        assert_eq!(studio.problem(), None);
        let wrong = heard.iter().position(|&frame| frame != INPUT);
        assert_eq!(wrong, None);
    }
}

#[test]
fn a_sustained_tone_recovers_but_a_howl_stays_off() {
    for feedback in [false, true] {
        let (mut studio, room) = tracks(vec![], vec![]);
        listen(&mut studio, 0, 2);
        monitor(&mut studio, 0, true);
        feed(&mut studio, &room, &vec![NONE; BLOCK * 20]);
        // A period divides both the callback and the round trip.
        let tone = [0.0, 0.5, 0.7, 0.5, 0.0, -0.5, -0.7, -0.5]
            .map(|x| [x; 2])
            .repeat(BLOCK / 8);
        let mut levels = vec![];
        for i in 0..100 {
            let heard = if feedback && i >= 5 {
                room.wait(BLOCK);
                studio.look();
                room.heard()
            } else {
                feed(&mut studio, &room, &tone)
            };
            levels.push(heard.iter().fold(0.0_f32, |a, f| a.max(f[0].abs())));
        }
        assert!(levels[10] > 0.6);
        assert!(levels[15..50].contains(&0.0), "the probe never happened");
        assert_eq!(studio.is_monitoring(0), !feedback);
        assert!(studio.listens_to(0).is_some());
        if feedback {
            assert!(levels.ends_with(&[0.0; 40]));
            assert!(studio.problem().unwrap().contains("feedback"));
        } else {
            assert!(levels[45..].iter().all(|l| *l > 0.6));
            assert_eq!(studio.problem(), None);
        }
    }
}

#[test]
fn reading_one_meter_does_not_empty_another_tracks_meter() {
    let (mut studio, room) = tracks(vec![], vec![]);
    for track in 0..2 {
        listen(&mut studio, track, 2);
        monitor(&mut studio, track, true);
    }
    feed(&mut studio, &room, &[INPUT; BLOCK]);
    for track in [1, 0] {
        assert_eq!(studio.take_input_level(track), Some([0.125, 0.0625]));
        assert_eq!(studio.take_input_level(track), Some(NONE));
    }
}

mod common;

#[test]
fn a_clip_on_the_monitored_track_plays_on_without_a_single_sample_changing() {
    let play = |on| {
        let room = Rehearsal::default();
        let mut song = common::jam();
        song.tracks[1].placements.clear();
        let mut studio = Studio::new(song, Box::new(room.clone()));
        studio.look();
        listen(&mut studio, 0, 2);
        monitor(&mut studio, 0, on);
        feed(&mut studio, &room, &vec![INPUT; BLOCK * 20]);
        studio.act(Command::Play);
        let music = feed(&mut studio, &room, &vec![INPUT; BLOCK * 90]);
        assert_eq!(studio.problem(), None);
        music
    };
    let (dry, both) = (play(false), play(true));
    let dry = &dry[8000..];
    assert!(dry.iter().any(|frame| frame[0].abs() > 0.1));
    let different = dry.iter().zip(&both[8000..]).position(|(frame, heard)| {
        let sum = [frame[0] + INPUT[0], frame[1] + INPUT[1]];
        sum.map(f32::to_bits) != heard.map(f32::to_bits)
    });
    assert_eq!(different, None);
}

#[test]
fn a_chain_that_cannot_play_does_not_claim_to_be_monitoring() {
    let (mut studio, room) = tracks(vec![wait(48_000), wait(1)], vec![]);
    listen(&mut studio, 0, 2);
    monitor(&mut studio, 0, true);
    feed(&mut studio, &room, &[INPUT; BLOCK]);
    assert!(!studio.is_monitoring(0));
    assert!(studio.problem().is_some());
    assert!(studio.listens_to(0).is_some());
}

#[test]
fn a_duckers_key_names_the_delay_heard_in_the_song_and_the_monitor() {
    let mut key = wait(2_400);
    key.settings.insert("name".into(), "Key".into());
    let by = [("by".into(), 0.into())].into_iter().collect();
    let (mut studio, room) = tracks(
        vec![key],
        vec![wait(1_800), Device::new("ducker", by), wait(1_200)],
    );
    listen(&mut studio, 0, 2);
    monitor(&mut studio, 0, true);
    wait_for_monitor(&mut studio, &room);
    // 480 frames in the room, 32 in the reader, 2400 on the key and
    // 1200 after the ducker. The 1800 frames before it are on another path.
    let held = feed(&mut studio, &room, &vec![INPUT; BLOCK * 20]);
    assert_eq!(studio.problem(), None);
    assert_eq!(held.len(), BLOCK * 20);
    for (at, &frame) in held.iter().enumerate() {
        let wanted = if at < 4_112 { NONE } else { INPUT };
        assert_eq!(frame.map(f32::to_bits), wanted.map(f32::to_bits), "at {at}");
    }
    drop(feed(&mut studio, &room, &vec![NONE; BLOCK * 12]));
    let mut pulse = vec![NONE; BLOCK * 12];
    pulse[0] = INPUT;
    let heard = feed(&mut studio, &room, &pulse);
    let mut expected = vec![NONE; BLOCK * 12];
    expected[4_112] = INPUT;
    assert_eq!(heard.len(), expected.len());
    let wrong = heard
        .iter()
        .zip(&expected)
        .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits));
    assert_eq!(wrong, None);
    let (ms, name) = studio.monitor_delay(0).unwrap();
    assert!((ms * 48.0 - 4_112.0).abs() < 0.51, "{ms} ms");
    assert_eq!(name.as_deref(), Some("Key"));
    let beat = timing::Quarters::new(8, 1).unwrap();
    assert_eq!(studio.point(beat, true), "3 · Key 50 ms");
    assert_eq!(studio.latency().get(), 3_600);
}
