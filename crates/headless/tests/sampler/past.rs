//! A second of silence does not tell us how much of a strike is left.

use headless::Player;
use model::NoteEvent;
use project::{Device, Project, Settings, Track};

use super::{Audio, LIVE, RATE, build, note, q, track};

fn mode(p: &mut Project, shot: bool) {
    if shot {
        p.tracks[0].devices[0]
            .settings
            .insert("one_shot".into(), 1.into());
    }
}

#[test]
fn a_gap_at_rest_ends_on_time_and_nothing_of_it_follows_the_next_key() {
    let mut pcm = vec![[0.; 2]; 72_001];
    pcm[0] = [0.25, -0.25];
    pcm[72_000] = [0.125, -0.125];
    let audio = Audio::new(RATE, pcm);
    for block in [32, 64, 128, 256, 512, 1024] {
        for shot in [false, true] {
            let mut p = track(RATE, 72_001, vec![]);
            mode(&mut p, shot);
            let (mut player, mut stage) =
                Player::at_rest(&p.song(RATE).unwrap(), build(&p, &audio).rig, LIVE).unwrap();
            player.press(0, NoteEvent::on(60), None).unwrap();
            let mut first = vec![[0.; 2]; 131_072];
            for (i, out) in first.chunks_mut(block).enumerate() {
                if i * block == 1024 && shot {
                    player.press(0, NoteEvent::off(60), None).unwrap();
                }
                player.keep_up().unwrap();
                stage.play(out);
            }
            assert_eq!(first[0], [0.25, -0.25]);
            assert_eq!(first[72_000], [0.125, -0.125], "{block}, shot {shot}");
            assert_eq!(
                first
                    .iter()
                    .filter(|v| v.map(f32::to_bits) != [0; 2])
                    .count(),
                2
            );
            assert!(player.is_asleep());
            // A different key at the original pitch. No old Gate voice
            // can hide behind a release or a new rate filter.
            let next = NoteEvent::On {
                key: 72,
                velocity: touch::Velocity::USUAL,
                tuning: touch::Tuning::new(-12 << 25),
            };
            player.press(0, next, None).unwrap();
            let mut again = vec![[0.; 2]; 32_768];
            for out in again.chunks_mut(block) {
                player.keep_up().unwrap();
                stage.play(out);
            }
            assert_eq!(again[0], [0.25, -0.25]);
            assert!(again[1..].iter().all(|v| v.map(f32::to_bits) == [0; 2]));
            assert_eq!(player.health(), engine::Health::default());
        }
    }
}

fn clock(i: u32) -> [f32; 2] {
    #[expect(
        clippy::cast_precision_loss,
        reason = "all 144,000 integers are exactly representable"
    )]
    let marked = (i + 1) as f32 / 262_144.;
    [0.125, marked]
}

#[test]
fn an_unplayed_neighbour_cannot_shorten_the_history_of_a_replacement() {
    let audio = Audio::new(RATE, (0..144_000).map(clock).collect());
    for shot in [false, true] {
        for neighbour in [false, true] {
            let mut p = track(
                RATE,
                144_000,
                vec![note(0, if shot { 1024 } else { 130_000 }, 60)],
            );
            mode(&mut p, shot);
            p.clips[0].length = q(144_000);
            p.tracks[0].placements[0].length = q(144_000);
            if neighbour {
                p.tracks.push(Track {
                    devices: vec![Device::new("bass", Settings::new())],
                    ..Track::default()
                });
            }
            let (mut player, mut stage) =
                Player::live(p.song(RATE).unwrap(), build(&p, &audio).rig, LIVE).unwrap();
            let mut output = vec![[0.; 2]; player.wait().get() as usize + 88_064];
            for (i, out) in output.chunks_mut(256).enumerate() {
                if i == 300 {
                    p.tracks[0].devices[0].reading.as_mut().unwrap().backwards = true;
                    player.change(build(&p, &audio).rig).unwrap();
                }
                for _ in 0..if player.is_changing() { 20 } else { 1 } {
                    player.keep_up().unwrap();
                }
                stage.play(out);
            }
            let landed = usize::try_from(player.changed_at().unwrap().get()).unwrap();
            assert!((76_800..=79_744).contains(&landed));
            let heard = &output[player.wait().get() as usize..];
            for (i, &actual) in heard.iter().enumerate() {
                let age = u32::try_from(i).unwrap();
                if i < landed {
                    assert_eq!(actual, clock(age));
                } else if i >= landed + 256 {
                    assert_eq!(
                        actual,
                        clock(143_999 - age),
                        "frame {i}, shot {shot}, neighbour {neighbour}"
                    );
                }
            }
            assert_eq!(player.health(), engine::Health::default());
        }
    }
}

#[test]
fn a_full_song_recalls_the_attack_chosen_by_the_player() {
    use project::{Chain, Edit, Reading, Sample};
    let mut pcm = vec![[0.; 2]; 1_048_576];
    pcm[0] = [-0.25, 0.375];
    pcm[1_048_575] = [0.25, 0.125];
    let audio = Audio::new(RATE, pcm);
    let mut p = track(RATE, 1_048_576, vec![note(0, 500, 60)]);
    let placed = p.tracks[0].placements.clone();
    p.tracks[0].placements.clear();
    let id = p.sounds[0].id;
    for i in 1..=8 {
        let from = if i == 8 { 1_048_575 } else { 0 };
        p.tracks.push(Track {
            devices: vec![Device::sampler(Reading::new(id, from))],
            ..Track::default()
        });
    }
    p.tracks[8].placements.clone_from(&placed);
    let mut song = Project::from_text(&p.to_text()).unwrap();
    song.try_apply(&Edit::Chain {
        track: 0,
        change: Chain::Remove(0),
    })
    .unwrap();
    song.try_apply(&Edit::Sample {
        on: None,
        selection: Sample::whole(&song.sounds[0]),
        import: None,
    })
    .unwrap();
    song.tracks[9].placements = placed;
    let reopened = Project::from_text(&song.to_text()).unwrap();
    for p in [&song, &reopened] {
        for engine in [super::Which::Live, super::Which::Reference] {
            let audio = |_| Some(audio.clone());
            let built = super::build_for(p, RATE, None, (&|_, _| None, &audio)).unwrap();
            let setup = super::Setup { engine, ..LIVE };
            let mut session = super::Session::new(p.song(RATE).unwrap(), built.rig, setup).unwrap();
            let wait = session.wait().get() as usize;
            super::advance(&mut session, wait + 256, 256);
            assert_eq!(session.heard()[wait], [-0.25, 0.375]);
            assert_eq!(built.missing, [(8, 0)]);
        }
    }
}
