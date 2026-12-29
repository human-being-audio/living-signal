//! Crop leaves the turn that was heard in an independent clip.
use std::path::Path;

use model::{Cue, NoteEvent, Performance, SoundWindow};
use project::{
    Clip, Cut, Exact, History, Id, Note, Placement, Project, Reading, Row, Slot, Sound, TempoPoint,
    Track,
};
use serde_json::{Value, json};
use timing::{Occurrence, Quarters};
use touch::{Tuning, Velocity};

const fn beat(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a fraction")
}

fn piece(at: u32, length: u32, offset: u32, continues: bool) -> Placement {
    Placement {
        at: beat(at),
        length: beat(length),
        offset: beat(offset),
        continues,
        ..Placement::default()
    }
}

fn mixed() -> Project {
    let file = Sound::new(Path::new("Room.wav"), "ab".repeat(32), (48_000, 400_000, 2));
    let cut = Cut {
        reading: Reading {
            sound: file.id,
            from: Exact::whole(23),
            to: Some(Exact::whole(180_023)),
            backwards: true,
            fade_in: Exact::new(4, 3).expect("a time"),
            fade_out: Exact::new(3, 2).expect("a time"),
            unknown: [("mode".into(), json!("equal"))].into_iter().collect(),
            ..Reading::default()
        },
        offset: q(1, 4),
        unknown: [("tag".into(), json!(23))].into_iter().collect(),
        ..Cut::default()
    };
    let note = Note {
        chance: 1000,
        rolls_as: None,
        number: 0,
        at: q(1, 2),
        length: beat(2),
        key: 60,
        velocity: Velocity::new(30_000),
        release: Velocity::new(20_000),
        tuning: Tuning::new(-777),
        press_order: std::num::NonZeroU16::new(4),
        release_order: std::num::NonZeroU16::new(7),
        extra: project::NoteExtra::with_fields(
            [("color".into(), json!("green"))].into_iter().collect(),
        ),
    };
    let clip = Clip {
        name: "Mixed".to_owned(),
        length: beat(4),
        notes: vec![note],
        sounds: vec![cut],
        unknown: [("part".into(), json!("A"))].into_iter().collect(),
        ..Clip::default()
    };
    let track = Track {
        // A split inside a held note, a cycle boundary and two cropped ends.
        placements: vec![
            piece(4, 2, 0, true),
            piece(1, 1, 1, false),
            piece(2, 2, 2, true),
        ],
        ..Track::default()
    };
    let song = Project {
        clips: vec![clip].into(),
        tracks: vec![track].into(),
        sounds: vec![file].into(),
        scenes: vec![Row {
            slots: vec![Slot::Clip(0)],
            ..Row::default()
        }]
        .into(),
        tempos: vec![TempoPoint {
            at: beat(2),
            speed: beat(60),
            ramp: false,
        }],
        ..Project::default()
    };
    let mut text: Value = serde_json::from_str(&song.to_text()).expect("a song");
    text["tracks"][0]["placements"][1]["anchor"] = json!(9);
    Project::from_text(&text.to_string()).expect("a mixed track")
}

fn selected(p: &Project) -> Vec<(usize, Placement)> {
    p.tracks[0]
        .placements
        .iter()
        .copied()
        .map(|p| (0, p))
        .collect()
}

fn check_performance(song: &Project) {
    let sound = song.sounds[0].id.get();
    let song = song.song(48_000).expect("a playable song");
    let mut p = Performance::new(&song);
    let on = NoteEvent::On {
        key: 60,
        velocity: Velocity::new(30_000),
        tuning: Tuning::new(-777),
    };
    let off = NoteEvent::Off {
        key: 60,
        velocity: Velocity::new(20_000),
    };
    let at = Occurrence::new;
    let cue = |age| Cue::Window {
        sound,
        window: SoundWindow {
            gain: model::ClipGain::UNITY,
            map_rate: None,
            original: None,
            first: 23,
            end: 180_023,
            reverse: true,
            fade_in: 64_000,
            fade_out: 72_000,
        },
        at: age,
        begins: false,
    };
    // 24,000 frames per quarter before beat two, 48,000 afterwards.
    // At quarter one the skipped 5/4 quarters take 30,000 frames.
    // At quarter four only 1/4 quarter is skipped, now 12,000 frames.
    let mut notes = vec![];
    let mut sounds = vec![];
    for end in [24_000, 48_000, 48_001, 144_000, 240_001] {
        let heard = p.play(&song, 0, at(end)).expect("all frames fit");
        notes.extend(heard.notes);
        sounds.extend(heard.sounds);
    }
    assert_eq!(
        notes,
        [
            (at(24_000), on),
            (at(72_000), off),
            (at(168_000), on),
            (at(240_000), off)
        ]
    );
    assert_eq!(
        sounds,
        [
            (at(24_000), cue(30_000)),
            (at(144_000), cue(12_000)),
            (at(240_000), Cue::Silence)
        ]
    );
}

#[test]
fn the_original_performance_has_the_expected_frames() {
    check_performance(&mixed());
}

#[test]
fn cropping_the_whole_run_keeps_all_its_splits_and_each_phase_of_the_window() {
    let before = mixed();
    let edit = before.crop(&selected(&before)).unwrap();
    assert_eq!(edit.name(), "Crop to selection");
    let mut history = History::new(before.clone());
    history.edit(edit.name(), |p| p.apply(&edit));
    let p = history.now();
    let saved = p.to_text();
    assert_eq!(p.scenes, before.scenes);
    assert_eq!(p.sounds, before.sounds);
    assert_eq!(p.clips.len(), 2);
    assert_eq!(p.clips[0], before.clips[0]);
    let copy = &p.clips[1];
    let source = &before.clips[0];
    assert_ne!(copy.id, source.id);
    assert_eq!(copy.name, source.name);
    assert_eq!(copy.unknown, source.unknown);
    assert_eq!(copy.length, beat(5));
    assert_eq!(copy.notes.len(), 2);
    for (n, (at, length)) in copy
        .notes
        .iter()
        .zip([(beat(0), q(3, 2)), (q(7, 2), q(3, 2))])
    {
        assert_eq!(
            *n,
            Note {
                at,
                length,
                ..source.notes[0].clone()
            }
        );
    }
    assert_eq!(copy.sounds.len(), 2);
    // The window begins a quarter into the sound, and a file only says how far into the
    // window a cut is.
    for (cut, (at, length, offset)) in copy.sounds.iter().zip([(0, 3, q(5, 4)), (3, 2, q(1, 4))]) {
        assert_eq!(
            *cut,
            Cut {
                at: beat(at),
                length: Some(beat(length)),
                offset,
                ..source.sounds[0].clone()
            }
        );
    }
    for (old, new) in before.tracks[0]
        .placements
        .iter()
        .zip(&p.tracks[0].placements)
    {
        assert_eq!(old.id, new.id);
        assert_eq!(
            *new,
            Placement {
                clip: 1,
                offset: old.at.minus(beat(1)).unwrap(),
                ..*old
            }
        );
    }
    let text: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(text["tracks"][0]["placements"][1]["anchor"], 9);
    check_performance(p);
    let again = Project::from_text(&saved).unwrap();
    assert_eq!(again.to_text(), saved);
    check_performance(&again);
    assert!(history.undo());
    assert_eq!(history.now().to_text(), before.to_text());
    assert!(!history.undo());
    assert!(history.redo());
    assert_eq!(history.now().to_text(), saved);
}

#[test]
fn a_crop_during_a_held_note_only_finishes_that_note() {
    let original = mixed();
    let before = original.song(48_000).unwrap();
    let mut player = Performance::new(&before);
    let at = Occurrence::new;
    let head = player.play(&before, 0, at(48_000)).unwrap();
    assert_eq!(head.notes.len(), 1);
    let mut p = original.clone();
    p.apply(&original.crop(&selected(&original)).unwrap());
    let after = p.song(48_000).unwrap();
    player.follow(&before, &after, at(48_000)).unwrap();
    let tail = player.play(&after, 0, at(144_000)).unwrap();
    assert_eq!(tail.sounds, []);
    assert_eq!(
        tail.notes,
        [(
            at(72_000),
            NoteEvent::Off {
                key: 60,
                velocity: Velocity::new(20_000)
            }
        )]
    );
}

#[test]
fn each_run_gets_one_new_source_and_two_legacy_attacks_stay_separate() {
    let mut p = mixed();
    // An older pair of placements touches in phase without a join.
    let other = Track {
        placements: vec![piece(0, 2, 0, false), piece(2, 2, 2, false)],
        ..Track::default()
    };
    p.tracks.push(other);
    p.scenes[0].slots.push(Slot::Empty);
    let mut all = selected(&p);
    all.extend(p.tracks[1].placements.iter().copied().map(|pl| (1, pl)));
    all.reverse();
    p.apply(&p.crop(&all).unwrap());
    let original = p.clips[0].id;
    let a = p.tracks[0].placements[0].clip;
    let b = p.tracks[1].placements[0].clip;
    let c = p.tracks[1].placements[1].clip;
    assert_eq!([a, b, c], [1, 2, 3]);
    assert_eq!(p.clips.len(), 4);
    let song = p.song(48_000).unwrap();
    let notes = Performance::new(&song)
        .play(&song, 1, Occurrence::new(144_001))
        .unwrap()
        .notes;
    let edges = notes
        .iter()
        .map(|(frame, event)| (frame.get(), matches!(event, NoteEvent::On { .. })))
        .collect::<Vec<_>>();
    assert_eq!(
        edges,
        [
            (12_000, true),
            (48_000, false),
            (48_000, true),
            (72_000, false)
        ]
    );
    assert!(
        p.crop(&selected(&p)).is_err(),
        "the whole run now plays once from zero"
    );
    p.clips[2].notes.clear();
    assert_eq!(p.clips[0].id, original);
    assert_eq!(p.clips[0].notes.len(), 1);
    assert_eq!(p.clips[3].notes.len(), 1);
}

#[test]
fn partial_runs_stale_previews_and_one_bad_destination_change_nothing() {
    let mut p = mixed();
    for bits in 0..7 {
        let part = selected(&p)
            .into_iter()
            .enumerate()
            .filter(|(i, _)| bits & (1 << i) != 0)
            .map(|(_, entry)| entry)
            .collect::<Vec<_>>();
        assert!(p.crop(&part).is_err(), "incomplete run {bits}");
    }
    let edit = p.crop(&selected(&p)).unwrap();
    for n in 0..4 {
        let mut changed = p.clone();
        match n {
            0 => changed.tracks[0].placements[0].id = Id::new(),
            1 => changed.tracks[0].placements[0].continues = false,
            2 => changed.clips[0].sounds.clear(),
            _ => changed.tracks[0].id = Id::new(),
        }
        let before = changed.to_text();
        let mut h = History::new(changed);
        h.edit(edit.name(), |p| p.apply(&edit));
        assert_eq!(h.now().to_text(), before);
        assert!(!h.undo());
    }
    let tiny = Placement {
        length: q(1, 128),
        ..piece(0, 1, 0, false)
    };
    p.tracks.push(Track {
        placements: vec![tiny],
        ..Track::default()
    });
    let mut all = selected(&p);
    all.push((1, tiny));
    p.crop(&all)
        .expect_err("one destination would be shorter than a clip");
    assert_eq!(p.clips.len(), 1);
}

#[test]
fn excessive_repeats_and_inexact_age_are_refused_before_publication() {
    let mut p = mixed();
    p.tracks[0].placements = vec![piece(0, 2_000_000, 0, false)];
    p.crop(&selected(&p)).expect_err("too many repeats");
    let delta = Quarters::from_ratio(1, 3_i128.pow(42)).unwrap();
    let hidden = Quarters::from_ratio(1, 1_i128 << 80).unwrap();
    let cut = &mut p.clips[0].sounds[0];
    cut.offset = hidden;
    p.tracks[0].placements = vec![Placement {
        offset: delta,
        ..piece(0, 1, 0, false)
    }];
    p.crop(&selected(&p))
        .expect_err("each offset fits but their sum does not");
}

/// A sixth of a quarter is exactly 4,000 frames here. A four-quarter
/// cycle has 24 such steps and the note occupies [3,15). Try every phase
/// and every length up through two turns, split at each individual step.
#[test]
fn every_sixth_across_two_turns_has_the_expected_attacks_releases_and_cues() {
    let mut template = mixed();
    template.tempos.clear();
    let cut = &mut template.clips[0].sounds[0];
    cut.reading = Reading {
        unknown: cut.reading.unknown.clone(),
        ..Reading::new(cut.reading.sound, 7)
    };
    cut.offset = beat(0);
    let sound = cut.reading.sound.get();
    for phase in 0..24 {
        for length in 1..=48 {
            let mut p = template.clone();
            p.tracks[0].placements = (0..length)
                .rev()
                .map(|step| Placement {
                    at: q(step, 6),
                    length: q(1, 6),
                    offset: q((phase + step) % 24, 6),
                    continues: step != 0,
                    ..Placement::default()
                })
                .collect();
            p.apply(&p.crop(&selected(&p)).unwrap());
            let frame = |step| Occurrence::new(step * 4_000);
            let mut expected = vec![];
            let mut cues = vec![];
            for base in [0, 24, 48] {
                let end = phase + length;
                if base >= end {
                    break;
                }
                let elapsed = (phase - base).max(0);
                cues.push((
                    frame((base - phase).max(0)),
                    Cue::Sound {
                        sound,
                        at: 7 + 4_000 * elapsed,
                        begins: elapsed == 0,
                    },
                ));
                let on = phase.max(base + 3);
                let off = end.min(base + 15);
                if on < off {
                    expected.push((
                        frame(on - phase),
                        NoteEvent::On {
                            key: 60,
                            velocity: Velocity::new(30_000),
                            tuning: Tuning::new(-777),
                        },
                    ));
                    expected.push((
                        frame(off - phase),
                        NoteEvent::Off {
                            key: 60,
                            velocity: Velocity::new(20_000),
                        },
                    ));
                }
            }
            cues.push((frame(length), Cue::Silence));
            let song = p.song(48_000).unwrap();
            assert_eq!(song.track(0).len(), 1);
            let heard = Performance::new(&song)
                .play(&song, 0, Occurrence::new(192_001))
                .unwrap();
            assert_eq!(heard.notes, expected, "phase {phase}, length {length}");
            assert_eq!(heard.sounds, cues, "phase {phase}, length {length}");
        }
    }
}

#[test]
fn a_loop_returns_to_the_current_position_in_the_original_envelope() {
    let tempo = timing::Loop::new(beat(2), beat(4)).unwrap();
    let original = mixed();
    let mut after = original.clone();
    after.apply(&original.crop(&selected(&original)).unwrap());
    for p in [original, after] {
        let s = p.song(48_000).unwrap();
        let mut performance = Performance::new(&s).in_loop(tempo).unwrap();
        let heard = performance.play(&s, 0, Occurrence::new(340_000)).unwrap();
        let starts: Vec<_> = heard
            .sounds
            .iter()
            .map(|(frame, cue)| {
                let Cue::Window { at, .. } = cue else {
                    unreachable!()
                };
                (frame.get(), *at)
            })
            .collect();
        assert_eq!(
            starts,
            [
                (24_000, 30_000),
                (144_000, 54_000),
                (240_000, 54_000),
                (336_000, 54_000)
            ]
        );
        let notes: Vec<_> = heard
            .notes
            .iter()
            .map(|(o, n)| (o.get(), matches!(n, NoteEvent::On { .. })))
            .collect();
        assert_eq!(
            notes,
            [
                (24_000, true),
                (72_000, false),
                (144_000, true),
                (168_000, false),
                (240_000, true),
                (264_000, false),
                (336_000, true)
            ]
        );
    }
}
