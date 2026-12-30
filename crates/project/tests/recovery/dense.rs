//! The last key shares an attack time, never its neighbour's draw.

use std::collections::HashMap;

use model::{Action, ClipId, Performance, Scene};
use project::{Clip, Id, Note, Project, Track, Vault};
use timing::Quarters;

use super::{Folder, unsaved};

fn beat(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a beat")
}

fn source(fields: bool) -> Project {
    let mut notes: Vec<_> = (0..64_u32)
        .map(|i| Note {
            at: beat(i.into(), 16),
            length: beat(1, 16),
            number: 17 + i,
            chance: if i == 0 { 500 } else { 1000 },
            key: 60,
            ..Note::default()
        })
        .collect();
    let mut high = Note {
        at: beat(63, 16),
        length: beat(1, 32),
        release: touch::Velocity::new(12_345),
        number: 81,
        chance: 500,
        key: 61,
        ..Note::default()
    };
    if fields {
        high.extra
            .get_or_insert_with(Default::default)
            .unknown
            .insert("slide".into(), serde_json::json!(37));
    }
    notes.push(high);
    Project {
        speed: beat(174, 1),
        clips: vec![Clip {
            id: Id::numbered(41),
            length: beat(4, 1),
            notes,
            numbers: 81,
            ..Clip::default()
        }]
        .into(),
        tracks: vec![Track::default()].into(),
        ..Project::default()
    }
}

fn capture(p: &Project) -> Project {
    let song = p.song(48_000).expect("song");
    let mut performance = Performance::new(&song);
    let scene = Scene(vec![Action::Launch(ClipId::new(0))]);
    performance
        .commit(&song, &scene, Quarters::ZERO)
        .expect("launch");
    let take = performance.take(&song, beat(64, 1)).expect("sixteen bars");
    p.pending_take(&take, &HashMap::new()).expect("take").0
}

fn turn(p: &Project, i: usize) -> usize {
    p.tracks[0].placements[i].clip as usize
}

fn check(p: &Project, turns: &str, fields: bool) {
    assert_eq!(p.tracks[0].placements.len(), turns.len());
    for (i, expected) in turns.bytes().enumerate() {
        let first = matches!(expected, b'B' | b'f');
        let last = matches!(expected, b'B' | b'L');
        let notes = &p.clips[turn(p, i)].notes;
        assert_eq!(notes.len(), 63 + usize::from(first) + usize::from(last));
        for (number, note) in (1..).zip(notes) {
            assert_eq!(note.number, number);
            assert_eq!(note.chance, 1000);
            assert_eq!(note.rolls_as, None);
        }
        assert_eq!(notes[0].at, if first { beat(0, 1) } else { beat(1, 16) });
        let high = notes.iter().find(|n| n.key == 61);
        assert_eq!(high.is_some(), last);
        if let Some(key) = high {
            assert_eq!((key.at, key.length), (beat(63, 16), beat(1, 32)));
            assert_eq!(key.release, touch::Velocity::new(12_345));
            let slide = key.extra.as_ref().and_then(|e| e.unknown.get("slide"));
            assert_eq!(slide.cloned(), fields.then_some(serde_json::json!(37)));
        }
    }
}

#[test]
fn the_65th_note_is_independent_after_recovery_and_save() {
    // Independently folded draws of notes 17 and 81 on clip 41 at zero.
    let expected = "BBLLB.LLLfBLLf.f";
    for fields in [false, true] {
        let mut work = unsaved("last key");
        work.path = None;
        work.sounds.clear();
        work.project = source(fields);
        let captured = capture(&work.project);
        check(&captured, expected, fields);
        work.take = Some(captured);
        let folder = Folder::new("last-key");
        let vault = || Vault::open(&folder.0).expect("vault");
        vault().keep(&work).unwrap();
        let recovered = vault().lost().pop().unwrap().read().unwrap();
        assert_eq!(recovered.project.clips[0].notes[64].number, 81);
        let take = recovered.take.unwrap();
        check(&take, expected, fields);
        let path = folder.0.join("dense.song");
        project::save(&path, &take).unwrap();
        let mut opened = project::open(&path).unwrap();
        assert_eq!(opened.mended, Vec::<String>::new());
        let after = &mut opened.project;
        check(after, expected, fields);
        let a = turn(after, 0);
        assert_ne!(a, turn(after, 1));
        assert_eq!(after.clips[a].notes.pop().unwrap().key, 61);
        check(after, "fBLLB.LLLfBLLf.f", fields);
    }
}
