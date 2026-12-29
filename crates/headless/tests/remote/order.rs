//! Exact messages at a replacement plugin, then at an offline one.

use engine::{Health, What};
use headless::{Moment, Player, Session, Which};
use model::NoteEvent;
use project::{Project, Track};

use crate::{LIVE, RATE, Rack, q, synth};

#[test]
fn a_replacement_instrument_picks_up_the_chord_in_the_same_order() {
    for block in [64, 256, 1_024] {
        play(block);
    }
}

fn play(block: usize) {
    let project = Project {
        tracks: vec![Track {
            devices: vec![synth(1)],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    };
    let setup = headless::Setup {
        warm_up: Some(480_000),
        ..LIVE
    };
    let song = project.song(RATE).expect("an empty track");
    let rack = Rack::new(&[(1, 0)]);
    let other = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) =
        Player::live(song, rack.rig(&project), setup).expect("one instrument");
    let mut out = vec![[0.0; 2]; block];
    let margin = u32::try_from(block).expect("a buffer") + 96;
    let down = [76, 48, 64];
    let up = [64, 76, 48];
    for i in 0..24_576 / block {
        let at = i * block;
        // The first chord will be handed over with the song. The last
        // release goes in front of music that is already waiting.
        if at == 0 {
            for key in down {
                player
                    .press(0, NoteEvent::on(key), Some(Moment { sound: 0, margin }))
                    .expect("a press");
            }
        }
        if at == 4_096 {
            player
                .change(other.rig(&project))
                .expect("another instrument");
        }
        if at == 16_384 {
            for key in up {
                player
                    .press(
                        0,
                        NoteEvent::off(key),
                        Some(Moment {
                            sound: 16_336,
                            margin,
                        }),
                    )
                    .expect("a release");
            }
        }
        player.keep_up().expect("room");
        stage.play(&mut out);
    }
    assert!(!player.is_changing());
    assert!(player.changed_at().is_some());
    assert_eq!(player.refused(), None);
    assert_eq!(player.health(), Health::default());
    let messages = |delay: u64| {
        down.map(|key| (delay, What::on(key)))
            .into_iter()
            .chain(up.map(|key| (delay + 16_336, What::off(key))))
            .collect::<Vec<_>>()
    };
    let expected = messages(u64::from(margin));
    assert_eq!(rack.told(1)[..3], expected[..3]);
    assert_eq!(other.told(1), expected);
    let take = player.take(q(1, 1)).expect("a beat");
    let saved = Project::from_text(&project.with_take(&take).to_text()).expect("a file");
    for engine in [Which::Live, Which::Reference] {
        let rack = Rack::new(&[(1, 0)]);
        let replay = saved.song(RATE).expect("a take");
        let mut session = Session::new(
            replay,
            rack.rig(&saved),
            headless::Setup { engine, ..setup },
        )
        .expect("a session");
        while session.heard().len() < 24_000 {
            session
                .render(u32::try_from(block).expect("a buffer"))
                .expect("a block");
        }
        assert_eq!(rack.told(1), messages(0));
    }
}

/// Hands arrive after a block and two milliseconds. The song has
/// already been queued. Only messages for one key can trade places.
#[test]
fn a_late_release_precedes_its_replacement_at_the_plugin_too() {
    for block in [32, 64, 128, 256, 512, 1024] {
        let margin = block + 96;
        let frame = 8_144 + margin;
        let track = Track {
            devices: vec![synth(1)],
            placements: vec![project::Placement {
                clip: 0,
                at: q(0, 1),
                offset: q(0, 1),
                length: q(4, 1),
                ..project::Placement::default()
            }],
            ..Track::default()
        };
        let note = project::Note {
            key: 60,
            at: q(i64::from(frame), 24_000),
            length: q(1, 1),
            ..project::Note::default()
        };
        let project = Project {
            tracks: vec![track].into(),
            clips: vec![project::Clip {
                length: q(4, 1),
                notes: vec![note],
                ..project::Clip::default()
            }]
            .into(),
            ..Project::default()
        };
        let rack = Rack::new(&[(1, 0)]);
        let song = project.song(RATE).expect("a song");
        let setup = headless::Setup {
            warm_up: Some(480_000),
            ..LIVE
        };
        let (mut player, mut stage) =
            Player::live(song, rack.rig(&project), setup).expect("one track");
        let mut out = vec![[0.0; 2]; block as usize];
        player
            .press(0, NoteEvent::on(60), Some(Moment { sound: 0, margin }))
            .expect("an attack");
        for i in 0..16_384 / block {
            if i * block == 8_192 {
                for event in [NoteEvent::on(48), NoteEvent::off(60), NoteEvent::on(76)] {
                    player
                        .press(
                            0,
                            event,
                            Some(Moment {
                                sound: 8_144,
                                margin,
                            }),
                        )
                        .expect("a key");
                }
            }
            player.keep_up().expect("room to play");
            stage.play(&mut out);
        }
        assert_eq!(player.health(), Health::default());
        let at = u64::from(frame);
        assert_eq!(
            rack.told(1),
            [
                (u64::from(margin), What::on(60)),
                (at, What::off(60)),
                (at, What::on(48)),
                (at, What::on(60)),
                (at, What::on(76))
            ],
            "block {block}"
        );
    }
}

#[test]
fn a_removed_track_never_lifts_an_unplayed_key_at_a_new_plugin() {
    removed(false, 0);
    for after in 0..=12 {
        removed(true, after);
    }
}

fn removed(shared: bool, after: usize) {
    let project = Project {
        tracks: vec![Track {
            devices: vec![synth(1)],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    };
    let setup = headless::Setup {
        warm_up: Some(480_000),
        ..LIVE
    };
    let song = project.song(RATE).expect("a song");
    let rack = Rack::new(&[(1, 0)]);
    let other = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) =
        Player::live(song, rack.rig(&project), setup).expect("a live plugin");
    let mut out = [[0.0; 2]; 480];
    for block in 0..80 {
        if block == 1 {
            player
                .press(0, NoteEvent::on(60), None)
                .expect("one strike");
        }
        if block == 56 {
            let joining = if shared { &rack } else { &other };
            player.change(joining.rig(&project)).expect("another rig");
        }
        if block == 56 + after {
            player
                .edit(Project::default().song(RATE).expect("empty song"))
                .expect("remove");
        }
        player.keep_up().expect("time to hand over");
        stage.play(&mut out);
    }
    assert_eq!(player.refused(), None);
    assert!(!player.is_changing());
    assert_eq!(player.health(), Health::default());
    assert_eq!(rack.state(1).keys, 0, "shared {shared}, after {after}");
    assert_eq!(other.state(1).keys, 0);
    assert_eq!(
        rack.told(1)
            .iter()
            .map(|(_, event)| *event)
            .collect::<Vec<_>>(),
        [What::on(60), What::off(60)]
    );
    assert_eq!(other.told(1), []);
}
