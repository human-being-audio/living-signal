//! Recording dry audio cannot make a held key attack again.
use std::{collections::HashMap, path::Path};

use super::{BEAT, Band, Player, RATE, Setup, Which, between, q};
use model::{NoteEvent, Performance, Song};
use project::{Clip, Cut, Device, Exact, Note, Project, Reading, Recorded, Settings};
use serde_json::json;
use sound::Sound;
use timing::Occurrence;

const TAPE: u64 = 777;
const LENGTH: usize = 12 * BEAT;

fn keys() -> Band {
    let mut band = Band::new(1, vec![]);
    band.project.clips.push(Clip {
        length: q(12, 1),
        notes: vec![Note {
            key: 60,
            at: q(3, 1),
            length: q(6, 1),
            ..Note::default()
        }],
        ..Clip::default()
    });
    band.place(0, 0, q(0, 1), q(12, 1));
    band
}

fn capture(band: &Band) -> [Song; 2] {
    let song = band.project.song(RATE).expect("the song plays");
    let setup = Setup {
        ahead: 2400,
        warm_up: Some(480_000),
        engine: Which::Live,
        ..Setup::default()
    };
    let (mut player, mut stage) = Player::live(song, band.rig(), setup).expect("one instrument");
    for block in 0..1125 {
        player.keep_up().expect("on time");
        if block == 450 {
            player.record(0, TAPE).expect("the input starts");
        }
        if block == 700 {
            player.end_recording(0).expect("the input ends");
        }
        stage.play(&mut [[0.; 2]; 256]);
    }
    assert_eq!(player.health(), engine::Health::default());
    [
        player.take(q(12, 1)).expect("one pass"),
        player.capture(q(12, 1)).expect("the whole performance"),
    ]
}

fn reopen(band: &Band, take: &Song) -> Band {
    let audio = project::Sound::new(Path::new("Room.wav"), "55".repeat(32), (RATE, 288_000, 2));
    let recording = (audio.id, Sound::new(RATE, vec![[0.0; 2]; LENGTH]));
    let recordings = HashMap::from([(
        TAPE,
        Recorded {
            sound: audio,
            first: 0,
        },
    )]);
    let saved = band
        .project
        .try_with_recorded(take, &recordings)
        .expect("a recorded take");
    let project = Project::from_text(&saved.to_text()).expect("the take reopens");
    let mut sounds = band.sounds.clone();
    sounds.push(recording);
    Band { project, sounds }
}

fn events(song: &Song, block: i64) -> Vec<(i64, NoteEvent)> {
    let mut live = Performance::new(song);
    let mut events = vec![];
    for i in 1..=288_000 / block + 1 {
        let message = live
            .play(song, 0, Occurrence::new(i * block))
            .expect("the next block");
        events.extend(
            message
                .notes
                .into_iter()
                .map(|(at, event)| (at.get(), event)),
        );
    }
    events
}

#[test]
fn a_take_keeps_the_original_attack_and_release_across_both_sides_of_the_recording() {
    let band = keys();
    let expected = [(72_000, NoteEvent::on(60)), (216_000, NoteEvent::off(60))];
    for take in capture(&band) {
        let saved = reopen(&band, &take);
        let song = saved.project.song(RATE).unwrap();
        for block in [32, 64, 128, 256, 512, 1024] {
            assert_eq!(events(&take, block), expected);
            assert_eq!(events(&song, block), expected);
        }
    }
}

#[test]
fn a_silent_tape_never_adds_a_kick_on_either_bar_line() {
    let mut band = keys();
    band.project.tracks[0]
        .devices
        .push(Device::new("kick", Settings::new()));
    for take in capture(&band) {
        let saved = reopen(&band, &take);
        let check = |heard: &[[f32; 2]]| {
            assert_eq!(heard[72_000], [0.7; 2]);
            // The key is still down. By the third bar its kick has died away.
            assert_eq!(heard[192_000], [0.0; 2]);
        };
        for engine in [Which::Live, Which::Reference] {
            check(&saved.heard(engine, None, LENGTH));
        }
        let song = saved.project.song(RATE).unwrap();
        let output = headless::export(&song, saved.rig(), q(12, 1)).unwrap();
        check(&output.mix);
        check(&output.stems[0]);
    }
}

#[test]
fn the_larger_clip_replaces_only_the_recorded_bar_of_the_old_file() {
    let mut band = keys();
    let old = project::Sound::new(Path::new("Old.wav"), "88".repeat(32), (RATE, 300_000, 2));
    let id = old.id;
    band.project.sounds.push(old);
    band.sounds
        .push((id, Sound::new(RATE, vec![[0.125, -0.25]; 300_000])));
    let mut cut = Cut {
        reading: Reading {
            backwards: true,
            ..between(id, 1_234, 289_234)
        },
        ..Cut::default()
    };
    cut.unknown.insert("future".into(), json!("source"));
    band.project.clips[0].sounds.push(cut);
    for take in capture(&band) {
        let saved = reopen(&band, &take);
        let line = &saved.project.tracks[0].placements;
        assert_eq!(line.len(), 1);
        let clip = &saved.project.clips[line[0].clip as usize];
        assert_eq!(clip.notes.len(), 1);
        let mut cuts: Vec<_> = clip.sounds.iter().collect();
        cuts.sort_by_key(|cut| cut.at);
        assert_eq!(cuts.len(), 3);
        for (i, old_at) in [(0, 0), (2, 8)] {
            let old = cuts[i];
            assert_eq!(old.reading.sound, id);
            assert_eq!(old.at, q(old_at, 1));
            assert_eq!(old.offset, q(old_at, 1));
            assert_eq!(old.reading.from, Exact::whole(1_234));
            assert_eq!(old.length, Some(q(4, 1)));
            assert!(old.reading.backwards);
            assert_eq!(old.unknown["future"], "source");
        }
        assert_ne!(cuts[1].reading.sound, id);
        assert_eq!(cuts[1].reading.from, Exact::whole(96_000));
        assert_eq!(cuts[1].at, q(4, 1));
        assert_eq!(cuts[1].length, Some(q(4, 1)));
        let heard = saved.heard(Which::Live, None, LENGTH);
        for at in [72_000, 95_999, 192_064, 216_000] {
            assert_eq!(heard[at], [0.125, -0.25]);
        }
        for at in [96_064, 120_000, 191_999] {
            assert_eq!(heard[at], [0.0; 2]);
        }
    }
}
