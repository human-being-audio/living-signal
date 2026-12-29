//! The note cursor and the grid both use exact clip time.
use project::{
    Chord, Clip, Edit, Exact, History, Hit, Note, NoteClipboard, Project, Reading, Swing,
};
use timing::Quarters;
use touch::{Tuning, Velocity};

fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a beat")
}

fn note(key: u8, at: Quarters, length: Quarters) -> Note {
    Note {
        at,
        length,
        key,
        velocity: Velocity::new(60_001),
        release: Velocity::new(197),
        tuning: Tuning::new(-19_499),
        ..Note::default()
    }
}

fn clip(length: i64, notes: Vec<Note>) -> Clip {
    Clip {
        length: q(length, 1),
        notes,
        ..Clip::default()
    }
    .numbered()
}

fn hits(clip: &Clip) -> Vec<Hit> {
    clip.notes
        .iter()
        .cloned()
        .map(|note| Hit {
            clip: clip.id,
            note,
        })
        .collect()
}

fn after(edit: &Edit) -> &[Hit] {
    let Edit::Chord(plan) = edit else {
        unreachable!()
    };
    plan.after()
}

fn quantize(step: Quarters, strength: u8, swing: Swing) -> Chord {
    Chord::Quantize {
        step,
        strength,
        swing,
    }
}

#[test]
fn one_source_pastes_as_full_new_notes_on_another_source() {
    let mut first = note(60, q(5, 12), q(1, 3));
    let mut extra = serde_json::Map::new();
    extra.insert("future".into(), serde_json::json!(["phrase", 123]));
    first.extra = project::NoteExtra::with_fields(extra);
    let mut last = note(62, q(13, 12), q(1, 4));
    last.release = Velocity::new(60_000);
    let original = clip(4, vec![first.clone(), last.clone()]);
    let target = clip(2, vec![]);
    let mut selected = hits(&original);
    selected.reverse();
    let mut p = Project {
        clips: vec![original.clone(), target.clone()].into(),
        ..Project::default()
    };
    let copied: NoteClipboard = p.copy_notes(&selected).unwrap();
    assert_eq!(copied.sources(), [original.id]);
    assert_eq!(copied.hits()[0].note.at, q(2, 3));
    assert_eq!(copied.hits()[1].note.at, q(0, 1));
    p.clips.remove(0);
    let edit = p.paste_notes(&copied, target.id, q(7, 3)).unwrap();
    assert_eq!(edit.name(), "Paste notes");
    first.at = q(7, 3);
    last.at = q(3, 1);
    assert_eq!(
        after(&edit),
        [
            Hit {
                clip: target.id,
                note: last.clone()
            },
            Hit {
                clip: target.id,
                note: first.clone()
            }
        ]
    );
    p.apply(&edit);
    assert_eq!(p.clips[0].length, q(6, 1));
    assert!(p.clips[0].notes.contains(&first));
    assert!(p.clips[0].notes.contains(&last));
    assert_eq!(copied.hits()[1].note.at, q(0, 1));
}

#[test]
fn a_cut_with_two_sources_pastes_to_ids_in_two_undo_steps() {
    let low = clip(4, vec![note(60, q(1, 3), q(1, 8))]);
    let high = clip(4, vec![note(60, q(5, 6), q(1, 8))]);
    let other = clip(4, vec![]);
    let selected: Vec<_> = hits(&low).into_iter().chain(hits(&high)).collect();
    let p = Project {
        clips: vec![other.clone(), high.clone(), low.clone()].into(),
        ..Project::default()
    };
    let (copy, cut) = p.cut_notes(&selected).unwrap();
    assert_eq!(copy.sources(), [low.id, high.id]);
    assert_eq!(cut.name(), "Cut notes");
    assert_eq!(after(&cut), []);
    let mut history = History::new(p.clone());
    history.edit(cut.name(), |project| project.apply(&cut));
    let paste = history.now().paste_notes(&copy, other.id, q(7, 6)).unwrap();
    history.edit(paste.name(), |project| project.apply(&paste));
    assert_eq!(history.now().clips[0], other);
    assert_eq!(history.now().clips[1].notes, [note(60, q(5, 3), q(1, 8))]);
    assert_eq!(history.now().clips[2].notes, [note(60, q(7, 6), q(1, 8))]);
    assert!(history.undo());
    assert_eq!(history.now().clips[1].notes, []);
    assert!(history.undo());
    assert_eq!(history.now(), &p);
    assert!(!history.undo());
}

#[test]
fn triplets_ties_swing_and_strength_are_exact_fractions() {
    for (at, step, strength, swing, expected) in [
        (q(1, 6), q(1, 3), 100, Swing::Percent(50), q(1, 3)),
        (q(5, 12), q(1, 3), 50, Swing::Percent(50), q(3, 8)),
        (q(1, 2), q(1, 2), 100, Swing::TwoThirds, q(2, 3)),
        (q(1, 2), q(1, 2), 50, Swing::TwoThirds, q(7, 12)),
        (q(5, 6), q(1, 2), 100, Swing::TwoThirds, q(1, 1)),
        (q(1, 2), q(1, 2), 100, Swing::Percent(67), q(67, 100)),
    ] {
        let c = clip(4, vec![note(60, at, q(1, 16))]);
        let selected = hits(&c);
        let mut p = Project {
            clips: vec![c].into(),
            ..Project::default()
        };
        let change = quantize(step, strength, swing);
        let moved = note(60, expected, q(1, 16));
        assert_eq!(p.preview_chord(&selected, change).unwrap()[0].note, moved);
        let edit = p.chord(&selected, change).unwrap();
        assert_eq!(edit.name(), "Quantize notes");
        assert_eq!(after(&edit)[0].note, moved);
        p.apply(&edit);
        assert_eq!(p.clips[0].notes, [moved]);
    }
}

#[test]
fn one_collision_holds_every_member_of_the_unison() {
    let a = clip(
        2,
        vec![note(60, q(3, 4), q(1, 4)), note(60, q(5, 4), q(1, 4))],
    );
    let b = clip(2, vec![note(70, q(3, 4), q(1, 8))]);
    let mut selected: Vec<_> = hits(&a).into_iter().chain(hits(&b)).collect();
    let p = Project {
        clips: vec![a, b].into(),
        ..Project::default()
    };
    let change = quantize(q(1, 1), 100, Swing::Percent(50));
    for _ in 0..2 {
        let mut expected = selected.clone();
        expected[1].note.at = q(1, 1);
        let edit = p.chord(&selected, change).unwrap();
        assert_eq!(after(&edit), expected);
        let mut done = p.clone();
        done.apply(&edit);
        assert_eq!(done.clips[0].notes.len(), 2);
        assert_eq!(done.clips[1].notes, [note(70, q(3, 4), q(1, 8))]);
        done.song(48_000).unwrap();
        selected.reverse();
    }
}

#[test]
fn even_an_unchanged_destination_must_still_match_at_commit() {
    let low = clip(4, vec![note(60, q(1, 3), q(1, 8))]);
    let high = clip(4, vec![note(60, q(5, 6), q(1, 8))]);
    let selected: Vec<_> = hits(&low).into_iter().chain(hits(&high)).collect();
    let mut p = Project {
        clips: vec![low.clone(), high].into(),
        ..Project::default()
    };
    let copy = p.copy_notes(&selected).unwrap();
    p.clips[1].notes.clear();
    let paste = p.paste_notes(&copy, low.id, q(1, 3)).unwrap();
    // The low note is already exactly what would be pasted. It still
    // belongs to this operation and cannot change under it.
    p.clips[0].notes[0].key = 70;
    let before = p.clone();
    p.apply(&paste);
    assert_eq!(p, before);
    p.clips.remove(0);
    p.paste_notes(&copy, p.clips[0].id, q(0, 1))
        .expect_err("missing source");
}

#[test]
fn pasting_on_top_of_the_same_notes_keeps_order_and_redo() {
    let c = clip(
        4,
        vec![note(64, q(1, 1), q(1, 4)), note(60, q(0, 1), q(1, 3))],
    );
    let mut selected = hits(&c);
    selected.reverse();
    let p = Project {
        clips: vec![c.clone()].into(),
        ..Project::default()
    };
    let mut history = History::new(p.clone());
    let (copy, cut) = p.cut_notes(&selected).unwrap();
    history.edit(cut.name(), |p| p.apply(&cut));
    assert!(history.undo());
    let step = history.redo_step();
    let edit = p.paste_notes(&copy, c.id, q(0, 1)).unwrap();
    history.edit(edit.name(), |p| p.apply(&edit));
    assert_eq!(history.now(), &p);
    assert_eq!(history.redo_step(), step);
    assert!(history.redo());
}

#[test]
fn paste_grows_by_bars_and_keeps_the_gap_in_each_sound_repeat() {
    use project::{Cut, Placement, Sound, Track};
    use std::path::Path;
    let file = Sound::new(Path::new("Room.wav"), "ac".repeat(32), (96_000, 480_000, 1));
    let src = clip(4, vec![note(60, q(0, 1), q(1, 4))]);
    let mut dst = clip(2, vec![]);
    dst.sounds.push(Cut {
        reading: Reading::new(file.id, 12_346),
        at: q(1, 2),
        offset: q(1, 3),
        ..Cut::default()
    });
    let placed = Placement {
        clip: 1,
        length: q(16, 1),
        ..Placement::default()
    };
    let track = Track {
        placements: vec![placed],
        ..Track::default()
    };
    let mut p = Project {
        sounds: vec![file].into(),
        clips: vec![src.clone(), dst.clone()].into(),
        tracks: vec![track].into(),
        ..Project::default()
    };
    let copy = p.copy_notes(&hits(&src)).unwrap();
    let edit = p.paste_notes(&copy, dst.id, q(7, 3)).unwrap();
    p.apply(&edit);
    assert_eq!(p.clips[1].length, q(6, 1));
    let cuts = &p.clips[1].sounds;
    assert_eq!(cuts.len(), 3);
    for (c, at) in cuts.iter().zip([q(1, 2), q(5, 2), q(9, 2)]) {
        assert_eq!(
            (c.at, c.reading.from, c.offset, c.length),
            (at, Exact::whole(12_346), q(1, 3), Some(q(3, 2)))
        );
    }
    assert_eq!(p.tracks[0].placements, [placed]);
    assert_eq!(p.tracks[0].placements[0].id, placed.id);
    p.song(48_000).unwrap();
    let again = Project::from_text(&p.to_text()).unwrap();
    assert_eq!(again.clips[1].sounds[2].reading.from, Exact::whole(12_346));
}

#[test]
fn paste_only_covers_the_destination_pitch_and_preserves_a_touching_start() {
    let src = clip(1, vec![note(60, q(0, 1), q(1, 1))]);
    let dst = clip(
        4,
        vec![
            note(60, q(0, 1), q(5, 4)),
            note(60, q(3, 2), q(1, 4)),
            note(60, q(2, 1), q(1, 1)),
            note(61, q(1, 1), q(1, 1)),
        ],
    );
    let mut p = Project {
        clips: vec![dst.clone(), src.clone()].into(),
        ..Project::default()
    };
    let copy = p.copy_notes(&hits(&src)).unwrap();
    let edit = p.paste_notes(&copy, dst.id, q(1, 1)).unwrap();
    p.apply(&edit);
    let mut notes = p.clips[0].notes.clone();
    notes.sort_by_key(|n| (n.key, n.at));
    assert_eq!(
        notes,
        [
            note(60, q(0, 1), q(1, 1)),
            note(60, q(1, 1), q(1, 1)),
            note(60, q(2, 1), q(1, 1)),
            note(61, q(1, 1), q(1, 1)),
        ]
    );
    assert_eq!(p.clips[1], src);
}

#[test]
fn a_fixed_neighbor_and_the_clip_end_limit_the_group_not_its_note_lengths() {
    let c = clip(
        2,
        vec![
            note(60, q(5, 4), q(1, 8)),
            note(60, q(0, 1), q(9, 8)),
            note(64, q(7, 4), q(1, 8)),
        ],
    );
    let other = clip(
        4,
        vec![note(60, q(5, 4), q(1, 4)), note(64, q(7, 4), q(1, 4))],
    );
    let mut selected = hits(&c);
    selected.remove(1);
    selected.extend(hits(&other));
    let mut p = Project {
        clips: vec![c, other].into(),
        ..Project::default()
    };
    let change = quantize(q(1, 1), 100, Swing::Percent(50));
    let edit = p.chord(&selected, change).unwrap();
    p.apply(&edit);
    assert_eq!(
        p.clips[0].notes,
        [
            note(60, q(9, 8), q(1, 8)),
            note(60, q(0, 1), q(9, 8)),
            note(64, q(15, 8), q(1, 8)),
        ]
    );
    assert_eq!(
        p.clips[1].notes,
        [note(60, q(9, 8), q(1, 4)), note(64, q(15, 8), q(1, 4)),]
    );
    assert_eq!(p.clips[0].length, q(2, 1));
}

#[test]
fn invalid_percentages_and_impossible_times_do_not_change_the_song() {
    let c = clip(4, vec![note(60, q(1, 3), q(1, 4))]);
    let selected = hits(&c);
    let mut p = Project {
        clips: vec![c.clone()].into(),
        ..Project::default()
    };
    for change in [
        quantize(q(0, 1), 100, Swing::Percent(50)),
        quantize(q(1, 4), 101, Swing::Percent(50)),
        quantize(q(1, 4), 100, Swing::Percent(49)),
        quantize(q(1, 4), 100, Swing::Percent(76)),
    ] {
        p.preview_chord(&selected, change)
            .expect_err("invalid grid");
        p.chord(&selected, change).expect_err("invalid grid");
    }
    let copy = p.copy_notes(&selected).unwrap();
    p.paste_notes(&copy, c.id, q(-1, 4))
        .expect_err("negative cursor");
    let huge = Quarters::from_ratio(i128::MAX, 1).unwrap();
    p.paste_notes(&copy, c.id, huge)
        .expect_err("impossible note end");
    let edit = p
        .chord(&selected, quantize(q(1, 1), 0, Swing::TwoThirds))
        .unwrap();
    assert_eq!(after(&edit), selected);
    p.apply(&edit);
    assert_eq!(p.clips[0], c);
}

#[test]
fn thousands_of_unisons_stay_inside_the_requested_move_and_keep_every_note() {
    let mut a = clip(1024, vec![]);
    let mut b = clip(1024, vec![]);
    let mut expected = vec![];
    for i in 0..2048 {
        let tick = 12 * i + (17 * i) % 7;
        let old = q(tick, 24);
        // A half-beat line is every 12 ticks. Ties round to the later one.
        let target = q((tick + 6) / 12 * 12, 24);
        expected.push((old.min(target), old.max(target)));
        a.notes.push(note(60, old, q(1 + i % 4, 24)));
        b.notes.push(note(60, old, q(2, 24)));
        b.notes.push(note(60, q(tick + 3, 24), q(1, 24)));
    }
    let (a, b) = (a.numbered(), b.numbered());
    let mut selected = hits(&a);
    selected.extend(hits(&b).into_iter().step_by(2));
    selected.reverse();
    let mut p = Project {
        clips: vec![a, b.clone()].into(),
        ..Project::default()
    };
    let change = quantize(q(1, 2), 100, Swing::Percent(50));
    let edit = p.chord(&selected, change).unwrap();
    assert_eq!(after(&edit).len(), 4096);
    p.apply(&edit);
    assert_eq!(p.clips[0].notes.len(), 2048);
    assert_eq!(p.clips[1].notes.len(), 4096);
    for (i, (least, most)) in expected.into_iter().enumerate() {
        let at = p.clips[0].notes[i].at;
        assert!((least..=most).contains(&at));
        assert_eq!(p.clips[1].notes[2 * i].at, at);
        assert_eq!(p.clips[1].notes[2 * i + 1], b.notes[2 * i + 1]);
    }
    p.song(48_000).expect("no overlaps");
}

#[test]
fn both_destinations_share_one_work_limit_for_repeated_sound_data() {
    use project::{Cut, Sound};
    use std::path::Path;
    let file = Sound::new(Path::new("Room.wav"), "ac".repeat(32), (96_000, 480_000, 1));
    let make = || {
        let mut c = clip(1, vec![note(60, q(0, 1), q(1, 4))]);
        let mut cut = Cut {
            reading: Reading::new(file.id, 0),
            ..Cut::default()
        };
        cut.unknown
            .insert("future".into(), vec![serde_json::Value::Null; 128].into());
        c.sounds.push(cut);
        c
    };
    let a = make();
    let b = make();
    let selected: Vec<_> = hits(&a).into_iter().chain(hits(&b)).collect();
    let active = a.id;
    let p = Project {
        clips: vec![a, b].into(),
        sounds: vec![file].into(),
        ..Project::default()
    };
    let at = q(997, 1);
    let one = p.copy_notes(&selected[..1]).unwrap();
    p.paste_notes(&one, active, at)
        .expect("one destination fits");
    let both = p.copy_notes(&selected).unwrap();
    assert!(matches!(
        p.paste_notes(&both, active, at),
        Err("Try a smaller change")
    ));
}

#[test]
fn touching_notes_make_room_for_each_other_in_both_directions() {
    for (first, expected) in [(1, 0), (3, 4)] {
        let notes = (0..3)
            .map(|i| note(60, q(first + 4 * i, 16), q(1, 4)))
            .collect();
        let c = clip(1, notes);
        let mut selected = hits(&c);
        selected.reverse();
        let mut p = Project {
            clips: vec![c].into(),
            ..Project::default()
        };
        let change = quantize(q(1, 4), 100, Swing::Percent(50));
        let edit = p.chord(&selected, change).unwrap();
        p.apply(&edit);
        let starts: Vec<_> = p.clips[0].notes.iter().map(|n| n.at).collect();
        assert_eq!(
            starts,
            [q(expected, 16), q(expected + 4, 16), q(expected + 8, 16)]
        );
    }
}

#[test]
fn an_inexact_fraction_of_a_move_aborts_the_whole_selection() {
    let tiny = Quarters::from_ratio(1, 1_i128 << 124).unwrap();
    let c = clip(4, vec![note(60, tiny, q(1, 1)), note(61, q(1, 3), q(1, 1))]);
    let selected = hits(&c);
    let p = Project {
        clips: vec![c].into(),
        ..Project::default()
    };
    let change = quantize(q(1, 4), 33, Swing::Percent(50));
    p.preview_chord(&selected, change)
        .expect_err("the exact fraction is too small");
    p.chord(&selected, change)
        .expect_err("the exact fraction is too small");
}
