//! Groove copies timing and accents, independently of the sources.
use project::{Clip, Edit, Groove, History, Hit, Note, Project};
use timing::Quarters;
use touch::{Tuning, Velocity};

fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("an exact beat")
}

fn strike(key: u8, at: Quarters, speed: u16) -> Note {
    Note {
        at,
        key,
        length: q(1, 32),
        velocity: Velocity::new(speed),
        release: Velocity::new(38_731),
        tuning: Tuning::new(-3_551),
        ..Note::default()
    }
}

fn clip(notes: Vec<Note>) -> Clip {
    Clip {
        length: q(16, 1),
        notes,
        ..Clip::default()
    }
    .numbered()
}

fn score(clips: Vec<Clip>) -> Project {
    Project {
        clips: clips.into(),
        ..Project::default()
    }
}

fn hits(project: &Project) -> Vec<Hit> {
    project
        .clips
        .iter()
        .flat_map(|clip| {
            clip.notes.iter().cloned().map(move |note| Hit {
                clip: clip.id,
                note,
            })
        })
        .collect()
}

fn pattern(steps: Vec<Note>, grid: Quarters) -> Groove {
    let from = score(vec![clip(steps)]);
    from.copy_groove(&hits(&from), grid, q(4, 1))
        .expect("a bar")
}

fn values(after: &[Hit]) -> Vec<(Quarters, u16)> {
    after
        .iter()
        .map(|hit| (hit.note.at, hit.note.velocity.get()))
        .collect()
}

#[test]
fn two_clips_move_as_one_with_independent_timing_and_accent() {
    // The second sixteenth is 100 frames late at 48 kHz and 120 BPM.
    let groove = pattern(vec![strike(61, q(61, 240), 50_001)], q(1, 4));
    let mut low = strike(42, q(1, 4), 20_000);
    low.extra = project::NoteExtra::with_fields(
        serde_json::from_value(serde_json::json!({"next": ["clip", 7]})).unwrap(),
    );
    let p = score(vec![
        clip(vec![low.clone(), strike(51, q(1, 2), 12_345)]),
        clip(vec![
            strike(65, q(1, 4), 40_000),
            strike(72, q(17, 4), 50_002),
        ]),
    ]);
    let selected = hits(&p);
    let preview = p.preview_groove(&selected, &groove, 50, 50).unwrap();
    assert_eq!(
        values(&preview),
        [
            (q(121, 480), 25_001),
            (q(1, 2), 12_345),
            (q(121, 480), 45_001),
            (q(2041, 480), 50_001),
        ]
    );
    let edit = p.groove(&selected, &groove, 100, 0).unwrap();
    assert_eq!(edit.name(), "Apply groove");
    let Edit::Chord(plan) = &edit else {
        panic!("one note edit")
    };
    assert_eq!(
        values(plan.after()),
        [
            (q(61, 240), 20_000),
            (q(1, 2), 12_345),
            (q(61, 240), 40_000),
            (q(1021, 240), 50_002)
        ]
    );
    let mut h = History::new(p.clone());
    h.edit(edit.name(), |p| p.apply(&edit));
    low.at = q(61, 240);
    assert_eq!(h.now().clips[0].notes[0], low);
    let saved = Project::from_text(&h.now().to_text()).unwrap();
    assert_eq!(saved.clips, h.now().clips);
    assert!(h.undo());
    assert_eq!(h.now(), &p);
    assert!(!h.undo());
    assert!(h.redo());
    assert_eq!(h.now().clips, saved.clips);
}

#[test]
fn a_chord_at_one_start_counts_once_and_selection_order_does_not_vote() {
    let from = score(vec![
        // Three observations of step two with delays of 1, 2 and 3 / 48.
        clip(vec![
            strike(56, q(13, 48), 52_000),
            strike(57, q(13, 48), 44_000),
            strike(58, q(13, 48), 40_000),
            strike(56, q(206, 48), 60_000),
        ]),
        clip(vec![
            strike(62, q(13, 48), 55_000),
            strike(62, q(399, 48), 32_000),
        ]),
    ]);
    let mut selected = hits(&from);
    let first = from.copy_groove(&selected, q(1, 4), q(4, 1)).unwrap();
    selected.reverse();
    let second = from.copy_groove(&selected, q(1, 4), q(4, 1)).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.len(), 1);
    let target = score(vec![clip(vec![strike(44, q(49, 4), 10_000)])]);
    let got = target
        .preview_groove(&hits(&target), &first, 100, 100)
        .unwrap();
    assert_eq!(values(&got), [(q(295, 24), 55_000)]);
}

#[test]
fn an_early_downbeat_can_move_left_without_going_before_the_clip() {
    let groove = pattern(vec![strike(64, q(95, 24), 9_000)], q(1, 3));
    let p = score(vec![clip(vec![
        strike(62, q(0, 1), 20_000),
        strike(62, q(4, 1), 20_000),
        strike(62, q(49, 6), 20_000),
    ])]);
    let got = p.preview_groove(&hits(&p), &groove, 100, 100).unwrap();
    // The last note is halfway to the next triplet. That later step is empty.
    assert_eq!(
        values(&got),
        [(q(0, 1), 9_000), (q(95, 24), 9_000), (q(49, 6), 20_000)]
    );
}

#[test]
fn a_neighbour_and_a_quiet_note_each_limit_the_whole_chord() {
    let groove = pattern(vec![strike(65, q(5, 16), 2_000)], q(1, 4));
    let p = score(vec![
        clip(vec![strike(50, q(1, 4), 1), strike(50, q(19, 64), 60_000)]),
        clip(vec![strike(78, q(1, 4), 31_234)]),
    ]);
    let mut selected = hits(&p);
    selected.remove(1);
    let got = p.preview_groove(&selected, &groove, 100, 100).unwrap();
    assert_eq!(values(&got), [(q(17, 64), 1), (q(17, 64), 31_234)]);
    let edit = p.groove(&selected, &groove, 100, 100).unwrap();
    let mut changed = p.clone();
    changed.clips[0].notes[1].at = q(9, 32);
    let expect = changed.clone();
    changed.apply(&edit);
    assert_eq!(
        changed, expect,
        "the changed neighbour invalidates both clips"
    );
}

#[test]
fn a_changed_source_or_an_unusable_division_never_partially_edits_a_clip() {
    let p = score(vec![
        clip(vec![strike(59, q(1, 4), 12_345)]),
        clip(vec![strike(58, q(1, 4), 44_101)]),
    ]);
    let before = hits(&p);
    for (step, bar) in [
        (q(0, 1), q(4, 1)),
        (q(-1, 4), q(4, 1)),
        (q(1, 4), q(0, 1)),
        (q(1, 3), q(7, 2)),
        (q(5, 1), q(4, 1)),
    ] {
        p.copy_groove(&before, step, bar)
            .expect_err("a whole number of steps");
    }
    p.copy_groove(&[], q(1, 4), q(4, 1)).expect_err("empty");
    let groove = pattern(vec![strike(60, q(5, 16), 27_000)], q(1, 4));
    let mut stale = before.clone();
    stale[0].note.release = Velocity::NONE;
    p.copy_groove(&stale, q(1, 4), q(4, 1)).expect_err("stale");
    p.groove(&stale, &groove, 100, 100).expect_err("stale");
    for (a, b) in [(101, 0), (0, 101), (255, 255)] {
        p.preview_groove(&before, &groove, a, b)
            .expect_err("percentage");
        p.groove(&before, &groove, a, b).expect_err("percentage");
    }
    let mut h = History::new(p.clone());
    for (amount, word) in [(100, "change"), (0, "no change")] {
        let edit = p.groove(&before, &groove, amount, 0).unwrap();
        let redo = h.redo_step();
        h.edit(word, |p| p.apply(&edit));
        if amount == 100 {
            assert!(h.undo());
        } else {
            assert!(redo.is_some());
            assert_eq!(h.redo_step(), redo);
        }
    }
}

#[test]
fn the_nearest_triplet_and_a_small_push_repeat_every_three_quarters() {
    // A sixteenth triplet is one sixth of a quarter. A tie on input goes to the
    // next step. The lower middle of two offsets is the earlier one.
    let p = score(vec![clip(vec![
        strike(42, q(1, 12), 31_000),
        strike(43, q(19, 6), 38_000),
        strike(44, q(29_003, 10_000), 20_000),
    ])]);
    let g = p.copy_groove(&hits(&p), q(1, 6), q(3, 1)).unwrap();
    let target = score(vec![clip(vec![
        strike(50, q(37, 6), 15_000),
        strike(51, q(53, 6), 14_000),
    ])]);
    let got = target.preview_groove(&hits(&target), &g, 100, 100).unwrap();
    assert_eq!(
        values(&got),
        [(q(73, 12), 31_000), (q(89_003, 10_000), 20_000)]
    );
}

#[test]
fn a_large_number_of_steps_needs_room_only_for_the_played_ones() {
    let p = score(vec![clip(vec![strike(66, q(1, 2), 33_333)])]);
    let g = p
        .copy_groove(&hits(&p), q(1, 1_000_000_000), q(4, 1))
        .unwrap();
    assert_eq!(g.len(), 1);
    let target = score(vec![clip(vec![strike(50, q(17, 2), 65_535)])]);
    let got = target.preview_groove(&hits(&target), &g, 0, 50).unwrap();
    assert_eq!(values(&got), [(q(17, 2), 49_434)]);
}

#[test]
fn an_early_or_late_step_blends_in_exact_time_at_every_strength() {
    // One tick is 1/48 of a quarter. Sum using hundredths of that tick.
    // Across three bars, include both halves of the step and exact ties.
    for offset in [-6, -5, -1, 0, 1, 5] {
        let groove = pattern(vec![strike(64, q(24 + offset, 48), 17_511)], q(1, 4));
        for bar in 0..3 {
            for played in -6..6 {
                let line = bar * 192 + 24;
                let p = score(vec![clip(vec![strike(51, q(line + played, 48), 44_232)])]);
                let selected = hits(&p);
                for amount in 0..=100 {
                    let got = p
                        .preview_groove(&selected, &groove, amount, amount)
                        .unwrap();
                    let expected = q(
                        100 * (line + played) + i64::from(amount) * (offset - played),
                        4_800,
                    );
                    let velocity = 44_232 - (26_721 * u32::from(amount) + 50) / 100;
                    assert_eq!(got[0].note.at, expected);
                    assert_eq!(u32::from(got[0].note.velocity.get()), velocity);
                }
            }
        }
    }
}

#[test]
fn selected_neighbours_leave_each_other_room_and_never_reorder_in_the_file() {
    // Copy an attack 1/16 late for beat two. Three notes on one key
    // want to go there, the later one already at the target.
    let groove = pattern(vec![strike(60, q(17, 16), 30_000)], q(1, 4));
    let mut middle = strike(43, q(31, 32), 19_000);
    middle.length = q(1, 16);
    let p = score(vec![
        clip(vec![
            middle,
            strike(43, q(17, 16), 27_000),
            strike(43, q(15, 16), 14_000),
        ]),
        clip(vec![strike(65, q(15, 16), 35_000)]),
    ]);
    let mut selected = hits(&p);
    selected.reverse();
    let mut changed = p.clone();
    changed.apply(&p.groove(&selected, &groove, 100, 0).unwrap());
    let after = hits(&changed);
    assert_eq!(
        values(&after),
        [
            (q(1, 1), 19_000),
            (q(17, 16), 27_000),
            (q(31, 32), 14_000),
            (q(31, 32), 35_000)
        ]
    );
    assert_eq!(after[0].note.length, q(1, 16));
    assert_ne!(changed, p);
    assert_eq!(p.clips[0].notes[0].at, q(31, 32));
}

#[test]
fn the_end_of_a_shorter_clip_stops_every_key_but_leaves_room_for_accents() {
    let groove = pattern(vec![strike(61, q(9, 8), 65_535)], q(1, 2));
    let mut short = clip(vec![strike(60, q(1, 1), 31_000)]);
    short.length = q(17, 16);
    let p = score(vec![short, clip(vec![strike(55, q(1, 1), 0)])]);
    let got = p.preview_groove(&hits(&p), &groove, 100, 100).unwrap();
    assert_eq!(values(&got), [(q(33, 32), 65_535), (q(33, 32), 34_535)]);
}

#[test]
fn an_unrepresentable_step_or_a_repeated_note_is_an_error() {
    let p = score(vec![clip(vec![strike(60, q(1, 4), 31_000)])]);
    let tiny = Quarters::from_ratio(1, i128::MAX).unwrap();
    p.copy_groove(&hits(&p), tiny, q(4, 1))
        .expect_err("too many steps");
    let groove = pattern(vec![strike(61, q(61, 240), 40_000)], q(1, 4));
    let mut duplicate = hits(&p);
    duplicate.push(duplicate[0].clone());
    p.copy_groove(&duplicate, q(1, 4), q(4, 1))
        .expect_err("repeated source");
    p.groove(&duplicate, &groove, 100, 100)
        .expect_err("repeated target");
}

#[test]
fn a_seven_eight_pattern_can_be_drawn_even_after_the_original_was_discarded() {
    let groove = {
        let p = score(vec![clip(vec![
            strike(50, q(9, 16), 52_428),
            strike(62, q(333, 96), 17_476),
            strike(66, q(15, 2), 62_000),
        ])]);
        p.copy_groove(&hits(&p), q(1, 4), q(7, 2)).unwrap()
    };
    assert!(!groove.is_empty());
    assert_eq!(groove.step(), q(1, 4));
    assert_eq!(groove.steps(), 14);
    let shown: Vec<_> = groove
        .accents()
        .map(|(index, by, peak)| (index, by, peak.get()))
        .collect();
    // Just before step one, and the lower of the two at step three.
    assert_eq!(shown, [(0, q(-1, 32), 17_476), (2, q(0, 1), 52_428)]);
}
