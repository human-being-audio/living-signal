//! One gesture on many parts of the Arrangement.
use std::{path::Path, ptr};

use project::{Clip, Cut, Edit, History, Id, Note, Placement, Project, Reading, Sound, Track};
use timing::Quarters;

fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a real fraction")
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
    let sound = Sound::new(Path::new("Room.wav"), "33".repeat(32), (48_000, 96_000, 2));
    let cut = Cut {
        reading: Reading::new(sound.id, 240),
        ..Cut::default()
    };
    let note = Note {
        length: q(1, 2),
        key: 64,
        ..Note::default()
    };
    let keys = Clip {
        length: q(4, 1),
        notes: vec![note],
        ..Clip::default()
    };
    let voice = Clip {
        length: q(4, 1),
        sounds: vec![cut],
        ..Clip::default()
    };
    Project {
        sounds: vec![sound].into(),
        clips: vec![keys.numbered(), voice.numbered()].into(),
        tracks: (0..3).map(|_| Track::default()).collect(),
        ..Project::default()
    }
}

fn apply(history: &mut History, remove: Vec<(usize, Placement)>, add: Vec<(usize, Placement)>) {
    let edit = Edit::Place { remove, add };
    history.edit(edit.name(), |project| project.apply(&edit));
    history.now().song(48_000).expect("the edited song plays");
}

fn ids(project: &Project) -> Vec<Id> {
    project
        .tracks
        .iter()
        .flat_map(|track| track.placements.iter().map(|p| p.id))
        .collect()
}

#[test]
fn notes_and_sound_move_copy_and_go_away_as_one_step_each() {
    let mut before = song();
    let keys = place(0, 0, 1);
    let voice = Placement {
        offset: q(2, 3),
        ..place(1, 1, 2)
    };
    before.tracks[0].placements.push(keys);
    before.tracks[1].placements.push(voice);
    let mut history = History::new(before.clone());
    let moved = [
        (
            1,
            Placement {
                at: q(1, 3),
                ..keys
            },
        ),
        (
            2,
            Placement {
                at: q(4, 3),
                ..voice
            },
        ),
    ];
    // The same removal twice in a batch still removes just one clip.
    let old = vec![(0, keys), (1, voice), (1, voice)];
    apply(&mut history, old, moved.to_vec());
    let after = history.now();
    assert_eq!(ids(after), [keys.id, voice.id]);
    assert_eq!(after.tracks[0].placements, []);
    assert_eq!(after.tracks[1].placements, [moved[0].1]);
    assert_eq!(after.tracks[2].placements, [moved[1].1]);
    assert!(
        before
            .clips
            .iter()
            .zip(&after.clips)
            .all(|(a, b)| ptr::eq(a, b))
    );
    assert!(history.undo());
    assert_eq!(history.now(), &before);
    assert_eq!(ids(history.now()), [keys.id, voice.id]);
    assert!(!history.undo());
    assert!(history.redo());
    apply(&mut history, vec![], vec![(0, keys), (0, voice)]);
    let copied = ids(history.now());
    assert_eq!(copied.len(), 4);
    assert_eq!(&copied[2..], [keys.id, voice.id]);
    assert_ne!(copied[0], copied[1]);
    assert!(
        copied[..2]
            .iter()
            .all(|id| ![keys.id, voice.id].contains(id))
    );
    assert_eq!(history.now().tracks[0].placements, [keys, voice]);
    assert!(history.undo());
    assert_eq!(ids(history.now()), [keys.id, voice.id]);
    assert!(history.redo());
    assert_eq!(ids(history.now()), copied);
    apply(&mut history, moved.to_vec(), vec![]);
    assert_eq!(ids(history.now()), &copied[..2]);
    assert!(history.undo());
    assert_eq!(ids(history.now()), copied);
    assert!(history.redo());
    assert_eq!(ids(history.now()), &copied[..2]);
}

#[test]
fn later_clips_win_even_when_they_come_earlier_on_the_track() {
    let mut project = song();
    let old = Placement {
        offset: q(7, 2),
        ..place(1, 0, 16)
    };
    let first = place(0, 6, 6);
    let second = Placement {
        at: q(3, 2),
        length: q(7, 1),
        ..place(1, 0, 1)
    };
    project.tracks[0].placements.push(old);
    project.apply(&Edit::Place {
        remove: vec![],
        add: vec![(0, first), (0, second)],
    });
    // The notes resume 2½ beats into their clip. The sound has looped three times.
    let played = &project.tracks[0].placements;
    assert_eq!(
        played,
        &[
            Placement {
                length: q(3, 2),
                ..old
            },
            second,
            Placement {
                at: q(17, 2),
                length: q(7, 2),
                offset: q(5, 2),
                ..first
            },
            Placement {
                at: q(12, 1),
                length: q(4, 1),
                ..old
            }
        ]
    );
    assert_eq!(
        [played[0].id, played[1].id, played[2].id],
        [old.id, second.id, first.id]
    );
    assert!(![old.id, second.id, first.id].contains(&played[3].id));
}

#[test]
fn copies_are_told_apart_at_the_moment_each_one_is_placed() {
    let mut project = song();
    let initial = place(0, 0, 2);
    project.tracks[0].placements.push(initial);
    let other = Placement { clip: 1, ..initial };
    project.apply(&Edit::Place {
        remove: vec![],
        add: vec![(0, other), (1, initial), (2, initial)],
    });
    let after = ids(&project);
    // The first copy covers the original. Its id is free for the second.
    assert_ne!(after[0], initial.id);
    assert_eq!(after[1], initial.id);
    assert_ne!(after[2], initial.id);
    assert_ne!(after[0], after[2]);
}

#[test]
fn a_bad_cut_is_left_out_whole_and_the_other_edits_still_apply() {
    let mut project = song();
    let d = 1_i128 << 80;
    let first = place(0, 0, 1);
    let second = Placement {
        at: Quarters::from_ratio(d + 1, d).unwrap(),
        ..place(0, 0, 2)
    };
    project.tracks[0].placements = vec![first, second];
    let invalid = Placement {
        length: Quarters::from_ratio(2 * d + 3, d).unwrap(),
        ..place(1, 0, 1)
    };
    let later = place(1, 4, 2);
    let too_far = Placement {
        at: Quarters::from_ratio(i128::MAX, 1).unwrap(),
        ..later
    };
    // The new end fits. Measuring from the second start would multiply two
    // denominators of 2^80. Even the first clip must survive the failed edit.
    project.apply(&Edit::Place {
        remove: vec![],
        add: vec![
            (0, invalid),
            (0, too_far),
            (0, place(99, 0, 3)),
            (0, place(0, -1, 3)),
            (0, place(0, 0, 0)),
            (
                0,
                Placement {
                    offset: q(4, 1),
                    ..later
                },
            ),
            (usize::MAX, later),
            (0, later),
        ],
    });
    assert_eq!(project.tracks[0].placements, [first, second, later]);
    assert_eq!(ids(&project), [first.id, second.id, later.id]);
}

#[test]
fn missed_deletions_and_invalid_additions_keep_untouched_tracks_shared() {
    let mut before = song();
    before.tracks[0].placements.push(place(0, 0, 2));
    let mut project = before.clone();
    project.apply(&Edit::Place {
        remove: vec![
            (0, place(0, 0, 3)),
            (0, place(1, 0, 2)),
            (usize::MAX, place(1, 0, 2)),
        ],
        add: vec![
            (1, place(9, 0, 1)),
            (1, place(1, -1, 1)),
            (2, place(0, 0, 1)),
            (2, place(1, 1, 1)),
        ],
    });
    assert!(
        before
            .tracks
            .iter()
            .zip(&project.tracks)
            .take(2)
            .all(|(a, b)| ptr::eq(a, b))
    );
    assert_eq!(
        project.tracks[2].placements,
        [place(0, 0, 1), place(1, 1, 1)]
    );
}

#[test]
fn thousands_of_clips_can_change_tracks_in_reverse_order_and_keep_their_ids() {
    let mut before = song();
    let mut remove = vec![];
    let mut add = vec![];
    for track in 0..3 {
        for i in 0..1024 {
            let original = place(u32::from(i % 2 != 0), i * 2, 1);
            before.tracks[track].placements.push(original);
            remove.push((track, original));
            let later = Placement {
                at: q(i * 6 + 1, 3),
                ..original
            };
            add.push(((track + 1) % 3, later));
        }
    }
    remove.reverse();
    add.reverse();
    let mut history = History::new(before.clone());
    apply(&mut history, remove, add);
    for track in 0..3 {
        let from = &before.tracks[track].placements;
        let to = &history.now().tracks[(track + 1) % 3].placements;
        assert_eq!(to.len(), 1024);
        for (i, (was, now)) in (0..).zip(from.iter().zip(to)) {
            assert_eq!(was.id, now.id);
            assert_eq!(
                *now,
                Placement {
                    at: q(i * 6 + 1, 3),
                    ..*was
                }
            );
        }
    }
    assert!(history.undo());
    assert_eq!(ids(history.now()), ids(&before));
    assert!(!history.undo());
}

#[test]
fn a_busy_arrangement_matches_writing_the_winning_clip_on_each_beat() {
    let mut project = song();
    let mut add = vec![];
    let mut expected = [[None; 128]; 3];
    for i in 0..2048_u32 {
        let track = i as usize % 3;
        let at = i * 37 % 113;
        let length = i * 11 % 15 + 1;
        let clip = i % 2;
        let offset = i % 4;
        let place = Placement {
            offset: q(i64::from(offset), 1),
            ..place(clip, i64::from(at), i64::from(length))
        };
        add.push((track, place));
        for step in 0..length {
            expected[track][(at + step) as usize] = Some((clip, (offset + step) % 4));
        }
    }
    project.apply(&Edit::Place {
        remove: vec![],
        add,
    });
    let mut heard = [[None; 128]; 3];
    for (track, row) in project.tracks.iter().enumerate() {
        let mut end = 0;
        for p in &row.placements {
            let whole = |q: Quarters| {
                let (n, d) = q.ratio();
                assert_eq!(d, 1);
                u32::try_from(n).expect("whole beats in the line")
            };
            let start = whole(p.at);
            assert!(start >= end);
            end = start + whole(p.length);
            for beat in start..end {
                heard[track][beat as usize] = Some((p.clip, (whole(p.offset) + beat - start) % 4));
            }
        }
    }
    assert_eq!(heard, expected);
}

#[test]
fn a_failed_move_leaves_the_originals_and_their_destinations_alone() {
    let d = 1_i128 << 80;
    let mut before = song();
    let voice = Placement {
        length: Quarters::from_ratio(2 * d + 3, d).unwrap(),
        ..place(1, 0, 1)
    };
    let keys = place(0, 5, 1);
    before.tracks[0].placements = vec![
        place(0, 0, 1),
        Placement {
            at: Quarters::from_ratio(d + 1, d).unwrap(),
            ..place(0, 0, 2)
        },
        place(1, 5, 2),
    ];
    before.tracks[1].placements = vec![voice, keys];
    before.song(48_000).expect("each placement fits on its own");
    // Moving up would cover one clip and cut a second. Only the distance
    // between the new end and the second start overflows.
    for selected in [vec![voice], vec![keys, voice], vec![voice, keys]] {
        let on = |track| selected.iter().map(|&p| (track, p)).collect();
        let mut history = History::new(before.clone());
        apply(&mut history, on(1), on(0));
        assert_eq!(history.now(), &before);
        assert_eq!(ids(history.now()), ids(&before));
        assert!(!history.undo());
    }
}

#[test]
fn one_bad_destination_cancels_a_move_and_preserves_redo() {
    let mut before = song();
    let keys = place(0, 0, 1);
    let voice = place(1, 2, 1);
    before.tracks[0].placements.push(keys);
    before.tracks[1].placements.push(voice);
    let sources = vec![(0, keys), (1, voice)];
    let mut history = History::new(before.clone());
    apply(&mut history, sources.clone(), vec![(1, keys), (2, voice)]);
    assert!(history.undo());
    let too_long = Placement {
        length: Quarters::from_ratio(i128::MAX, 1).unwrap(),
        ..voice
    };
    for bad in [(usize::MAX, voice), (2, too_long)] {
        apply(&mut history, sources.clone(), vec![(1, keys), bad]);
        assert_eq!(history.now(), &before);
        assert_eq!(ids(history.now()), [keys.id, voice.id]);
        assert!(!history.undo());
    }
    assert!(history.redo());
    assert_eq!(history.now().tracks[1].placements, [keys]);
    assert_eq!(history.now().tracks[2].placements, [voice]);
}

#[test]
fn even_the_pieces_left_by_a_move_must_have_representable_ends() {
    let mut before = song();
    let old = Placement {
        at: Quarters::from_ratio(1, 1_i128 << 80).unwrap(),
        ..place(0, 0, 4)
    };
    let voice = place(1, 1, 1);
    before.tracks[0].placements.push(old);
    before.tracks[1].placements.push(voice);
    before.song(48_000).expect("the original ends fit");
    // The first piece has a legal length but adding it back to its
    // start would multiply two denominators of 2^80.
    let mut history = History::new(before.clone());
    apply(&mut history, vec![(1, voice)], vec![(0, voice)]);
    assert_eq!(history.now(), &before);
    assert!(!history.undo());
}

#[test]
fn a_stale_source_does_not_turn_a_move_into_a_copy() {
    let mut before = song();
    let keys = place(0, 0, 1);
    let voice = place(1, 2, 1);
    before.tracks[0].placements.push(keys);
    before.tracks[1].placements.push(voice);
    let stale = Placement {
        at: q(3, 1),
        ..voice
    };
    for selected in [vec![(1, stale)], vec![(0, keys), (1, stale)]] {
        let mut history = History::new(before.clone());
        let moved = selected.iter().map(|&(track, p)| (track + 1, p)).collect();
        apply(&mut history, selected, moved);
        assert_eq!(ids(history.now()), [keys.id, voice.id]);
        assert_eq!(history.now(), &before);
        assert!(!history.undo());
    }
}

#[test]
fn an_old_selection_cannot_delete_or_move_an_identical_paste() {
    let mut original = song();
    let old = place(0, 0, 1);
    let live = place(1, 2, 1);
    original.tracks[0].placements.push(old);
    original.tracks[1].placements.push(live);

    for moving in [false, true] {
        for group in [false, true] {
            let mut history = History::new(original.clone());
            apply(&mut history, vec![(0, old)], vec![]);
            let paste = history.now().paste(vec![(0, old)]).unwrap();
            history.edit(paste.name(), |project| project.apply(&paste));
            let fresh = history.now().tracks[0].placements[0];
            assert_ne!(fresh.id, old.id);
            assert_eq!(fresh, old);
            let mut remove = vec![(0, old)];
            if group {
                remove.push((1, live));
            }
            assert!(!history.now().still_selected(&remove));
            let add = if moving {
                remove.iter().map(|&(track, p)| (track + 1, p)).collect()
            } else {
                Vec::new()
            };
            apply(&mut history, remove, add);
            assert_eq!(ids(history.now()), [fresh.id, live.id]);
            assert!(history.now().still_selected(&[(0, fresh), (1, live)]));
            assert!(history.undo(), "Undo must remove the paste");
            assert_eq!(ids(history.now()), [live.id]);
            assert!(history.redo());
            assert_eq!(ids(history.now()), [fresh.id, live.id]);
        }
    }
}
