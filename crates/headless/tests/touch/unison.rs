//! What a single pitch sounds like to the player and after a take.
use headless::{Moment, Player, Rig, Session, Setup, Which, build, export};
use model::NoteEvent;
use project::{Clip, Device, Note, Placement, Project, Settings, Track};
use touch::{Tuning, Velocity};

use super::{RATE, q};

const BLOCKS: [u32; 6] = [32, 64, 128, 256, 512, 1_024];
const SOFT: Velocity = Velocity::new(26_214);
const QUIET: NoteEvent = NoteEvent::On {
    key: 60,
    velocity: SOFT,
    tuning: Tuning::NONE,
};
const NORMAL: NoteEvent = NoteEvent::on(60);

fn setup(engine: Which) -> Setup {
    Setup {
        ahead: 2_400,
        warm_up: Some(480_000),
        engine,
        ..Setup::default()
    }
}

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("one kick").rig
}

fn kick(notes: Vec<Note>) -> Project {
    let clip = Clip {
        length: q(4, 1),
        notes,
        ..Clip::default()
    };
    let placed = Placement {
        clip: 0,
        at: q(0, 1),
        offset: q(0, 1),
        length: q(4, 1),
        ..Placement::default()
    };
    Project {
        speed: q(120, 1),
        clips: vec![clip].into(),
        tracks: vec![Track {
            placements: vec![placed],
            devices: vec![Device::new("kick", Settings::new())],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    }
}

fn recorded(
    project: &Project,
    block: u32,
    when: usize,
    margin: u32,
    notes: &[NoteEvent],
) -> (Vec<[f32; 2]>, Project) {
    let song = project.song(RATE).expect("a song");
    let (mut player, mut stage) =
        Player::live(song, rig(project), setup(Which::Live)).expect("one track");
    let frames = block as usize;
    let mut output = vec![[0.0; 2]; 49_152];
    for (chunk, out) in output.chunks_mut(frames).enumerate() {
        let at = chunk * frames;
        let moment = Some(Moment {
            sound: i64::try_from(at).expect("a short performance"),
            margin,
        });
        if at == when {
            for &event in notes {
                player.press(0, event, moment).expect("a strike");
            }
        }
        if at == when + 8192 {
            for key in [48, 60, 61] {
                if notes
                    .iter()
                    .any(|event| matches!(event,NoteEvent::On{key:k,..} if *k==key))
                {
                    player
                        .press(0, NoteEvent::off(key), moment)
                        .expect("a release");
                }
            }
        }
        player.keep_up().expect("room to play");
        stage.play(out);
    }
    assert_eq!(player.health(), engine::Health::default());
    assert_eq!(player.refused(), None);
    let take = player.take(q(4, 1)).expect("a take");
    let text = project.with_take(&take).to_text();
    (output, Project::from_text(&text).expect("reopens"))
}

fn replay(saved: &Project, block: u32, at: usize) {
    let song = saved.song(RATE).expect("a song");
    // The kick starts at 0.7 on the usual strike, 0.175 at half that velocity.
    let check = |sample: f32| {
        assert_eq!(
            sample.to_bits(),
            0.7_f32.to_bits(),
            "replay block {block} at {at} gave {sample}"
        );
    };
    for which in [Which::Reference, Which::Live] {
        let mut session = Session::new(song.clone(), rig(saved), setup(which)).expect("a replay");
        while session.heard().len() <= at {
            session.render(block).expect("a block");
        }
        check(session.heard()[at][0]);
    }
    let file = export(&song, rig(saved), q(1, 1)).expect("a beat");
    check(file.mix[at][0]);
    check(file.stems[0][at][0]);
}

#[test]
fn two_hands_on_the_same_key_before_and_after_the_song_was_queued() {
    for block in BLOCKS {
        let delay = block + 96;
        for at in [0, 4096] {
            for notes in [
                &[NORMAL, QUIET][..],
                &[QUIET, NORMAL],
                &[NORMAL, NoteEvent::on(48), QUIET],
            ] {
                let (out, saved) = recorded(&kick(vec![]), block, at, delay, notes);
                let sample = out[at + delay as usize][0];
                assert_eq!(
                    sample.to_bits(),
                    0.7_f32.to_bits(),
                    "live block {block} at {at} gave {sample}"
                );
                replay(&saved, block, at);
            }
        }
    }
}

#[test]
fn a_hand_and_the_song_agree_on_the_harder_strike_after_the_song_was_queued() {
    for block in BLOCKS {
        let project = kick(vec![Note {
            key: 60,
            at: q(4096, 24000),
            length: q(1, 4),
            ..Note::default()
        }]);
        let (out, saved) = recorded(&project, block, 4096, 0, &[QUIET]);
        assert_eq!(
            out[4096][0].to_bits(),
            0.7_f32.to_bits(),
            "live block {block} gave {}",
            out[4096][0]
        );
        replay(&saved, block, 4096);
    }
}

/// The first take really is at twice the sample rate of the second.
fn close_pair() -> Project {
    let rate = 96_000;
    let project = kick(vec![]);
    let song = project.song(rate).expect("empty clip");
    let instruments = build(&project, rate).expect("a kick").rig;
    let setup = Setup {
        ahead: 4_800,
        warm_up: Some(960_000),
        ..setup(Which::Live)
    };
    let (mut player, mut stage) = Player::live(song, instruments, setup).expect("one track");
    let mut out = [[0.0; 2]; 256];
    for i in 0..200 {
        let mut key = |sound, event| {
            let moment = Moment {
                sound,
                margin: 256 + 192,
            };
            player.press(0, event, Some(moment)).expect("a key");
        };
        match i * 256 {
            2_048 => {
                key(2_047, QUIET);
                key(2_048, NoteEvent::off(60));
                key(2_048, NORMAL);
            }
            48_128 => key(48_000, NoteEvent::off(60)),
            _ => {}
        }
        player.keep_up().expect("room for two notes");
        stage.play(&mut out);
    }
    assert_eq!(player.health(), engine::Health::default());
    let take = player.take(q(2, 1)).expect("two beats");
    Project::from_text(&project.with_take(&take).to_text()).expect("a recorded pair")
}

#[test]
fn an_overdub_on_another_pitch_preserves_two_notes_that_land_on_one_frame() {
    let first = Note {
        at: q(2047, 48000),
        length: q(1, 48000),
        key: 60,
        velocity: SOFT,
        ..Note::default()
    };
    let second = Note {
        at: q(2048, 48000),
        length: q(45952, 48000),
        key: 60,
        ..Note::default()
    };
    let phrase = vec![first, second];
    let project = close_pair();
    let source = project.tracks[0].placements[0].clip as usize;
    assert_eq!(project.clips[source].notes, phrase);
    for block in BLOCKS {
        let (out, saved) = recorded(&project, block, 36_864, block + 96, &[NoteEvent::on(61)]);
        assert_eq!(out[1024][0].to_bits(), 0.7_f32.to_bits());
        replay(&saved, block, 1024);
        let id = saved.tracks[0].placements[0].clip as usize;
        let notes: Vec<_> = saved.clips[id]
            .notes
            .iter()
            .filter(|n| n.key == 60)
            .cloned()
            .collect();
        assert_eq!(notes, phrase, "one frame apart at 96 kHz");
    }
}

/// A held hand shares a note with the song. The song lets go first.
/// Replace the device after the ten-second history no longer includes
/// that release. Only a new strike may make sound again.
#[test]
fn replacing_the_bass_cannot_bring_back_a_note_the_song_released() {
    for block in [64, 256, 1024] {
        let mut project = kick(vec![Note {
            key: 60,
            at: q(0, 1),
            length: q(10_000, 24_000),
            velocity: Velocity::new(49_000),
            ..Note::default()
        }]);
        let bass = || Device::new("bass", Settings::new());
        project.tracks[0].devices = vec![bass()];
        let song = project.song(RATE).expect("a bass");
        let (mut player, mut stage) =
            Player::live(song, rig(&project), setup(Which::Live)).expect("one track");
        let moment = Some(Moment {
            sound: 0,
            margin: block + 96,
        });
        player.press(0, NORMAL, moment).expect("the hand");
        let mut sound = vec![[0.0; 2]; 614_400];
        for (i, output) in sound.chunks_mut(block as usize).enumerate() {
            if i * block as usize == 524_288 {
                project.tracks[0].devices = vec![bass()];
                player.change(rig(&project)).expect("another device");
            }
            player.keep_up().expect("room to play");
            stage.play(output);
        }
        assert!(player.changed_at().is_some());
        assert!(!player.is_changing());
        assert_eq!(player.refused(), None);
        assert_eq!(player.health(), engine::Health::default());
        let peak = |part: &[[f32; 2]]| part.iter().flatten().map(|x| x.abs()).fold(0.0, f32::max);
        assert!(peak(&sound[..10_000]) > 0.1);
        assert!(peak(&sound[500_000..524_288]) < f32::MIN_POSITIVE);
        let after = peak(&sound[580_000..]);
        assert!(after < f32::MIN_POSITIVE, "block {block}, peak {after}");
        let end = q(614_400, 24_000);
        let take = player.take(end).expect("the performance");
        let written = project.with_take(&take);
        let file = export(&take, rig(&written), end).expect("a mix");
        assert!(peak(&file.mix[580_000..]) < f32::MIN_POSITIVE);
    }
}

#[test]
fn a_release_survives_an_edit_and_a_later_handover() {
    let mut failures = vec![];
    for block in BLOCKS {
        for (delete, change) in [(false, true), (true, false), (true, true)] {
            let mut project = kick(vec![Note {
                key: 60,
                at: q(0, 1),
                length: q(10_000, 24_000),
                velocity: Velocity::new(49_000),
                ..Note::default()
            }]);
            let bass = || Device::new("bass", Settings::new());
            project.tracks[0].devices = vec![bass()];
            project.tracks.push(Track::default());
            let song = project.song(RATE).unwrap();
            let (mut player, mut stage) =
                Player::live(song, rig(&project), setup(Which::Live)).unwrap();
            player
                .press(
                    0,
                    NORMAL,
                    Some(Moment {
                        sound: 0,
                        margin: block + 96,
                    }),
                )
                .unwrap();
            let mut sound = vec![[0.0; 2]; 614_400];
            for (i, output) in sound.chunks_mut(block as usize).enumerate() {
                let frame = i * block as usize;
                if frame == 32_768 && delete {
                    project.clips[0].notes.clear();
                    player.edit(project.song(RATE).unwrap()).unwrap();
                }
                if frame == 524_288 && change {
                    project.tracks[1]
                        .devices
                        .push(Device::new("drive", Settings::new()));
                    player.change(rig(&project)).unwrap();
                }
                player.keep_up().unwrap();
                stage.play(output);
            }
            assert_eq!(player.changed_at().is_some(), change);
            assert!(!player.is_changing());
            assert_eq!(player.refused(), None);
            assert_eq!(player.health(), engine::Health::default());
            let peak =
                |part: &[[f32; 2]]| part.iter().flatten().map(|x| x.abs()).fold(0.0, f32::max);
            assert!(peak(&sound[..10_000]) > 0.1);
            assert!(peak(&sound[500_000..524_288]) < f32::MIN_POSITIVE);
            let end = q(614_400, 24_000);
            let take = player.take(end).unwrap();
            let written = Project::from_text(&project.with_take(&take).to_text()).expect("reopen");
            let reopened = written.song(RATE).expect("a take");
            let file = export(&reopened, rig(&written), end).unwrap();
            assert!(peak(&file.mix[..10_000]) > 0.1);
            if block == 256 && delete && change {
                for which in [Which::Reference, Which::Live] {
                    let mut replay = Session::new(reopened.clone(), rig(&written), setup(which))
                        .expect("a saved take");
                    for _ in 0..2400 {
                        replay.render(256).expect("one block");
                    }
                    assert!(peak(&replay.heard()[..10_000]) > 0.1);
                    assert!(peak(&replay.heard()[580_000..]) < f32::MIN_POSITIVE);
                }
            }
            let live = peak(&sound[580_000..]);
            let saved = peak(&file.mix[580_000..]);
            if live >= f32::MIN_POSITIVE || saved >= f32::MIN_POSITIVE {
                failures.push((block, delete, change, live, saved));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn a_past_attack_waits_for_its_turn_even_through_an_edit_on_another_track() {
    let mut failures = vec![];
    for block in BLOCKS {
        for change in [false, true] {
            let mut project = kick(vec![]);
            project.tracks[0].devices = vec![Device::new("bass", Settings::new())];
            project.tracks.push(Track::default());
            let (mut player, mut stage) = Player::live(
                project.song(RATE).unwrap(),
                rig(&project),
                setup(Which::Live),
            )
            .unwrap();
            let mut sound = vec![[0.0; 2]; 96_000];
            for (i, output) in sound.chunks_mut(block as usize).enumerate() {
                match i * block as usize {
                    32_768 => {
                        project.clips[0].notes.push(Note {
                            key: 60,
                            at: q(0, 1),
                            length: q(3, 1),
                            ..Note::default()
                        });
                        player.edit(project.song(RATE).unwrap()).unwrap();
                    }
                    49_152 if change => {
                        project.tracks[1]
                            .devices
                            .push(Device::new("drive", Settings::new()));
                        player.change(rig(&project)).unwrap();
                    }
                    _ => {}
                }
                player.keep_up().unwrap();
                stage.play(output);
            }
            assert_eq!(player.changed_at().is_some(), change);
            assert!(!player.is_changing());
            assert_eq!(player.refused(), None);
            assert_eq!(player.health(), engine::Health::default());
            if let Some((frame, value)) = sound.iter().enumerate().find(|(_, s)| s[0] != 0.0) {
                failures.push((block, change, frame, *value));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn a_replacement_rewound_before_the_retained_notes_keeps_a_spent_release() {
    let mut project = kick(vec![Note {
        key: 60,
        at: q(0, 1),
        length: q(10_000, 24_000),
        ..Note::default()
    }]);
    let bass = || Device::new("bass", Settings::new());
    project.tracks[0].devices = vec![bass()];
    // 4,320 chords of eight notes in 18 beats. At the first change this
    // exceeds the 65,536 retained messages without filling a block.
    project.clips.push(Clip {
        length: q(1, 1),
        notes: (0..240)
            .flat_map(|i| {
                (61..69).map(move |key| Note {
                    key,
                    at: q(i, 240),
                    length: q(1, 480),
                    ..Note::default()
                })
            })
            .collect(),
        ..Clip::default()
    });
    project.tracks[0].placements.push(Placement {
        clip: 1,
        at: q(4, 1),
        length: q(18, 1),
        ..Placement::default()
    });
    let block = 256;
    let song = project.song(RATE).unwrap();
    let (mut player, mut stage) = Player::live(song, rig(&project), setup(Which::Live)).unwrap();
    player
        .press(
            0,
            NORMAL,
            Some(Moment {
                sound: 0,
                margin: block + 96,
            }),
        )
        .unwrap();
    let mut sound = vec![[0.0; 2]; 1_179_648];
    let mut first = None;
    for (i, output) in sound.chunks_mut(block as usize).enumerate() {
        let frame = i * block as usize;
        if matches!(frame, 540_672 | 1_048_576) {
            project.tracks[0].devices = vec![bass()];
            player.change(rig(&project)).unwrap();
        }
        if frame == 655_360 {
            assert!(!player.is_changing());
            first = player.changed_at();
            assert!(first.is_some());
            project.clips[0].notes.clear();
            project.clips[1].notes.clear();
            player.edit(project.song(RATE).unwrap()).unwrap();
        }
        player.keep_up().unwrap();
        stage.play(output);
    }
    assert!(!player.is_changing());
    assert_eq!(player.refused(), None);
    assert_eq!(player.health(), engine::Health::default());
    assert!(player.changed_at() > first);
    let peak = |part: &[[f32; 2]]| part.iter().flatten().map(|x| x.abs()).fold(0.0, f32::max);
    assert!(peak(&sound[..10_000]) > 0.1);
    assert!(peak(&sound[655_360..1_048_576]) < f32::MIN_POSITIVE);
    let end = q(1_179_648, 24_000);
    let take = player.take(end).unwrap();
    let written = project.with_take(&take);
    let file = export(&take, rig(&written), end).unwrap();
    let live = peak(&sound[1_150_000..]);
    let saved = peak(&file.mix[1_150_000..]);
    assert!(
        live < f32::MIN_POSITIVE && saved < f32::MIN_POSITIVE,
        "live {live}, saved {saved}"
    );
}
