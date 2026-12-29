//! Gestures across source clips in their own time.
use project::{Chord, Clip, Edit, History, Hit, Note, Project, Reading};
use timing::Quarters;
use touch::{Tuning, Velocity};

fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a beat")
}

fn note(key: u8, at: Quarters, length: Quarters, hard: u16) -> Note {
    Note {
        at,
        length,
        key,
        velocity: Velocity::new(hard),
        release: Velocity::new(4123),
        tuning: Tuning::new(-98_765),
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

fn hit(c: &Clip, i: usize) -> Hit {
    Hit {
        clip: c.id,
        note: c.notes[i].clone(),
    }
}

fn two() -> (Project, Vec<Hit>) {
    let a = clip(4, vec![note(2, q(1, 3), q(1, 2), 600)]);
    let b = clip(8, vec![note(126, q(7, 1), q(3, 4), 65_500)]);
    let selected = vec![hit(&b, 0), hit(&a, 0)];
    let p = Project {
        clips: vec![a, b].into(),
        ..Project::default()
    };
    (p, selected)
}

fn after(edit: &Edit) -> &[Hit] {
    let Edit::Chord(plan) = edit else { return &[] };
    plan.after()
}

#[test]
fn the_first_edge_stops_every_source_in_both_dimensions() {
    let (project, before) = two();
    let change = Chord::Move {
        by: q(4, 1),
        keys: i64::MAX,
    };
    let mut expected = before.clone();
    expected[0].note = note(127, q(29, 4), q(3, 4), 65_500);
    expected[1].note = note(3, q(7, 12), q(1, 2), 600);
    assert_eq!(project.preview_chord(&before, change).unwrap(), expected);
    let edit = project.chord(&before, change).unwrap();
    assert_eq!(after(&edit), expected);
    let mut history = History::new(project.clone());
    history.edit(edit.name(), |p| p.apply(&edit));
    assert_eq!(history.undo_name(), Some("Change notes"));
    assert_eq!(history.now().clips[0].notes, [expected[1].note.clone()]);
    assert_eq!(history.now().clips[1].notes, [expected[0].note.clone()]);
    assert!(history.undo());
    assert_eq!(history.now(), &project);
    assert!(!history.undo());
    assert!(history.redo());
    let back = Chord::Move {
        by: q(-8, 1),
        keys: i64::MIN,
    };
    let left = project.preview_chord(&before, back).unwrap();
    assert_eq!(left[0].note, note(124, q(20, 3), q(3, 4), 65_500));
    assert_eq!(left[1].note, note(0, q(0, 1), q(1, 2), 600));
}

#[test]
fn velocity_and_duration_keep_their_differences_across_sources() {
    let (project, selected) = two();
    for (change, expected) in [
        (Chord::Harder(i32::MAX), [65535, 635]),
        (Chord::Harder(i32::MIN), [65412, 512]),
        (Chord::Velocity(Velocity::new(29_543)), [29_543, 29_543]),
    ] {
        let edit = project.chord(&selected, change).unwrap();
        let velocities: Vec<_> = after(&edit).iter().map(|h| h.note.velocity.get()).collect();
        assert_eq!(velocities, expected);
    }
    for (by, lengths) in [
        (q(12, 1), [q(1, 1), q(3, 4)]),
        (q(-5, 1), [q(1, 2), q(1, 4)]),
    ] {
        let change = Chord::Stretch {
            by,
            minimum: q(1, 4),
        };
        let edit = project.chord(&selected, change).unwrap();
        let got: Vec<_> = after(&edit).iter().map(|h| h.note.length).collect();
        assert_eq!(got, lengths);
    }
}

#[test]
fn old_source_or_destination_data_refuses_the_entire_operation() {
    let (mut p, selected) = two();
    let edit = p
        .chord(
            &selected,
            Chord::Move {
                by: q(1, 6),
                keys: 1,
            },
        )
        .unwrap();
    p.clips[1].notes.push(note(127, q(7, 1), q(1, 1), 3000));
    let unchanged = p.clone();
    p.apply(&edit);
    assert_eq!(p, unchanged);
    p.clips[0].notes[0].tuning = Tuning::new(24);
    p.chord(&selected, Chord::Delete)
        .expect_err("stale expression");
    let repeated = [selected[0].clone(), selected[0].clone()];
    p.chord(&repeated, Chord::Delete)
        .expect_err("the same source note twice");
}

#[test]
fn deleting_works_even_after_an_unrelated_source_goes_away() {
    let (mut p, selected) = two();
    p.clips.insert(0, clip(4, vec![]));
    let edit = p.chord(&selected, Chord::Delete).unwrap();
    assert_eq!(edit.name(), "Delete notes");
    assert_eq!(after(&edit), []);
    p.clips.remove(0);
    p.apply(&edit);
    assert_eq!(p.clips[0].notes, []);
    assert_eq!(p.clips[1].notes, []);
}

#[test]
fn stretching_respects_the_next_selected_start_even_in_reverse_order() {
    let first = note(60, q(1, 4), q(1, 4), 12345);
    let other = note(60, q(1, 1), q(1, 2), 22222);
    let covered = note(60, q(2, 1), q(1, 4), 33333);
    let c = clip(4, vec![first, other, covered]);
    let change = Chord::Stretch {
        by: q(1, 1),
        minimum: q(1, 8),
    };
    for reversed in [true, false] {
        let mut selected = vec![hit(&c, 0), hit(&c, 1)];
        let mut expected = selected.clone();
        expected[0].note.length = q(3, 4);
        expected[1].note.length = q(3, 2);
        if reversed {
            selected.reverse();
            expected.reverse();
        }
        let mut p = Project {
            clips: vec![c.clone()].into(),
            ..Project::default()
        };
        assert_eq!(p.preview_chord(&selected, change).unwrap(), expected);
        let edit = p.chord(&selected, change).unwrap();
        assert_eq!(after(&edit), expected);
        p.apply(&edit);
        assert_eq!(p.clips[0].notes.len(), 2);
        assert!(
            p.clips[0]
                .notes
                .contains(&note(60, q(1, 4), q(3, 4), 12345))
        );
        assert!(
            p.clips[0]
                .notes
                .contains(&note(60, q(1, 1), q(3, 2), 22222))
        );
        p.song(48_000).unwrap();
    }
}

#[test]
fn duplicate_takes_one_common_bar_and_grows_only_the_clip_that_needs_it() {
    use project::{Cut, Placement, Sound, Track};
    use std::path::Path;
    let file = Sound::new(Path::new("Room.wav"), "33".repeat(32), (96_000, 480_000, 1));
    let mut a = clip(2, vec![note(60, q(5, 4), q(1, 4), 42000)]);
    a.sounds.push(Cut {
        reading: Reading::new(file.id, 12346),
        at: q(1, 2),
        offset: q(1, 3),
        ..Cut::default()
    });
    let b = clip(8, vec![note(68, q(7, 2), q(1, 4), 12345)]);
    let selected = vec![hit(&b, 0), hit(&a, 0)];
    let placed = Placement {
        length: q(8, 1),
        ..Placement::default()
    };
    let track = Track {
        placements: vec![placed],
        ..Track::default()
    };
    let mut p = Project {
        clips: vec![a, b].into(),
        sounds: vec![file].into(),
        tracks: vec![track].into(),
        ..Project::default()
    };
    let change = Chord::Duplicate { step: q(1, 4) };
    let edit = p.chord(&selected, change).unwrap();
    assert_eq!(edit.name(), "Duplicate notes");
    let mut expected = selected.clone();
    expected[0].note.at = q(15, 2);
    expected[1].note.at = q(21, 4);
    assert_eq!(after(&edit), expected);
    p.apply(&edit);
    assert_eq!(p.clips[0].length, q(6, 1));
    assert_eq!(p.clips[1].length, q(8, 1));
    assert_eq!(p.tracks[0].placements[0].id, placed.id);
    assert_eq!(p.tracks[0].placements, [placed]);
    let cuts = &p.clips[0].sounds;
    assert_eq!(cuts.len(), 3);
    for (cut, at) in cuts.iter().zip([q(1, 2), q(5, 2), q(9, 2)]) {
        assert_eq!(
            (cut.at, cut.reading.from, cut.offset, cut.length),
            (at, project::Exact::whole(12346), q(1, 3), Some(q(3, 2)))
        );
    }
    p.song(48_000).unwrap();
}

#[test]
fn an_unselected_note_in_one_source_keeps_both_on_the_rounded_span() {
    let a = clip(
        4,
        vec![
            note(60, q(1, 4), q(1, 4), 42000),
            note(69, q(1, 1), q(1, 2), 34000),
        ],
    );
    let b = clip(4, vec![note(68, q(7, 2), q(1, 8), 12345)]);
    let selected = vec![hit(&b, 0), hit(&a, 0)];
    let p = Project {
        clips: vec![a, b].into(),
        ..Project::default()
    };
    let change = Chord::Duplicate { step: q(1, 4) };
    let edit = p.chord(&selected, change).unwrap();
    // 3 3/8 beats rounds up to 3 1/2.
    assert_eq!(after(&edit)[0].note.at, q(7, 1));
    assert_eq!(after(&edit)[1].note.at, q(15, 4));
}

#[test]
fn a_short_last_bar_repeats_at_its_actual_length() {
    let c = clip(
        3,
        vec![
            note(60, q(0, 1), q(1, 4), 4000),
            note(64, q(2, 1), q(1, 4), 6000),
        ],
    );
    let selected = vec![hit(&c, 0), hit(&c, 1)];
    let mut p = Project {
        clips: vec![c].into(),
        ..Project::default()
    };
    let edit = p
        .chord(&selected, Chord::Duplicate { step: q(1, 4) })
        .unwrap();
    assert_eq!(after(&edit)[0].note.at, q(3, 1));
    assert_eq!(after(&edit)[1].note.at, q(5, 1));
    p.apply(&edit);
    assert_eq!(p.clips[0].length, q(6, 1));
}

#[test]
fn moving_one_source_keeps_metadata_and_cuts_only_that_sources_pitch() {
    let mut touched = note(64, q(2, 1), q(1, 2), 23_456);
    let mut unknown = serde_json::Map::new();
    unknown.insert("future".into(), serde_json::json!(["note", 7]));
    touched.extra = project::NoteExtra::with_fields(unknown);
    let under = note(65, q(0, 1), q(3, 1), 6543);
    let a = clip(4, vec![under.clone(), touched.clone()]);
    let b = clip(4, vec![under.clone(), touched.clone()]);
    let selected = [hit(&a, 1)];
    let mut p = Project {
        clips: vec![a, b.clone()].into(),
        ..Project::default()
    };
    let edit = p
        .chord(
            &selected,
            Chord::Move {
                by: q(-1, 3),
                keys: 1,
            },
        )
        .unwrap();
    p.apply(&edit);
    touched.at = q(5, 3);
    touched.key = 65;
    assert_eq!(
        p.clips[0].notes,
        [
            Note {
                length: q(5, 3),
                ..under
            },
            touched
        ]
    );
    assert_eq!(p.clips[1], b);
    let written = Project::from_text(&p.to_text()).unwrap();
    assert_eq!(written.clips[0].notes, p.clips[0].notes);
}

#[test]
fn inexact_movement_of_one_note_refuses_them_all() {
    let d = 1_i128 << 80;
    let denominator = 1_i128 << 60;
    let late = Quarters::from_ratio(d + 1, d).unwrap();
    let by = Quarters::from_ratio(1, denominator).unwrap();
    let a = clip(4, vec![note(60, q(0, 1), q(1, 1), 4000)]);
    let b = clip(4, vec![note(68, late, q(1, 1), 6000)]);
    let selected = vec![hit(&a, 0), hit(&b, 0)];
    let p = Project {
        clips: vec![a, b].into(),
        ..Project::default()
    };
    let change = Chord::Move { by, keys: 7 };
    p.preview_chord(&selected, change)
        .expect_err("inexact beat");
    p.chord(&selected, change).expect_err("inexact beat");
}

#[test]
fn many_equal_keys_in_different_clips_move_once_each() {
    let make = || {
        let notes = (0..2_048)
            .map(|i| note(64, q(i, 1), q(1, 2), 6000))
            .collect();
        clip(2_048, notes)
    };
    let mut p = Project {
        clips: vec![make(), make()].into(),
        ..Project::default()
    };
    let mut selected = vec![];
    for i in (0..2_048).rev() {
        selected.push(hit(&p.clips[1], i));
        selected.push(hit(&p.clips[0], i));
    }
    let edit = p
        .chord(
            &selected,
            Chord::Move {
                by: q(1, 3),
                keys: 1,
            },
        )
        .unwrap();
    assert_eq!(after(&edit).len(), 4096);
    for (i, pair) in after(&edit).as_chunks::<2>().0.iter().enumerate() {
        let at = q(3 * (2_047 - i64::try_from(i).unwrap()) + 1, 3);
        for (n, c) in pair.iter().zip([1, 0]) {
            assert_eq!(n.clip, p.clips[c].id);
            assert_eq!(n.note, note(65, at, q(1, 2), 6000));
        }
    }
    p.apply(&edit);
    assert_eq!(p.clips[0].notes.len(), 2_048);
    assert_eq!(p.clips[1].notes.len(), 2_048);
    p.song(48_000).unwrap();
}

#[test]
fn tiny_repeated_sounds_with_unknown_fields_do_not_expand_without_a_bound() {
    use project::{Cut, Sound};
    use std::path::Path;
    let file = Sound::new(Path::new("Room.wav"), "44".repeat(32), (48_000, 96_000, 1));
    let mut c = clip(
        1,
        vec![
            note(40, q(0, 1), q(1, 4), 16000),
            note(60, q(1, 2), q(1, 4), 32000),
        ],
    );
    let mut cut = Cut {
        reading: Reading::new(file.id, 0),
        ..Cut::default()
    };
    cut.unknown.insert("future".into(), "z".repeat(1024).into());
    c.sounds.push(cut);
    let selected = [hit(&c, 0)];
    let mut p = Project {
        sounds: vec![file].into(),
        clips: vec![c].into(),
        ..Project::default()
    };
    let before = p.clone();
    let huge = q(18_000, 1);
    p.chord(&selected, Chord::Duplicate { step: huge })
        .expect_err("too much repetition");
    p.apply(&Edit::Repeat {
        clip: 0,
        add: vec![],
        length: huge,
    });
    assert!(p == before, "the legacy command observes the same limit");
}

#[test]
fn an_impossible_sound_end_refuses_the_whole_duplicate() {
    use project::{Cut, Sound};
    use std::path::Path;
    let file = Sound::new(Path::new("Room.wav"), "44".repeat(32), (48_000, 96_000, 1));
    let mut a = clip(1, vec![note(60, q(0, 1), q(1, 1), 65_000)]);
    let b = clip(1, vec![note(64, q(0, 1), q(1, 1), 65_000)]);
    a.sounds.push(Cut {
        reading: Reading::new(file.id, 0),
        length: Quarters::from_ratio(i128::MAX, 1),
        ..Cut::default()
    });
    let selected = vec![hit(&b, 0), hit(&a, 0)];
    let p = Project {
        clips: vec![a, b].into(),
        sounds: vec![file].into(),
        ..Project::default()
    };
    p.song(48_000).expect("the first cut can be played");
    let change = Chord::Duplicate { step: q(1, 4) };
    p.preview_chord(&selected, change)
        .expect_err("the next cut cannot end");
    p.chord(&selected, change)
        .expect_err("the next cut cannot end");
}

#[test]
fn a_group_at_a_limit_can_stay_there_without_losing_redo() {
    let (mut p, mut selected) = two();
    p.clips[1].notes[0].velocity = Velocity::FULL;
    selected[0].note.velocity = Velocity::FULL;
    let mut history = History::new(p.clone());
    let gone = p.chord(&selected, Chord::Delete).unwrap();
    history.edit(gone.name(), |p| p.apply(&gone));
    assert!(history.undo());
    let step = history.redo_step();
    let unchanged = p.chord(&selected, Chord::Harder(1)).unwrap();
    assert_eq!(after(&unchanged), selected);
    history.edit(unchanged.name(), |p| p.apply(&unchanged));
    assert_eq!(history.now(), &p);
    assert_eq!(history.redo_step(), step);
    assert!(history.redo());
}

#[test]
fn a_new_meter_cancels_a_duplicate_prepared_in_other_bars() {
    use project::MeterChange;
    let (mut p, selected) = two();
    let edit = p
        .chord(&selected, Chord::Duplicate { step: q(1, 4) })
        .unwrap();
    p.meters.push(MeterChange {
        bar: 0,
        beats: 3,
        unit: 4,
    });
    let before = p.clone();
    p.apply(&edit);
    assert_eq!(p, before);
}

/// A selection in the opposite order to the clips. Each has an unselected
/// neighbor, and the notes carry data a piano roll does not understand.
fn expressive() -> (Project, Vec<Hit>) {
    use std::num::NonZeroU16;

    let (mut p, _) = two();
    for (i, tuning, release) in [(0, i32::MIN + 7, 2), (1, i32::MAX - 3, 65_530)] {
        let selected = &mut p.clips[i].notes[0];
        selected.tuning = Tuning::new(tuning);
        selected.release = Velocity::new(release);
        selected.press_order = NonZeroU16::new(17);
        selected.release_order = NonZeroU16::new(29);
        let mut fields = serde_json::Map::new();
        fields.insert("future".into(), serde_json::json!([i, "hands"]));
        selected.extra = project::NoteExtra::with_fields(fields);
        let at = if i == 0 { q(1, 1) } else { q(31, 4) };
        p.clips[i].notes.push(note(61, at, q(1, 4), 32_000));
        p.clips[i] = p.clips[i].clone().numbered();
    }
    let selected = vec![hit(&p.clips[1], 0), hit(&p.clips[0], 0)];
    (p, selected)
}

fn shared(a: &Clip, b: &Clip) -> bool {
    std::ptr::eq(a, b)
}

#[test]
fn velocity_keeps_the_note_order_and_shares_an_unchanged_source() {
    let (mut p, selection) = expressive();
    let before = p.clone();
    let edit = p
        .chord(&selection, Chord::Velocity(Velocity::new(600)))
        .unwrap();
    p.apply(&edit);
    assert_eq!(p.clips[0], before.clips[0]);
    assert!(shared(&p.clips[0], &before.clips[0]));
    assert_eq!(p.clips[1].notes[0].velocity, Velocity::new(600));
    assert_eq!(p.clips[1].notes[1], before.clips[1].notes[1]);
}

#[test]
fn a_second_gesture_keeps_the_picked_order_even_for_repeated_keys() {
    let (mut p, _) = expressive();
    p.clips[0].notes.push(note(2, q(2, 1), q(1, 4), 780));
    p.clips[0] = p.clips[0].clone().numbered();
    let picked = [
        hit(&p.clips[0], 2),
        hit(&p.clips[1], 0),
        hit(&p.clips[0], 0),
    ];
    let mut expected = picked.clone();
    for (item, value) in expected
        .iter_mut()
        .zip([-98_764, i32::MAX - 2, i32::MIN + 8])
    {
        item.note.tuning = Tuning::new(value);
    }
    let first = p.chord(&picked, Chord::TuneBy(1)).unwrap();
    p.apply(&first);
    assert_eq!(after(&first), expected);
    for (item, value) in expected.iter_mut().zip([4124, 65_531, 3]) {
        item.note.release = Velocity::new(value);
    }
    let next = Chord::ReleaseBy(1);
    assert_eq!(p.preview_chord(after(&first), next).unwrap(), expected);
    let second = p.chord(after(&first), next).unwrap();
    p.apply(&second);
    assert_eq!(after(&second), expected);
    assert_eq!(p.clips[0].notes[0], expected[2].note);
    assert_eq!(p.clips[0].notes[2], expected[0].note);
}

#[test]
fn tuning_and_release_change_one_selection_in_one_step() {
    let (original, selection) = expressive();
    let low = i32::MIN;
    let high = i32::MAX;
    let tuning = [high - 3, low + 7];
    let release = [65_530, 2];
    for (change, parts, speeds) in [
        (Chord::TuneBy(i64::MAX), [high, low + 10], release),
        (Chord::TuneBy(i64::MIN), [high - 10, low], release),
        (Chord::TuneBy(-1), [high - 4, low + 6], release),
        (Chord::Tuning(Tuning::new(-335_544)), [-335_544; 2], release),
        (Chord::Tuning(Tuning::NONE), [0; 2], release),
        (Chord::ReleaseBy(i32::MAX), tuning, [65_535, 7]),
        (Chord::ReleaseBy(i32::MIN), tuning, [65_528, 0]),
        (Chord::ReleaseBy(1), tuning, [65_531, 3]),
        (Chord::Release(Velocity::NONE), tuning, [0; 2]),
        (Chord::Release(Velocity::new(16_385)), tuning, [16_385; 2]),
    ] {
        let mut expected = selection.clone();
        for (i, hit) in expected.iter_mut().enumerate() {
            hit.note.tuning = Tuning::new(parts[i]);
            hit.note.release = Velocity::new(speeds[i]);
        }
        let preview = original.preview_chord(&selection, change).unwrap();
        assert_eq!(preview, expected);
        let edit = original.chord(&selection, change).unwrap();
        assert_eq!(after(&edit), expected);
        // Both clips moved before the change was applied.
        let mut sorted = original.clone();
        let first = sorted.clips.remove(0);
        sorted.clips.push(first);
        let mut written = sorted.clone();
        for (i, hit) in expected.iter().enumerate() {
            written.clips[i].notes[0] = hit.note.clone();
        }
        let mut history = History::new(sorted.clone());
        history.edit(edit.name(), |song| song.apply(&edit));
        assert_eq!(history.now(), &written);
        assert_eq!(history.undo_name(), Some("Change notes"));
        assert_eq!(
            Project::from_text(&history.now().to_text()).unwrap(),
            written
        );
        assert!(history.undo());
        assert_eq!(history.now(), &sorted);
        assert!(!history.undo());
        assert!(history.redo());
        assert_eq!(history.now(), &written);
    }
}

#[test]
fn one_tuning_gesture_can_span_the_entire_signed_range() {
    let (mut p, _) = expressive();
    for (from, by, to) in [
        (i32::MIN, 4_294_967_295, i32::MAX),
        (i32::MAX, -4_294_967_295, i32::MIN),
    ] {
        p.clips[0].notes[0].tuning = Tuning::new(from);
        let before = [hit(&p.clips[0], 0)];
        let mut expected = before.clone();
        expected[0].note.tuning = Tuning::new(to);
        let edit = p.chord(&before, Chord::TuneBy(by)).unwrap();
        assert_eq!(after(&edit), expected);
    }
}

#[test]
fn tuning_and_release_refuse_stale_data_even_in_an_unchanged_clip() {
    for change in [
        Chord::Tuning(Tuning::new(i32::MIN + 7)),
        Chord::Release(Velocity::new(2)),
    ] {
        let (mut p, selection) = expressive();
        let edit = p.chord(&selection, change).unwrap();
        p.clips[0].notes[0].release = Velocity::new(3);
        p.preview_chord(&selection, change)
            .expect_err("out of date");
        p.chord(&selection, change).expect_err("out of date");
        let stale = p.clone();
        p.apply(&edit);
        assert_eq!(p, stale);
    }
}

#[test]
fn a_blocked_adjustment_preserves_the_clips_and_redo() {
    let (mut p, _) = expressive();
    p.clips[0].notes[0].release = Velocity::NONE;
    p.clips[1].notes[0].tuning = Tuning::new(i32::MAX);
    let selected = [hit(&p.clips[1], 0), hit(&p.clips[0], 0)];
    let mut history = History::new(p.clone());
    let change = p.chord(&selected, Chord::TuneBy(-1)).unwrap();
    history.edit(change.name(), |song| song.apply(&change));
    assert!(history.undo());
    let step = history.redo_step();
    for (hits, by) in [
        (&selected[..], Chord::ReleaseBy(-1)),
        (&selected[..], Chord::TuneBy(1)),
        (&selected[..1], Chord::Tuning(Tuning::new(i32::MAX))),
        (&selected[1..], Chord::Release(Velocity::NONE)),
    ] {
        let edit = p.chord(hits, by).unwrap();
        assert_eq!(after(&edit), hits);
        let mut applied = p.clone();
        applied.apply(&edit);
        history.edit(edit.name(), |song| song.apply(&edit));
        assert_eq!(history.redo_step(), step);
        for i in 0..2 {
            assert!(shared(&applied.clips[i], &p.clips[i]));
            assert!(shared(&history.now().clips[i], &p.clips[i]));
        }
    }
    assert!(history.redo());
}
