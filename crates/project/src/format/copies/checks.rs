use serde_json::{Value, json};
use timing::Quarters;
use touch::Velocity;

use super::super::Document;
use crate::{Chord, Clip, Hit, Id, Note, Project};

fn bar(id: u64) -> Clip {
    Clip {
        id: Id::numbered(id),
        length: Quarters::whole(4),
        notes: vec![Note {
            number: 7,
            key: 60,
            length: Quarters::whole(1),
            ..Note::default()
        }],
        ..Clip::default()
    }
    .numbered()
}

fn record() -> Value {
    let song = Project {
        clips: (11..15).map(bar).collect(),
        ..Project::default()
    };
    serde_json::to_value(Document::<true>(&song)).expect("a checkpoint")
}

#[test]
fn private_copies_can_precede_the_original_and_edit_separately_after_recovery() {
    let mut stored = record();
    assert_eq!(stored["needs"], json!(["note-copies"]));
    assert_eq!(stored["clips"][1]["notes"], "000000000000000b");
    stored["clips"].as_array_mut().unwrap().reverse();
    let mut p = Project::from_text(&stored.to_string()).unwrap();
    let hit = Hit {
        clip: p.clips[0].id,
        note: p.clips[0].notes[0].clone(),
    };
    let edit = p.chord(&[hit], Chord::Delete).unwrap();
    p.apply(&edit);
    assert_eq!(p.clips[0].notes, []);
    for i in 1..4 {
        assert_eq!(p.clips[i].notes[0].number, 7);
    }
    let saved = p.to_text();
    let written: Value = serde_json::from_str(&saved).unwrap();
    assert!(
        written["clips"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["notes"].is_array())
    );
    assert!(!saved.contains("note-copies"));
    assert_eq!(Project::from_text(&saved).unwrap(), p);
}

#[test]
fn even_a_number_or_a_release_distinguishes_two_patterns() {
    let mut p = Project {
        clips: (11..17).map(bar).collect(),
        ..Project::default()
    };
    p.clips[1].notes[0].number = 8;
    p.clips[2].notes[0].release = Velocity::new(1);
    p.clips[3].notes[0].chance = 500;
    p.clips[4].notes[0].chance = 500;
    p.clips[5].notes[0].press_order = std::num::NonZeroU16::new(3);
    let checkpoint = serde_json::to_value(Document::<true>(&p)).unwrap();
    assert!(
        checkpoint["clips"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["notes"].is_array())
    );
    let read = Project::from_text(&checkpoint.to_string()).unwrap();
    assert_eq!(read.clips[1].notes[0].number, 8);
    assert_eq!(read.clips[2].notes[0].release, Velocity::new(1));
}

#[test]
fn an_id_in_an_ordinary_song_is_damage_even_if_it_points_at_real_notes() {
    let mut song = record();
    song["needs"] = json!([]);
    let text = song.to_string();
    Project::from_text(&text).unwrap_err();
    let opened = Project::read(&text).unwrap();
    assert_eq!(opened.mended.len(), 3);
    assert_eq!(opened.mended[0], "notes in clip 2 that can't be read");
    assert_eq!(opened.project.clips[0].notes.len(), 1);
    assert_eq!(opened.project.clips.len(), 4);
    assert!(
        opened
            .project
            .clips
            .iter()
            .skip(1)
            .all(|c| c.notes.is_empty())
    );
}

#[test]
fn copies_require_one_plain_explicit_source_in_the_same_song() {
    let mut song = record();
    serde_json::from_value::<Clip>(song["clips"][1].clone()).unwrap_err();
    for (path, bad) in [
        ("/clips/1/notes", json!("000000000000000a")),
        ("/clips/1/notes", json!("000000000000000c")),
        ("/clips/1/notes", json!("000000000000000d")),
        ("/clips/0/notes", json!("000000000000000c")),
        ("/clips/2/id", json!("000000000000000b")),
        ("/clips/0/notes", json!([])),
    ] {
        let mut broken = song.clone();
        *broken.pointer_mut(path).unwrap() = bad;
        assert!(Project::read(&broken.to_string()).is_err(), "{path}");
    }
    for (name, value) in [
        ("chance", json!(0)),
        ("rolls_as", json!(3)),
        ("extra", json!([1, 2])),
    ] {
        let mut broken = song.clone();
        broken["clips"][0]["notes"][0][name] = value;
        assert!(Project::read(&broken.to_string()).is_err(), "{name}");
    }
    let note = song["clips"][0]["notes"][0].clone();
    song["clips"][0]["notes"] = Value::Array(vec![note; 65]);
    Project::read(&song.to_string()).unwrap_err();
}

#[test]
fn oversized_expansion_stops_before_copying_the_first_note() {
    let mut written: super::Written<'_> = serde_json::from_value(record()).unwrap();
    let source = written.clips[0].id;
    written.clips.truncate(1);
    let notes = written.clips[0].notes.list.to_mut();
    notes.resize(64, notes[0].clone());
    for _ in 0..16_385 {
        written.clips.push(super::WrittenClip {
            notes: super::Notes {
                from: Some(source),
                ..super::Notes::default()
            },
            ..super::WrittenClip::default()
        });
    }
    super::expand(&mut written, &mut super::Mends::default()).unwrap_err();
    assert!(written.clips[1..].iter().all(|c| c.notes.list.is_empty()));
}

#[test]
fn the_last_copy_fits_even_at_both_limits() {
    let mut count = super::Count::default();
    for _ in 0..65_536 {
        assert!(count.fits(16));
    }
    assert!(!count.fits(1));
    for (size, allowed) in [(64, 16_384), (1, 65_536)] {
        let mut count = super::Count::default();
        for _ in 0..allowed {
            assert!(count.fits(size));
        }
        assert!(!count.fits(1));
    }
}
