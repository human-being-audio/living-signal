//! A hardware-sized callback with two instruments and factories
//! for their replacements. The setup is outside the allocation guard.

use headless::{Bases, Player, Stage, build};
use model::NoteEvent;
use project::{
    Device, Layer, Project, Settings, Track,
    racks::{EFFECT, INSTRUMENT, NOTES},
};

use crate::{LIVE, TOUCHED};

fn bass() -> Project {
    let mut fifth = Layer::new("Fifth");
    fifth.transpose = 7;
    let low = Layer::new("Bass");
    let strike = Layer::new("Attack");
    let mut bright = Layer::new("Dirt");
    bright.selector = [32, 127];
    let device = |name| Device::new(name, Settings::new());
    let devices = vec![
        Device::rack(NOTES, vec![Layer::new("Bass"), fifth]),
        Device::rack(INSTRUMENT, vec![low.clone(), strike.clone()]),
        device("bass").inside(&low),
        device("kick").inside(&strike),
        Device::rack(EFFECT, vec![Layer::new("Clean"), bright.clone()]),
        device("drive").inside(&bright),
        device("gate").inside(&bright),
    ];
    let track = Track {
        devices,
        ..Track::default()
    };
    Project {
        tracks: vec![track].into(),
        ..Project::default()
    }
}

fn perform(player: &mut Player, stage: &mut Stage) -> f32 {
    let mut most = 0.0_f32;
    for _ in 0..64 {
        for _ in 0..if player.is_changing() { 20 } else { 1 } {
            player.keep_up().expect("a rehearsal");
        }
        let mut block = [[0.0; 2]; 256];
        let before = TOUCHED.get();
        stage.play(&mut block);
        assert_eq!(TOUCHED.get(), before);
        for [l, r] in block {
            most = most.max(l.abs()).max(r.abs());
        }
    }
    assert_eq!(player.health(), engine::Health::default());
    most
}

#[test]
fn nested_splits_their_first_keys_latency_changes_and_stops_never_touch_the_heap() {
    let mut project = bass();
    let song = project.song(48_000).unwrap();
    let rig = build(&project, 48_000).unwrap().rig;
    let (mut player, mut stage) = Player::live(song, rig, LIVE).unwrap();
    player.press(0, NoteEvent::on(36), None).unwrap();
    assert!(perform(&mut player, &mut stage) > 0.1);
    project.tracks[0].devices[4]
        .settings
        .insert("selector".into(), 100.into());
    player.set_bases(&Bases::of(&project));
    player.press(0, NoteEvent::on(43), None).unwrap();
    assert!(perform(&mut player, &mut stage) > 0.1);
    let mut delay = Device::new("lookahead", Settings::new());
    delay.settings.insert("frames".into(), 3_000.into());
    delay.layer = project.tracks[0].devices[2].layer;
    project.tracks[0].devices.insert(3, delay);
    player.change(build(&project, 48_000).unwrap().rig).unwrap();
    assert!(perform(&mut player, &mut stage) > 0.01);
    assert!(!player.is_changing());
    assert!(player.refused().is_none());
    player.stop();
    perform(&mut player, &mut stage);
    player.press(0, NoteEvent::on(40), None).unwrap();
    assert!(perform(&mut player, &mut stage) > 0.1);
    player.press(0, NoteEvent::off(40), None).unwrap();
    perform(&mut player, &mut stage);
}

#[test]
fn a_first_chord_fading_voices_and_a_sampler_replacement_do_not_touch_the_heap() {
    let setup = headless::Setup {
        warm_up: Some(480_000),
        ..LIVE
    };
    let file = project::Sound::new(
        std::path::Path::new("Hit.wav"),
        "ab".repeat(32),
        (48_000, 96000, 2),
    );
    let sound = sound::Sound::new(48_000, vec![[0.0625, -0.0625]; 96_000]);
    let mut s = Device::sampler(project::Reading::new(file.id, 0));
    s.settings.insert("one_shot".into(), 1.into());
    let mut p = Project {
        sounds: vec![file].into(),
        tracks: vec![Track {
            devices: vec![s],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    };
    let rig = |p: &Project| {
        headless::build_for(p, 48_000, None, (&|_, _| None, &|_| Some(sound.clone())))
            .expect("sample")
            .rig
    };
    let (mut player, mut stage) = Player::live(p.song(48_000).unwrap(), rig(&p), setup).unwrap();
    for key in 60..68 {
        player.press(0, NoteEvent::on(key), None).unwrap();
    }
    assert!(perform(&mut player, &mut stage) > 0.4);
    // Eight more before the next frame fill every tail.
    for key in 68..76 {
        player.press(0, NoteEvent::on(key), None).unwrap();
    }
    assert!(perform(&mut player, &mut stage) > 0.9);
    p.tracks[0].devices[0].reading.as_mut().unwrap().backwards = true;
    player.change(rig(&p)).unwrap();
    assert!(perform(&mut player, &mut stage) > 0.3);
    assert!(player.changed_at().is_some());
    player.stop();
    perform(&mut player, &mut stage);
}
