//! One arrangement edit can act on several clips and several tracks.
use project::{Clip, Edit, History, Id, Phrase, Placement, Project, Track};
use timing::Quarters;

fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a beat")
}

fn placed(clip: u32, at: i64, length: i64, offset: Quarters) -> Placement {
    Placement {
        clip,
        at: q(at, 1),
        length: q(length, 1),
        offset,
        ..Placement::default()
    }
}

fn song() -> (Project, [(usize, Placement); 2]) {
    let mut project = Project {
        clips: [4, 3]
            .map(|length| Clip {
                length: q(length, 1),
                ..Clip::default()
            })
            .into_iter()
            .collect(),
        tracks: (0..3).map(|_| Track::default()).collect(),
        ..Project::default()
    };
    let selected = [(0, placed(0, 1, 8, q(3, 2))), (1, placed(1, 2, 5, q(2, 1)))];
    for (track, p) in selected {
        project.tracks[track].placements.push(p);
    }
    (project, selected)
}

fn preview(edit: &Edit) -> &[(usize, Placement)] {
    let Edit::Phrase(replacement) = edit else {
        return &[];
    };
    replacement.after()
}

#[test]
fn only_the_clips_under_the_cut_divide_and_their_right_sides_follow_on() {
    let (mut project, [keys, voice]) = song();
    let at = q(9, 2);
    let edge = Placement {
        at,
        ..placed(0, 0, 4, q(0, 1))
    };
    project.tracks[2].placements.push(edge);
    let selected = [keys, voice, (2, edge)];
    let split = project.phrase(&selected, Phrase::Split { at }).unwrap();
    let parts = preview(&split);
    let mut history = History::new(project.clone());
    history.edit(split.name(), |p| p.apply(&split));
    assert_eq!(history.undo_name(), Some("Split clips"));
    assert_eq!(parts.len(), 5);
    for ((track, original), first, last, offset) in [
        (keys, q(7, 2), q(9, 2), q(1, 1)),
        (voice, q(5, 2), q(5, 2), q(3, 2)),
    ] {
        let actual = &history.now().tracks[track].placements;
        assert_eq!(
            actual,
            &[
                Placement {
                    length: first,
                    ..original
                },
                Placement {
                    at,
                    length: last,
                    offset,
                    continues: true,
                    ..original
                },
            ]
        );
        assert_eq!(actual[0].id, original.id);
        assert_ne!(actual[1].id, original.id);
    }
    assert_eq!(history.now().tracks[2].placements[0].id, edge.id);
    assert_ne!(
        history.now().tracks[0].placements[1].id,
        history.now().tracks[1].placements[1].id
    );
    for &(track, p) in parts {
        assert!(
            history.now().tracks[track]
                .placements
                .iter()
                .any(|part| part.id == p.id && *part == p)
        );
    }
    let written = history.now().to_text();
    assert!(history.undo());
    assert_eq!(history.now().to_text(), project.to_text());
    assert!(!history.undo());
    assert!(history.redo());
    assert_eq!(history.now().to_text(), written);
}

#[test]
fn trimming_many_stops_at_the_first_edge_and_keeps_every_end_fixed() {
    let (project, selected) = song();
    for (by, a, b) in [
        (-3, placed(0, 0, 9, q(1, 2)), placed(1, 1, 6, q(1, 1))),
        (8, placed(0, 5, 4, q(3, 2)), placed(1, 6, 1, q(0, 1))),
    ] {
        let mut changed = project.clone();
        let trim = Phrase::Trim {
            by: q(by, 1),
            step: q(1, 1),
        };
        let edit = changed.phrase(&selected, trim).unwrap();
        assert_eq!(edit.name(), "Trim clips");
        changed.apply(&edit);
        for (track, expected) in [(0, a), (1, b)] {
            assert_eq!(changed.tracks[track].placements, [expected]);
            assert_eq!(changed.tracks[track].placements[0].id, selected[track].1.id);
        }
    }
}

#[test]
fn extending_up_to_a_selected_neighbor_still_cuts_an_unselected_one() {
    let (mut project, [_, voice]) = song();
    let earlier = placed(1, 4, 2, q(0, 1));
    let later = placed(0, 7, 2, q(0, 1));
    let covered = placed(0, 0, 4, q(0, 1));
    project.tracks[0].placements = vec![covered, earlier, later];
    let selected = [(0, later), voice, (0, earlier)];
    let trim = Phrase::Trim {
        by: q(-3, 1),
        step: q(1, 1),
    };
    let edit = project.phrase(&selected, trim).unwrap();
    project.apply(&edit);
    assert_eq!(
        project.tracks[0].placements,
        [
            placed(0, 0, 3, q(0, 1)),
            placed(1, 3, 3, q(2, 1)),
            placed(0, 6, 3, q(3, 1)),
        ]
    );
    assert_eq!(project.tracks[1].placements, [placed(1, 1, 6, q(1, 1))]);
}

#[test]
fn slipping_wraps_each_source_in_both_directions_without_moving_it() {
    let (project, selected) = song();
    for (by, keys, voice) in [(7, q(1, 1), q(5, 2)), (-7, q(2, 1), q(3, 2))] {
        let mut changed = project.clone();
        let edit = project
            .phrase(&selected, Phrase::Slip { by: q(by, 2) })
            .unwrap();
        assert_eq!(edit.name(), "Slip clips");
        changed.apply(&edit);
        for (track, offset) in [(0, keys), (1, voice)] {
            let p = selected[track].1;
            assert_eq!(
                changed.tracks[track].placements,
                [Placement { offset, ..p }]
            );
            assert_eq!(changed.tracks[track].placements[0].id, p.id);
        }
    }
}

#[test]
fn no_cut_no_change_or_no_room_gives_no_edit() {
    let (project, selected) = song();
    for change in [
        Phrase::Split { at: q(1, 1) },
        Phrase::Split { at: q(9, 1) },
        Phrase::Slip { by: q(12, 1) },
        Phrase::Trim {
            by: q(1, 1),
            step: q(8, 1),
        },
        Phrase::Trim {
            by: q(1, 1),
            step: q(0, 1),
        },
    ] {
        assert!(project.phrase(&selected, change).is_none());
    }
    let change = Phrase::Slip { by: q(1, 1) };
    assert!(project.phrase(&[], change).is_none());
    assert!(project.phrase(&[selected[0]; 2], change).is_none());
    let overflow = Quarters::from_ratio(i128::MAX, 1).unwrap();
    assert!(
        project
            .phrase(&selected, Phrase::Slip { by: overflow })
            .is_none()
    );
}

#[test]
fn even_an_identical_replacement_makes_the_whole_preview_stale() {
    let (project, selected) = song();
    let split = Phrase::Split { at: q(3, 1) };
    let edit = project.phrase(&selected, split).unwrap();
    for what in 0..6 {
        let mut before = project.clone();
        match what {
            0 => before.tracks[1].placements[0].id = Id::new(),
            1 => before.tracks[1].placements.clear(),
            2 => before.tracks[1].id = Id::new(),
            3 => before.clips[1].id = Id::new(),
            4 => before.clips[1].length = q(4, 1),
            _ => before.tracks[1].placements[0].offset = q(1, 1),
        }
        let mut history = History::new(before.clone());
        history.edit(edit.name(), |p| p.apply(&edit));
        assert_eq!(history.now().to_text(), before.to_text());
        assert!(!history.undo());
    }
}

#[test]
fn a_trim_cannot_leave_a_piece_too_precise_to_play() {
    let (mut project, [_, voice]) = song();
    let d = 1_i128 << 80;
    let fraction = 1_i128 << 60;
    let old = Placement {
        at: Quarters::from_ratio(3 * d + 1, d).unwrap(),
        ..placed(0, 0, 2, q(0, 1))
    };
    let keys = placed(0, 6, 2, q(1, 1));
    project.tracks[0].placements = vec![old, keys];
    // The new start near beat four and both new lengths fit. Only
    // subtracting the old start near beat three from it overflows.
    let trim = Phrase::Trim {
        by: Quarters::from_ratio(1 - 2 * fraction, fraction).unwrap(),
        step: q(1, 1),
    };
    let selected = [voice, (0, keys)];
    assert!(project.phrase(&selected, trim).is_none());

    // The neighbor might arrive after the preview. Reject the whole
    // change even though the first track could be trimmed on its own.
    let mut earlier = project.clone();
    earlier.tracks[0].placements.remove(0);
    let edit = earlier.phrase(&selected, trim).unwrap();
    let before = project.to_text();
    project.apply(&edit);
    assert_eq!(project.to_text(), before);
}

#[test]
fn a_file_can_list_its_placements_back_to_front() {
    let (mut project, [(_, old), _]) = song();
    let first = placed(0, 9, 2, q(0, 1));
    project.tracks[0].placements = vec![first, old];
    let project = Project::from_text(&project.to_text()).unwrap();
    let selected = [(0, first)];
    for change in [
        Phrase::Split { at: q(10, 1) },
        Phrase::TrimTo { at: q(10, 1) },
        Phrase::Trim {
            by: q(-1, 1),
            step: q(1, 1),
        },
        Phrase::Slip { by: q(1, 1) },
    ] {
        let mut edited = project.clone();
        let edit = project.phrase(&selected, change).unwrap();
        edited.apply(&edit);
        let parts = &edited.tracks[0].placements;
        assert_eq!(parts[0].id, old.id);
        assert_eq!(parts[1].id, first.id);
        match change {
            Phrase::Split { .. } => {
                assert_eq!(parts[1], placed(0, 9, 1, q(0, 1)));
                assert_eq!(
                    parts[2],
                    Placement {
                        continues: true,
                        ..placed(0, 10, 1, q(1, 1))
                    }
                );
            }
            Phrase::Trim { .. } => {
                assert_eq!(parts[0].length, q(7, 1));
                assert_eq!(parts[1], placed(0, 8, 3, q(3, 1)));
            }
            Phrase::TrimTo { .. } => assert_eq!(parts[1], placed(0, 10, 1, q(1, 1))),
            Phrase::Slip { .. } => assert_eq!(parts[1], placed(0, 9, 2, q(1, 1))),
            Phrase::RollAgain => unreachable!("these clips play every time"),
        }
    }
}

#[test]
fn trim_at_an_attack_keeps_every_crossing_track_in_phase() {
    let (mut project, [keys, voice]) = song();
    // At 120 BPM and 48 kHz. The attack comes one frame after beat four.
    let at = q(96_001, 24_000);
    let edge = Placement {
        at,
        ..placed(1, 0, 2, q(0, 1))
    };
    project.tracks[2].placements.push(edge);
    let selected = [keys, voice, (2, edge)];
    let trim = project.phrase(&selected, Phrase::TrimTo { at }).unwrap();
    let after = preview(&trim);
    assert_eq!(after.len(), 3);
    assert_eq!(
        after[0],
        (
            0,
            Placement {
                at,
                length: q(119_999, 24_000),
                offset: q(12_001, 24_000),
                ..keys.1
            }
        )
    );
    assert_eq!(
        after[1],
        (
            1,
            Placement {
                at,
                length: q(71_999, 24_000),
                offset: q(24_001, 24_000),
                ..voice.1
            }
        )
    );
    assert_eq!(after[2], (2, edge));
    let mut history = History::new(project.clone());
    history.edit(trim.name(), |song| song.apply(&trim));
    assert_eq!(history.undo_name(), Some("Trim clips"));
    assert!(history.now().phrase(after, Phrase::TrimTo { at }).is_none());
    assert!(history.undo());
    assert_eq!(history.now(), &project);
}

#[test]
fn trim_to_a_frame_is_never_clamped_to_the_grid_or_carried_to_a_new_selection() {
    let (mut project, selected) = song();
    let at = q(215_999, 24_000);
    let change = Phrase::TrimTo { at };
    let edit = project.phrase(&selected, change).unwrap();
    assert_eq!(preview(&edit)[0].1.length, q(1, 24_000));
    assert_eq!(preview(&edit)[1], selected[1]);
    project.tracks[1].placements[0].id = Id::new();
    let before = project.clone();
    assert!(project.phrase(&selected, change).is_none());
    project.apply(&edit);
    assert_eq!(project, before);
}
