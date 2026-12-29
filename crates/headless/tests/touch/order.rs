//! Each strike restarts a kick. The last key on a frame sets its level.

use headless::{Moment, Player, Rig, Session, Setup, Which, build, export};
use model::NoteEvent;
use project::{Device, Project, Settings, Track};
use touch::{Tuning, Velocity};

use super::{RATE, q};

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("one kick").rig
}

fn check(block: u32, pair: [NoteEvent; 2], first: f32) {
    let project = Project {
        tracks: vec![Track {
            devices: vec![Device::new("kick", Settings::new())],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    };
    let setup = Setup {
        ahead: 2_400,
        warm_up: Some(480_000),
        engine: Which::Live,
        ..Setup::default()
    };
    let song = project.song(RATE).expect("an empty track");
    let (mut player, mut stage) = Player::live(song, rig(&project), setup).expect("one track");
    let mut live = vec![[0.0; 2]; 16_384];
    let margin = block + 96;
    let frames = block as usize;
    for (i, out) in live.chunks_mut(frames).enumerate() {
        match i * frames {
            4_096 => {
                for event in pair {
                    let moment = Moment {
                        sound: 4_048,
                        margin,
                    };
                    player.press(0, event, Some(moment)).expect("a press");
                }
            }
            8_192 => {
                for key in [48, 60] {
                    let moment = Moment {
                        sound: 8_144,
                        margin,
                    };
                    player
                        .press(0, NoteEvent::off(key), Some(moment))
                        .expect("a release");
                }
            }
            _ => {}
        }
        player.keep_up().expect("room to play");
        stage.play(out);
    }
    assert_eq!(player.health(), engine::Health::default());
    let check = |sample: f32| assert_eq!(sample.to_bits(), first.to_bits(), "block {block}");
    check(live[4_048 + margin as usize][0]);

    let take = player.take(q(2, 3)).expect("a take");
    let written = project.with_take(&take).to_text();
    let saved = Project::from_text(&written).expect("it reopens");
    let song = saved.song(RATE).expect("the saved take");
    for engine in [Which::Reference, Which::Live] {
        let mut session =
            Session::new(song.clone(), rig(&saved), Setup { engine, ..setup }).expect("replay");
        while session.heard().len() < 8_192 {
            session.render(block).expect("a block");
        }
        check(session.heard()[4_048][0]);
    }
    let file = export(&song, rig(&saved), q(1, 1)).expect("an export");
    check(file.mix[4_048][0]);
    check(file.stems[0][4_048][0]);
}

#[test]
fn two_presses_on_one_frame_give_the_same_kick_after_capture_and_reopen() {
    let usual = NoteEvent::on(60);
    let quiet = NoteEvent::On {
        key: 48,
        velocity: Velocity::new(26_214),
        tuning: Tuning::NONE,
    };
    // The kick starts at 0.7. Half the velocity gives one quarter of that.
    for block in [64, 256, 1_024] {
        check(block, [usual, quiet], 0.175);
        check(block, [quiet, usual], 0.7);
    }
}
