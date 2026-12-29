//! The same clips in either view. The transport is not part of an edit.
use std::path::Path;

use project::{
    Clip, Cut, Edit, Exact, History, Id, Note, Placement, Project, Reading, Row, Slot, Sound,
    TempoPoint, Track,
};
use timing::Quarters;
use touch::{Tuning, Velocity};

fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a real beat")
}

fn place(clip: u32, at: i64, length: i64) -> Placement {
    Placement {
        clip,
        at: q(at, 1),
        length: q(length, 1),
        ..Placement::default()
    }
}

fn song() -> Project {
    let sound = Sound::new(Path::new("Room.wav"), "33".repeat(32), (96_000, 480_000, 1));
    let first = Cut {
        reading: Reading::new(sound.id, 12_345),
        length: Some(q(1, 1)),
        ..Cut::default()
    };
    let second = Cut {
        reading: Reading::new(sound.id, 12_346),
        at: q(2, 1),
        offset: q(1, 4),
        ..Cut::default()
    };
    let keys = Clip {
        length: q(4, 1),
        notes: vec![Note {
            key: 60,
            length: q(4, 1),
            ..Note::default()
        }],
        ..Clip::default()
    };
    let mixed = Clip {
        length: q(3, 1),
        sounds: vec![first, second],
        notes: vec![Note {
            key: 67,
            length: q(3, 1),
            velocity: Velocity::new(45_678),
            release: Velocity::new(4_321),
            tuning: Tuning::new(-98_765),
            ..Note::default()
        }],
        ..Clip::default()
    };
    let slots = vec![
        Slot::Clip(0),
        Slot::Clip(1),
        Slot::Stop,
        Slot::Empty,
        Slot::BackToArrangement,
    ];
    Project {
        sounds: vec![sound].into(),
        clips: vec![keys.numbered(), mixed.numbered()].into(),
        tracks: (0..5).map(|_| Track::default()).collect(),
        scenes: vec![Row {
            name: "Intro".into(),
            slots,
            ..Row::default()
        }]
        .into(),
        ..Project::default()
    }
}

fn apply(history: &mut History, edit: &Edit) {
    history.edit(edit.name(), |project| project.apply(edit));
}

#[test]
fn a_complete_turn_stays_linked_even_when_it_is_split() {
    let mut project = song();
    let left = Placement {
        length: q(1, 3),
        ..place(0, 0, 4)
    };
    let right = Placement {
        at: q(1, 3),
        offset: q(1, 3),
        length: q(11, 3),
        continues: true,
        ..place(0, 0, 4)
    };
    let whole = place(0, 0, 4);
    project.tracks[0].placements = vec![left, right];
    project.tracks[2].placements.push(whole);
    let before = project.to_text();
    let edit = project
        .make_scene(&[(0, right), (2, whole), (0, left)])
        .unwrap();
    let Edit::MakeScene(plan) = &edit else {
        unreachable!()
    };
    assert_eq!(plan.copies(), 0);
    let mut history = History::new(project);
    apply(&mut history, &edit);
    let scene = &history.now().scenes[1];
    assert_eq!(scene.id, plan.id());
    assert_eq!(
        scene.slots[..3],
        [Slot::Clip(0), Slot::Empty, Slot::Clip(0)]
    );
    assert_eq!(history.now().clips.len(), 2);
    assert_eq!(history.now().tracks[0].placements[1].id, right.id);
    assert_eq!(history.undo_name(), Some("Make scene"));
    let after = history.now().to_text();
    assert!(history.undo());
    assert_eq!(history.now().to_text(), before);
    assert!(!history.undo());
    assert!(history.redo());
    assert_eq!(history.now().to_text(), after);
    let reopened = Project::from_text(&after).unwrap();
    assert_eq!(reopened.scenes[1].id, plan.id());
    assert_eq!(
        reopened.scenes[1].slots[..3],
        [Slot::Clip(0), Slot::Empty, Slot::Clip(0)]
    );
}

#[test]
fn copies_share_files_and_keep_exact_leading_and_trailing_rests() {
    let mut project = song();
    let full = place(0, 1, 4);
    let offset = q(5, 2);
    let a = Placement {
        offset,
        ..place(1, 2, 2)
    };
    let b = Placement {
        offset,
        ..place(1, 2, 2)
    };
    project.tracks[0].placements.push(full);
    project.tracks[1].placements.push(a);
    project.tracks[2].placements.push(b);
    let original = project.clone();
    let edit = project.make_scene(&[(2, b), (0, full), (1, a)]).unwrap();
    let Edit::MakeScene(plan) = &edit else {
        unreachable!()
    };
    assert_eq!(plan.copies(), 1);
    project.apply(&edit);
    assert_eq!(
        project.scenes[1].slots[..3],
        [Slot::Clip(0), Slot::Clip(2), Slot::Clip(2)]
    );
    assert_eq!(project.tracks, original.tracks);
    assert_eq!(project.clips[1], original.clips[1]);
    assert_eq!(project.sounds.len(), 1);
    let clip = &project.clips[2];
    assert_ne!(clip.id, original.clips[1].id);
    assert_eq!(clip.length, q(4, 1));
    assert_eq!(clip.notes.len(), 2);
    for (note, at, length) in [
        (&clip.notes[0], q(1, 1), q(1, 2)),
        (&clip.notes[1], q(3, 2), q(3, 2)),
    ] {
        assert_eq!((note.at, note.length, note.key), (at, length, 67));
        assert_eq!(
            (note.velocity.get(), note.release.get(), note.tuning.get()),
            (45_678, 4_321, -98_765)
        );
    }
    assert_eq!(clip.sounds.len(), 2);
    let a = &clip.sounds[0];
    let b = &clip.sounds[1];
    assert_eq!(
        (a.reading.from, a.at, a.length, a.offset),
        (Exact::whole(12_346), q(1, 1), Some(q(1, 2)), q(3, 4))
    );
    assert_eq!(
        (b.reading.from, b.at, b.length, b.offset),
        (Exact::whole(12_345), q(3, 2), Some(q(1, 1)), q(0, 1))
    );
    assert_eq!(a.reading.sound, project.sounds[0].id);
    project.song(48_000).unwrap();
    let again = Project::from_text(&project.to_text()).unwrap();
    assert_eq!(again.clips[2].sounds[0].reading.from, Exact::whole(12_346));
    again.song(96_000).unwrap();
}

#[test]
fn several_starts_are_separate_even_if_their_offsets_join() {
    let mut project = song();
    let a = place(0, 1, 1);
    let b = Placement {
        offset: q(1, 1),
        ..place(0, 2, 2)
    };
    let c = place(0, 5, 1);
    project.tracks[0].placements = vec![a, b, c];
    let edit = project.make_scene(&[(0, c), (0, b), (0, a)]).unwrap();
    project.apply(&edit);
    assert_eq!(project.clips[2].length, q(5, 1));
    let notes: Vec<_> = project.clips[2]
        .notes
        .iter()
        .map(|n| (n.at, n.length))
        .collect();
    assert_eq!(
        notes,
        [(q(0, 1), q(1, 1)), (q(1, 1), q(2, 1)), (q(4, 1), q(1, 1))]
    );
}

#[test]
fn a_scene_lasts_through_its_longest_clip_and_commands_change_nothing() {
    let mut project = song();
    let under = place(0, 0, 8);
    project.tracks[0].placements = vec![under];
    for track in 2..5 {
        project.tracks[track].placements.push(place(1, 0, 10));
    }
    let before = project.to_text();
    let edit = project.arrange(0, None, q(2, 1)).unwrap();
    let Edit::Arrange(plan) = &edit else {
        unreachable!()
    };
    assert_eq!(plan.after(), &[(0, place(0, 2, 4)), (1, place(1, 2, 4))]);
    let mut h = History::new(project.clone());
    apply(&mut h, &edit);
    assert_eq!(h.undo_name(), Some("Arrange scene"));
    assert_eq!(
        h.now().tracks[0].placements,
        [
            place(0, 0, 2),
            place(0, 2, 4),
            Placement {
                offset: q(2, 1),
                ..place(0, 6, 2)
            }
        ]
    );
    assert_eq!(h.now().tracks[0].placements[0].id, under.id);
    assert_eq!(h.now().tracks[0].placements[1].id, plan.after()[0].1.id);
    assert_eq!(h.now().tracks[1].placements[0].id, plan.after()[1].1.id);
    assert_eq!(h.now().tracks[1].placements[0].length, q(4, 1));
    for track in 2..5 {
        assert_eq!(h.now().tracks[track], project.tracks[track]);
    }
    let after = h.now().to_text();
    assert!(h.undo());
    assert_eq!(h.now().to_text(), before);
    assert!(h.redo());
    assert_eq!(h.now().to_text(), after);
    let slot = project.arrange(0, Some(1), q(5, 3)).unwrap();
    assert_eq!(slot.name(), "Arrange clip");
    project.apply(&slot);
    assert_eq!(
        project.tracks[1].placements,
        [Placement {
            at: q(5, 3),
            ..place(1, 0, 3)
        }]
    );
}

#[test]
fn invalid_empty_and_stale_transfers_leave_everything_alone() {
    let mut project = song();
    let old = place(0, 0, 4);
    project.tracks[0].placements.push(old);
    project.make_scene(&[]).expect_err("nothing selected");
    project
        .make_scene(&[(0, old); 2])
        .expect_err("one placement twice");
    project
        .make_scene(&[(0, place(0, 0, 4))])
        .expect_err("different identity");
    project.arrange(0, Some(2), q(0, 1)).expect_err("stop");
    project.arrange(0, Some(4), q(0, 1)).expect_err("back");
    project
        .arrange(0, None, q(-1, 1))
        .expect_err("before the song");
    let make = project.make_scene(&[(0, old)]).unwrap();
    let place = project.arrange(0, None, q(1, 1)).unwrap();
    project.tracks[0].placements[0].id = Id::new();
    project.scenes[0].slots[1] = Slot::Clip(0);
    let mut history = History::new(project);
    apply(&mut history, &make);
    apply(&mut history, &place);
    assert!(!history.undo());
}

#[test]
fn a_paste_gets_new_ids_and_either_all_destinations_fit_or_none_do() {
    let mut project = song();
    let a = place(0, 1, 2);
    let b = place(1, 2, 3);
    project.paste(vec![(1, a), (1, b)]).expect_err("overlap");
    project
        .paste(vec![(1, a), (50, b)])
        .expect_err("missing track");
    let paste = project.paste(vec![(1, b), (0, a)]).unwrap();
    assert_eq!(paste.name(), "Paste clips");
    let Edit::Arrange(plan) = &paste else {
        unreachable!()
    };
    assert_ne!(plan.after()[0].1.id, b.id);
    assert_ne!(plan.after()[1].1.id, a.id);
    project.apply(&paste);
    assert_eq!(project.tracks[1].placements[0].id, plan.after()[0].1.id);
    assert_eq!(project.tracks[0].placements[0].id, plan.after()[1].1.id);
    let stale = project.paste(vec![(0, a), (1, b)]).unwrap();
    project.clips[1].id = Id::new();
    let before = project.to_text();
    project.apply(&stale);
    assert_eq!(project.to_text(), before);
}

#[test]
fn a_huge_number_of_repeats_is_refused_before_expanding() {
    let mut project = song();
    let p = place(0, 0, i64::MAX);
    project.tracks[0].placements = vec![p];
    project.make_scene(&[(0, p)]).expect_err("too many repeats");
}

#[test]
fn an_audio_offset_crosses_a_tempo_change_on_the_first_launch() {
    use model::{Cue, NoteEvent, Performance};
    use timing::Occurrence;
    let mut project = song();
    let full = place(0, 1, 4);
    let part = Placement {
        offset: q(5, 2),
        ..place(1, 2, 2)
    };
    project.tracks[0].placements.push(full);
    project.tracks[1].placements.push(part);
    let edit = project.make_scene(&[(0, full), (1, part)]).unwrap();
    project.apply(&edit);
    project.tempos = vec![TempoPoint {
        at: q(1, 2),
        speed: q(60, 1),
        ramp: false,
    }];
    let project = Project::from_text(&project.to_text()).unwrap();
    let song = project.song(96_000).unwrap();
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &project.scene(1).unwrap(), q(0, 1))
        .unwrap();
    let played = performance
        .play(&song, 1, Occurrence::new(300_000))
        .unwrap();
    // The first half beat takes 24,000 frames, then a beat takes 96,000.
    // The offset from beat 1/4 to beat 1 spans 12,000 + 48,000 frames.
    let sound = project.sounds[0].id.get();
    assert_eq!(
        played.sounds,
        [
            (
                Occurrence::new(72_000),
                Cue::Sound {
                    sound,
                    at: 72_346,
                    begins: false
                }
            ),
            (
                Occurrence::new(120_000),
                Cue::Sound {
                    sound,
                    at: 12_345,
                    begins: true
                }
            ),
            (Occurrence::new(216_000), Cue::Silence),
        ]
    );
    let on = NoteEvent::On {
        key: 67,
        velocity: Velocity::new(45_678),
        tuning: Tuning::new(-98_765),
    };
    let off = NoteEvent::Off {
        key: 67,
        velocity: Velocity::new(4_321),
    };
    assert_eq!(
        played.notes,
        [
            (Occurrence::new(72_000), on),
            (Occurrence::new(120_000), off),
            (Occurrence::new(120_000), on),
            (Occurrence::new(264_000), off),
        ]
    );
}

#[test]
fn unknown_data_counts_toward_the_work_of_a_copy() {
    let mut project = song();
    let mut unknown = serde_json::Map::new();
    unknown.insert("future".into(), "a".repeat(1024).into());
    project.clips[0].notes[0]
        .extra
        .get_or_insert_with(Default::default)
        .unknown = unknown;
    let repeated = place(0, 0, 72_000);
    project.tracks[0].placements = vec![repeated];
    project
        .make_scene(&[(0, repeated)])
        .expect_err("too much data");
}

#[test]
fn a_cut_that_no_longer_fits_refuses_the_whole_paste() {
    let mut project = song();
    let d = 1_i128 << 80;
    let old = Placement {
        at: Quarters::from_ratio(3 * d + 1, d).unwrap(),
        ..place(0, 0, 2)
    };
    let e = 1_i128 << 60;
    let later = Placement {
        at: Quarters::from_ratio(4 * e + 1, e).unwrap(),
        ..place(1, 0, 2)
    };
    let added = vec![(0, place(0, 0, 1)), (1, later)];
    let edit = project.paste(added.clone()).unwrap();
    project.tracks[1].placements.push(old);
    project.paste(added).expect_err("impossible cut");
    let before = project.to_text();
    project.apply(&edit);
    assert_eq!(project.to_text(), before);
}

#[test]
fn a_hand_reordered_track_still_shares_a_whole_turn_and_accepts_a_slot() {
    let mut project = song();
    let left = place(0, 0, 2);
    let right = Placement {
        offset: q(2, 1),
        continues: true,
        ..place(0, 2, 2)
    };
    project.tracks[0].placements = vec![right, left];
    project
        .song(48_000)
        .expect("the track is playable as written");
    let mut project = Project::from_text(&project.to_text()).unwrap();
    let scene = project.make_scene(&[(0, right), (0, left)]).unwrap();
    project.apply(&scene);
    assert_eq!(project.scenes[1].slots[0], Slot::Clip(0));
    let placed = project.arrange(0, Some(0), q(4, 1)).unwrap();
    project.apply(&placed);
    assert_eq!(project.tracks[0].placements, [left, right, place(0, 4, 4)]);
}

#[test]
fn duplicate_uses_the_full_span_and_checks_every_source() {
    let mut project = song();
    let first = Placement {
        at: q(1, 3),
        ..place(0, 0, 1)
    };
    let later = Placement {
        offset: q(3, 2),
        ..place(1, 3, 2)
    };
    project.tracks[0].placements.push(first);
    project.tracks[1].placements.push(later);
    let selected = [(1, later), (0, first)];
    let edit = project.duplicate(&selected).unwrap();
    assert_eq!(edit.name(), "Duplicate clips");
    let Edit::Arrange(plan) = &edit else {
        unreachable!()
    };
    assert_eq!(
        plan.after(),
        &[
            (
                1,
                Placement {
                    at: q(23, 3),
                    ..later
                }
            ),
            (
                0,
                Placement {
                    at: q(5, 1),
                    ..first
                }
            ),
        ]
    );
    assert_ne!(plan.after()[0].1.id, later.id);
    assert_ne!(plan.after()[1].1.id, first.id);
    let mut stale = project.clone();
    stale.tracks[0].placements[0].id = Id::new();
    stale
        .duplicate(&selected)
        .expect_err("a replacement with another id");
    let before = stale.to_text();
    stale.apply(&edit);
    assert_eq!(stale.to_text(), before);
    let mut history = History::new(project.clone());
    apply(&mut history, &edit);
    assert_eq!(
        history.now().tracks[1].placements[1].id,
        plan.after()[0].1.id
    );
    assert_eq!(
        history.now().tracks[0].placements[1].id,
        plan.after()[1].1.id
    );
    assert!(history.undo());
    assert_eq!(history.now().to_text(), project.to_text());
    assert!(!history.undo());
}

#[test]
fn a_duplicate_too_far_out_never_copies_back_on_top_of_its_source() {
    let mut project = song();
    let far = Placement {
        at: Quarters::from_ratio(i128::MAX - 1, 1).unwrap(),
        ..place(0, 0, 1)
    };
    project.tracks[0].placements = vec![far];
    project
        .duplicate(&[(0, far)])
        .expect_err("no room past the last beat");
}
