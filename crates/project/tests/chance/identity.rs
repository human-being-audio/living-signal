//! Identity only matters to the saved state when the song uses it.

use super::{
    Edit, Id, Note, Phrase, Placement, Project, Quarters, again, heard, json, notes, phrase, q,
    song, text,
};
use project::History;

#[test]
fn only_a_seed_that_matters_can_make_an_identical_paste_unsaved() {
    for chance in [500, 1000] {
        let mut s = song();
        s.clips[0].notes[0].chance = chance;
        let old = s.tracks[0].placements[0];
        let fresh = Placement {
            id: Id::numbered(1618),
            ..old
        };
        let remove = vec![(0, old)];
        let add = vec![(0, fresh)];
        let mut h = History::new(s);
        h.edit("Delete", |s| {
            s.apply(&Edit::Place {
                remove: remove.clone(),
                add: vec![],
            });
        });
        h.edit("Paste", |s| {
            s.apply(&Edit::Place {
                remove: vec![],
                add: add.clone(),
            });
        });
        assert_eq!(h.is_unsaved(), chance == 500);
        if chance == 500 {
            assert_ne!(notes(h.now()), heard());
        }
        assert!(h.undo());
        assert!(h.undo());
        assert!(!h.is_unsaved());
        h.edit("Replace", |s| s.apply(&Edit::Place { remove, add }));
        assert_eq!(h.is_unsaved(), chance == 500);
        assert_eq!(h.undo_name(), (chance == 500).then_some("Replace"));
        if chance == 500 {
            assert_ne!(notes(h.now()), heard());
            assert!(h.undo());
            assert_eq!(notes(h.now()), heard());
        }
    }
}

#[test]
fn renumbering_for_room_never_changes_a_draw() {
    let mut v = text(&song());
    v["clips"][0]["numbers"] = json!(u32::MAX);
    let s = Project::from_text(&v.to_string()).unwrap();
    assert_eq!(notes(&s), heard());
    assert_eq!(notes(&again(&s)), heard());
}

#[test]
fn opening_after_the_last_number_preserves_earlier_attacks() {
    let mut s = song();
    s.clips[0].numbers = u32::MAX - 1;
    s.try_apply(&Edit::Notes {
        clip: 0,
        remove: vec![],
        add: vec![Note {
            key: 61,
            at: q(0),
            length: q(1),
            chance: 0,
            ..Note::default()
        }],
    })
    .unwrap();
    assert_eq!(s.clips[0].numbers, u32::MAX);
    assert_eq!(notes(&s), heard());
    assert_eq!(notes(&again(&s)), heard());
}

#[test]
fn slipping_back_to_the_default_keeps_nested_fields() {
    let mut v = text(&song());
    v["tracks"][0]["placements"][0]["rolls"] =
        json!({"seed":"000000000000002a","turn":1,"later":"retain"});
    let mut s = Project::from_text(&v.to_string()).unwrap();
    phrase(
        &mut s,
        Phrase::Slip {
            by: Quarters::new(-3, 1).unwrap(),
        },
    );
    assert_eq!(s.tracks[0].placements[0].draws().turn, 0);
    assert_eq!(
        text(&s)["tracks"][0]["placements"][0]["rolls"]["later"],
        "retain"
    );
}

#[test]
fn a_new_note_cannot_inherit_a_draw_still_in_use_after_renumbering() {
    let mut s = song();
    s.clips[0].numbers = u32::MAX;
    let mut s = again(&s);
    let add: Vec<_> = (61..=76)
        .map(|key| Note {
            key,
            at: q(0),
            length: q(1),
            ..Note::default()
        })
        .collect();
    s.try_apply(&Edit::Notes {
        clip: 0,
        remove: vec![],
        add,
    })
    .unwrap();
    let c = &s.clips[0];
    assert_eq!(c.notes.len(), 17);
    assert_eq!(c.numbers, 18);
    assert!(c.notes.iter().all(|n| n.number != 17));
    let mut encoded = text(&s);
    let notes = &mut encoded["clips"][0]["notes"];
    let kept = notes
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|n| n["key"] == 60)
        .unwrap();
    assert_eq!(kept["from_roll"]["number"], 17);
    kept["from_roll"]["future"] = json!({"flag":true});
    let s = Project::from_text(&encoded.to_string()).unwrap();
    assert_eq!(text(&s), encoded);
}
