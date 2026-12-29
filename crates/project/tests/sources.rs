//! What a captured take keeps from each source.

use std::path::Path;

use model::{Cue, Performance};
use project::{Edit, Exact, Onto, Project, Reading, Row, Sound, Track};
use serde_json::{Value, json};
use timing::{Occurrence, Quarters};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// Its hash is its number.
fn sound(number: u8, name: &str, rate: u32, frames: u64) -> Sound {
    let hash = format!("{number:02x}").repeat(32);
    Sound::new(Path::new(name), hash, (rate, frames, 2))
}

/// Two tracks and a scene, at 120 beats in a minute.
fn empty() -> Project {
    Project {
        tracks: vec![Track::default(), Track::default()].into(),
        scenes: vec![Row::default()].into(),
        ..Project::default()
    }
}

fn add(project: &mut Project, sound: &Sound, onto: Onto) {
    let sound = Box::new(sound.clone());
    project.apply(&Edit::AddSound { sound, onto });
    project.song(48_000).expect("it can be played");
}

const SLOT: Onto = Onto::Slot { track: 1, row: 0 };

#[test]
fn a_launched_clip_follows_later_edits_and_a_new_overdub_keeps_its_pieces() {
    for play_key in [false, true] {
        let mut song = empty();
        add(&mut song, &sound(1, "A.wav", 48_000, 1_000_000), SLOT);
        song.clips[0].sounds[0]
            .unknown
            .insert("tag".into(), json!({"play":"keep"}));
        let first = song.clips[0].sounds[0].reading.sound.get();
        let model = song.song(48_000).unwrap();
        let mut performance = Performance::new(&model);
        performance
            .commit(&model, &song.scene(0).unwrap(), q(4, 1))
            .unwrap();
        let end = Occurrence::new(192_000);
        if play_key {
            performance.press(
                1,
                Occurrence::new(120_000),
                timing::Latency::ZERO,
                model::NoteEvent::on(60),
            );
        }
        let played = performance.play(&model, 1, end).unwrap().sounds;
        assert!(matches!(played[0].1, Cue::Sound{sound,..} if sound==first));
        let take = performance.take(&model, q(8, 1)).unwrap();
        add(
            &mut song,
            &sound(2, "B.wav", 48_000, 1_000_000),
            Onto::Clip(0),
        );
        let second = song.clips[0].sounds[0].reading.sound.get();
        assert_ne!(first, second);
        let written = song.with_take(&take);
        let reopen = Project::from_text(&written.to_text()).unwrap();
        let again = reopen.song(48_000).unwrap();
        let replay = Performance::new(&again)
            .play(&again, 1, end)
            .unwrap()
            .sounds;
        let kept: Vec<_> = reopen.heard_sounds().map(|s| s.name.as_str()).collect();
        if play_key {
            assert!(matches!(replay[0].1,Cue::Sound{sound,..} if sound==first));
            assert_eq!(kept.len(), 2);
            let part = reopen.tracks[1]
                .placements
                .iter()
                .find(|p| p.at == q(4, 1))
                .unwrap();
            let cut = &reopen.clips[part.clip as usize].sounds[0];
            assert_eq!(cut.unknown.get("tag"), Some(&json!({"play":"keep"})));
        } else {
            assert!(matches!(replay[0].1,Cue::Sound{sound,..} if sound==second));
            assert_eq!(kept.len(), 1);
        }
    }
}

fn overdub(project: &Project) -> model::Song {
    let model = project.song(48_000).expect("a playable project");
    let mut performance = Performance::new(&model);
    performance
        .commit(&model, &project.scene(0).expect("the first row"), q(4, 1))
        .expect("the row plays");
    performance.press(
        1,
        Occurrence::new(120_000),
        timing::Latency::ZERO,
        model::NoteEvent::on(60),
    );
    performance
        .play(&model, 1, Occurrence::new(192_000))
        .expect("to the end");
    performance.take(&model, q(8, 1)).expect("one bar")
}

fn marked(key: u8, at: i64, tag: &str) -> project::Note {
    let mut unknown = serde_json::Map::new();
    unknown.insert("extra".into(), json!(tag));
    project::Note {
        key,
        at: q(at, 1),
        length: q(1, 2),
        extra: project::NoteExtra::with_fields(unknown),
        ..project::Note::default()
    }
}

#[test]
fn an_overdub_keeps_extras_on_the_right_repeated_note_and_cut_after_sorting() {
    let mut p = empty();
    add(&mut p, &sound(1, "A.wav", 96_000, 1_000_000), SLOT);
    let clip = &mut p.clips[0];
    clip.length = q(2, 1);
    clip.notes = vec![marked(74, 1, "b"), marked(75, 0, "a"), marked(66, 1, "c")];
    let first = clip.sounds[0].clone();
    let cut = |at, frame, word| {
        let mut cut = project::Cut {
            reading: Reading {
                from: Exact::whole(frame),
                ..first.reading.clone()
            },
            at: q(at, 1),
            ..first.clone()
        };
        cut.unknown.insert("tag".into(), json!(word));
        cut
    };
    clip.sounds = vec![cut(1, 12345, "late"), cut(0, 12346, "early")];
    let take = overdub(&p);
    p.clips[0].notes.clear();
    p.clips[0].sounds[0].unknown.clear();
    let saved = p.with_take(&take).to_text();
    let written = Project::from_text(&saved).unwrap();
    let captured = &written.clips[1];
    assert_eq!(captured.notes.len(), 7);
    for note in &captured.notes {
        if note.key == 60 {
            assert!(note.unknown().is_none());
            continue;
        }
        let expected = match note.key {
            74 => "b",
            75 => "a",
            66 => "c",
            _ => panic!("an extra note"),
        };
        assert_eq!(note.unknown().unwrap().get("extra"), Some(&json!(expected)));
    }
    let heard = captured
        .sounds
        .iter()
        .map(|c| (c.at, c.reading.from, c.unknown["tag"].as_str().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(
        heard,
        [
            (q(0, 1), Exact::whole(12346), "early"),
            (q(1, 1), Exact::whole(12345), "late"),
            (q(2, 1), Exact::whole(12346), "early"),
            (q(3, 1), Exact::whole(12345), "late")
        ]
    );
}

#[test]
fn a_new_key_press_does_not_inherit_fields_from_the_note_it_cuts_short() {
    let mut p = empty();
    add(&mut p, &sound(1, "A.wav", 48_000, 1_000_000), SLOT);
    let mut old = marked(60, 0, "original");
    old.length = q(3, 1);
    p.clips[0].notes = vec![old];
    let saved = p.with_take(&overdub(&p));
    let notes = &saved.clips[1].notes;
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].length, q(1, 1));
    assert_eq!(notes[0].unknown(), p.clips[0].notes[0].unknown());
    assert!(notes[1].unknown().is_none());
}

#[test]
fn a_short_sound_cannot_expand_its_unknown_fields_without_a_bound() {
    let mut p = empty();
    add(&mut p, &sound(1, "A.wav", 48_000, 1_000_000), SLOT);
    let clip = &mut p.clips[0];
    clip.length = q(1, 64);
    // 256 turns, each with more than 1,024 fields.
    clip.sounds[0]
        .unknown
        .insert("later".into(), json!(vec![1; 1025]));
    let take = overdub(&p);
    assert!(
        p.with_take(&take) == p,
        "a refusal must leave the project whole"
    );
}

#[test]
fn an_overdub_repeats_a_reversed_cut_without_losing_its_phase_or_file_anchor() {
    use project::SoundChange;
    let mut song = empty();
    add(&mut song, &sound(1, "A.wav", 96_000, 1_000_000), SLOT);
    song.clips[0].length = q(2, 1);
    let cut = &mut song.clips[0].sounds[0];
    cut.reading.from = Exact::whole(5);
    cut.offset = q(1, 4);
    for change in [SoundChange::Reverse, SoundChange::FadeOut(40)] {
        let edit = song.edit_sound(0, None, 48_000, change).unwrap();
        song.apply(&edit);
    }
    let cut = &mut song.clips[0].sounds[0];
    cut.reading
        .unknown
        .insert("curve".into(), json!({"slope":4}));
    // Its places are said in frames of the file, and it repeats with the same ones.
    let settings: Value = serde_json::from_str(&song.to_text()).unwrap();
    let settings = settings["clips"][0]["sounds"][0]["reading"].clone();
    assert_eq!(settings["from"], "12005");
    assert_eq!(settings["curve"], json!({"slope":4}));
    let take = overdub(&song);
    let project = song.with_take(&take);
    let written: Value = serde_json::from_str(&project.to_text()).unwrap();
    let reopen = Project::from_text(&project.to_text()).unwrap();
    let p = reopen.tracks[1]
        .placements
        .iter()
        .find(|p| p.at == q(4, 1))
        .unwrap();
    let cuts = &reopen.clips[p.clip as usize].sounds;
    assert_eq!(cuts.len(), 2);
    let written = &written["clips"][p.clip as usize]["sounds"];
    for (index, cut) in cuts.iter().enumerate() {
        assert_eq!(cut.at, if index == 0 { q(0, 1) } else { q(2, 1) });
        assert_eq!(written[index]["reading"], settings);
        let piece = reopen.cut(cut, 48_000).unwrap();
        assert_eq!(piece.offset, q(0, 1));
        let window = piece.window.unwrap();
        assert_eq!(
            (window.first, window.end, window.reverse, window.fade_out),
            (6_003, 54_003, true, 40)
        );
    }
}

#[test]
fn repeated_fields_inside_windows_count_toward_the_same_limit_as_notes_and_cuts() {
    let mut p = empty();
    add(&mut p, &sound(1, "A.wav", 48_000, 1_000_000), SLOT);
    p.clips[0].length = q(1, 64);
    let change = p
        .edit_sound(0, None, 48_000, project::SoundChange::Reverse)
        .unwrap();
    p.apply(&change);
    p.clips[0].sounds[0]
        .reading
        .unknown
        .insert("wave".into(), json!(vec![0; 1_025]));
    let take = overdub(&p);
    p.try_with_recorded(&take, &std::collections::HashMap::new())
        .expect_err("one shared budget");
}

#[test]
fn removing_an_import_cannot_turn_an_audible_take_into_an_empty_clip() {
    for play_key in [false, true] {
        let before = empty();
        let mut song = before.clone();
        add(&mut song, &sound(1, "A.wav", 48_000, 1_000_000), SLOT);
        let first = song.sounds[0].id.get();
        let end = Occurrence::new(192_000);
        let model = song.song(48_000).unwrap();
        let mut live = Performance::new(&model);
        live.commit(&model, &song.scene(0).unwrap(), q(4, 1))
            .unwrap();
        if play_key {
            live.press(
                1,
                Occurrence::new(120_000),
                timing::Latency::ZERO,
                model::NoteEvent::on(60),
            );
        }
        let played = live.play(&model, 1, end).unwrap();
        assert!(
            matches!(played.sounds[0],(at,Cue::Sound{sound,..}) if at.get()==96000 && sound==first)
        );
        let take = live.take(&model, q(8, 1)).unwrap();
        let recordings = std::collections::HashMap::new();
        let problem = before
            .try_with_recorded(&take, &recordings)
            .expect_err("the file is missing");
        assert!(problem.contains("Undo"), "{problem}");
        let written = song.try_with_recorded(&take, &recordings).unwrap();
        let reopened = Project::from_text(&written.to_text()).unwrap();
        let recovered = reopened.song(48_000).unwrap();
        let heard = Performance::new(&recovered)
            .play(&recovered, 1, end)
            .unwrap();
        assert!(
            matches!(heard.sounds.first(),Some((at,Cue::Sound{sound,..})) if at.get()==96_000 && *sound==first)
        );
        assert_eq!(heard.sounds, played.sounds);
    }
}

#[test]
fn an_overdub_needs_both_originals_and_the_map_of_the_fading_sound() {
    use project::{Anchor, BeatMap, Crossfade};
    let before = empty();
    let mut song = before.clone();
    add(&mut song, &sound(1, "A.wav", 48_000, 1_000_000), SLOT);
    let old = sound(2, "B.wav", 48_000, 1_000_000);
    let map = BeatMap {
        rate: 48_000,
        points: vec![Anchor::new(q(0, 1), 0), Anchor::new(q(4, 1), 96_000)],
        ..BeatMap::default()
    };
    let mut earlier = Reading::new(old.id, 0);
    earlier.map = Some(map.id);
    earlier.to = Some(Exact::whole(4));
    let cut = &mut song.clips[0].sounds[0];
    cut.reading.fade_in = Exact::new(1, 480).unwrap();
    cut.crossfade = Some(Box::new(Crossfade {
        reading: earlier,
        before: q(1, 1),
        unknown: serde_json::Map::new(),
    }));
    song.sounds.push(old.clone());
    song.maps.push(map.clone());
    let take = overdub(&song);
    let recordings = std::collections::HashMap::new();
    song.sounds.push(sound(3, "other.wav", 48_000, 1_000_000));
    song.maps.push(BeatMap {
        id: project::Id::new(),
        ..map.clone()
    });
    let kept = before.capture_from(&song, &take, &recordings).unwrap();
    assert_eq!(kept.sounds.len(), 2);
    assert_eq!(kept.maps.len(), 1);
    assert_eq!(kept.maps[0].id, map.id);
    assert_eq!(kept.scenes, before.scenes);
    let reopened = Project::from_text(&kept.to_text()).unwrap();
    let notes = reopened.song(48_000).unwrap();
    let made = notes.clip(notes.track(1)[0].clip).unwrap();
    let join = made.cuts()[0].crossfade.as_ref().unwrap();
    assert_eq!(join.sound, old.id.get());
    assert!(join.follow.is_some());
    // Leave every reference in the source clip intact. Neither a silent
    // cut nor a join with its tail missing is a successful Capture.
    for remove_map in [true, false] {
        let mut missing = song.clone();
        if remove_map {
            missing.maps.remove(0);
        } else {
            missing.sounds.remove(1);
        }
        let problem = missing
            .try_with_recorded(&take, &recordings)
            .expect_err("outgoing file or clock missing");
        assert!(problem.contains("Undo"), "{problem}");
    }
}

#[test]
fn both_sides_of_a_crossfade_count_towards_the_take_warning() {
    let mut p = empty();
    add(&mut p, &sound(1, "a.wav", 48_000, 1_000_000), SLOT);
    let clip = &mut p.clips[0];
    clip.length = q(4, 1);
    let mut uncertain = marked(63, 1, "draw");
    uncertain.chance = 500;
    clip.notes = vec![uncertain, marked(66, 2, "keep")];
    let cut = &mut clip.sounds[0];
    let mut other = cut.reading.clone();
    other.unknown.insert("out".into(), json!(vec![false; 400]));
    cut.reading
        .unknown
        .insert("in".into(), json!(vec![true; 400]));
    cut.reading.fade_in = Exact::new(1, 480).unwrap();
    cut.crossfade = Some(Box::new(project::Crossfade {
        reading: other,
        before: q(1, 1),
        unknown: serde_json::Map::new(),
    }));
    let p = Project::from_text(&p.to_text()).unwrap();
    let song = p.song(48_000).unwrap();
    let mut live = Performance::new(&song);
    live.commit(&song, &p.scene(0).unwrap(), Quarters::ZERO)
        .unwrap();
    // The two arrays alone require 800 units per turn. Including the
    // serialized bytes and the other fields each full turn costs under 950.
    for (bars, warn) in [(200, false), (250, true)] {
        let take = live.take(&song, q(4 * bars, 1)).unwrap();
        assert!(!take.near_take_limit());
        let saved = p
            .take_checkpoint(&take, &std::collections::HashMap::new())
            .unwrap();
        assert_eq!(saved.near_limit, warn);
        let again = Project::from_text(&saved.project.to_text()).unwrap();
        let last = again.tracks[1].placements.last().unwrap();
        let cut = &again.clips[last.clip as usize].sounds[0];
        assert_eq!(cut.reading.unknown["in"], json!(vec![true; 400]));
        let join = cut.crossfade.as_ref().unwrap();
        assert_eq!(join.reading.unknown["out"], json!(vec![false; 400]));
    }
    let take = live.take(&song, q(4 * 330, 1)).unwrap();
    assert!(!take.near_take_limit());
    let why = p
        .take_checkpoint(&take, &std::collections::HashMap::new())
        .unwrap_err();
    assert_eq!(
        why,
        "Capture would repeat too many extra fields on notes or sounds."
    );
}
