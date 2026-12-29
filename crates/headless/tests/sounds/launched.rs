//! A running launch belongs to a track even after its slot has gone.

use super::{BEAT, Band, Dice, RATE, assert_same, q};
use headless::{Player, Quantize, Setup, export};
use project::{Device, Edit, Project, Row, Settings, Slot};

fn row(slots: Vec<Slot>) -> Row {
    Row {
        slots,
        ..Row::default()
    }
}

#[test]
fn a_scene_can_go_while_its_launch_plays() {
    check(256, 250, false, false);
}

#[test]
fn a_launch_waiting_for_its_beat_can_outlive_its_only_slot() {
    check(64, 64, true, false);
}

#[test]
fn another_file_can_still_be_launched_through_the_same_effect() {
    check(1_024, 61, true, true);
}

#[test]
fn keeping_one_file_on_the_reel_keeps_the_running_edit_of_another() {
    check(32, 1_500, false, true);
}

fn check(block: usize, remove: usize, instrument: bool, extra: bool) {
    let file = Dice(4).noise(12 * BEAT);
    let silence = sound::Sound::new(RATE, vec![[0.0; 2]; 2 * BEAT]);
    let mut band = Band::new(2, vec![file.clone(), silence]);
    for (number, sound) in band.project.sounds.iter_mut().enumerate() {
        sound.file = format!("Take{number}.wav");
        sound.hash = format!("{:02x}", number + 1).repeat(32);
    }
    let playing = band.clip(0, 12);
    band.project.clips[0].sounds[0].reading.backwards = true;
    let other = band.clip(1, 2);
    if instrument {
        let chain = &mut band.project.tracks[0].devices;
        chain.push(Device::new("kick", Settings::new()));
        if extra {
            let mut settings = Settings::new();
            settings.insert("frames".into(), 37.into());
            chain.push(Device::new("lookahead", settings));
        }
    }
    let left = if extra {
        Slot::Clip(other)
    } else {
        Slot::Empty
    };
    band.project.scenes = vec![
        row(vec![Slot::Clip(playing)]),
        row(vec![
            left,
            if instrument {
                Slot::Empty
            } else {
                Slot::Clip(playing)
            },
        ]),
    ]
    .into();
    let setup = Setup {
        ahead: 2_400,
        warm_up: Some(480_000),
        ..Setup::default()
    };
    let (mut player, mut stage) = Player::live(
        band.project.song(RATE).expect("a valid song"),
        band.rig(),
        setup,
    )
    .expect("two tracks");
    let wait = player.wait().get() as usize;
    let mut heard = vec![];
    let mut out = vec![[0.; 2]; block];
    while heard.len() < 8 * BEAT + wait {
        player.keep_up().expect("room on the queue");
        match heard.len() / block {
            3 => {
                let scene = band.project.scene(0).expect("the scene");
                let launch = player
                    .launch(&scene, Quantize::Beats(1))
                    .expect("the next beat");
                assert_eq!(launch.position, q(1, 1));
            }
            at if at == remove => {
                band.project.apply(&Edit::RemoveScene(0));
                player
                    .edit(band.project.song(RATE).expect("a valid song"))
                    .expect("same clip");
                player.change(band.rig()).expect("the next rig");
            }
            _ => {}
        }
        stage.play(&mut out);
        heard.extend_from_slice(&out);
    }
    assert!(!player.is_changing());
    assert_eq!(player.refused(), None);
    assert_eq!(player.health(), engine::Health::default());
    let end = q(8, 1);
    let take = player.take(end).expect("a take");
    let kept = band
        .project
        .try_with_recorded(&take, &std::collections::HashMap::new())
        .expect("no recordings");
    band.project = Project::from_text(&kept.to_text()).expect("a saved take");
    let saved = export(
        &band.project.song(RATE).expect("a playable take"),
        band.rig(),
        end,
    )
    .expect("an export");
    let mut expected = vec![[0.; 2]; BEAT];
    expected.extend(
        file.whole()
            .expect("it is in memory")
            .iter()
            .rev()
            .take(7 * BEAT),
    );
    assert_same(&saved.mix[..8 * BEAT], &expected);
    assert_same(&heard[wait..wait + 8 * BEAT], &expected);
}

#[test]
fn a_file_found_after_its_scene_has_gone_plays_until_the_queued_stop() {
    let file = Dice(174).noise(12 * BEAT);
    let mut band = Band::new(1, vec![file.clone()]);
    let one = band.clip(0, 12);
    band.project.clips[0].sounds[0].reading.backwards = true;
    let track = &mut band.project.tracks[0];
    track.nudge_microseconds = 1_000;
    track.devices.push(Device::new("kick", Settings::new()));
    let mut settings = Settings::new();
    settings.insert("frames".into(), 37.into());
    track.devices.push(Device::new("lookahead", settings));
    band.project.scenes = vec![row(vec![Slot::Clip(one)]), row(vec![Slot::Stop])].into();
    let missing = band.sounds.pop().unwrap();
    let setup = Setup {
        ahead: 2_400,
        warm_up: Some(480_000),
        ..Setup::default()
    };
    let (mut player, mut stage) =
        Player::live(band.project.song(RATE).unwrap(), band.rig(), setup).unwrap();
    let wait = player.wait().get() as usize;
    let mut heard = vec![];
    for block in 0..560 {
        player.keep_up().unwrap();
        match block {
            5 => {
                let start = player
                    .launch(&band.project.scene(0).unwrap(), Quantize::Beats(1))
                    .unwrap();
                assert_eq!(start.position, q(1, 1));
            }
            50 => {
                band.project.apply(&Edit::RemoveScene(0));
                player.edit(band.project.song(RATE).unwrap()).unwrap();
                player.change(band.rig()).unwrap();
            }
            250 => {
                band.sounds.push(missing.clone());
                player.change(band.rig()).unwrap();
            }
            395 => {
                let stop = player
                    .launch(&band.project.scene(0).unwrap(), Quantize::Beats(1))
                    .unwrap();
                assert_eq!(stop.position, q(5, 1));
                player.change(band.rig()).unwrap();
            }
            _ => {}
        }
        let mut out = [[0.; 2]; 256];
        stage.play(&mut out);
        heard.extend_from_slice(&out);
    }
    assert!(!player.is_changing());
    assert_eq!(player.refused(), None);
    assert_eq!(player.health(), engine::Health::default());
    let heard = &heard[wait..];
    assert_same(&heard[..63_000], &vec![[0.; 2]; 63_000]);
    let to = 5 * BEAT + 48;
    let expected: Vec<_> = (84_000..to)
        .map(|i| file.whole().expect("it is in memory")[287_999 - (i - BEAT - 48)])
        .collect();
    assert_same(&heard[84_000..to], &expected);
    assert_same(
        &heard[to + super::FADE..],
        &vec![[0.; 2]; heard.len() - to - super::FADE],
    );
}
