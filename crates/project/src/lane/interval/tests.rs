//! The expected edges are written out in beats, independently of the player.

use super::{Point, Quarters, Replacement, Step, splice};

fn q(n: i64) -> Quarters {
    Quarters::new(n, 1).unwrap()
}

fn put(from: i64, to: i64, delta: i64) -> Replacement {
    Replacement {
        from: q(from),
        to: q(to),
        shift: Some(q(delta)),
    }
}

fn clear(from: i64, to: i64) -> Replacement {
    Replacement {
        from: q(from),
        to: q(to),
        shift: None,
    }
}

fn hold(at: i64, value: f64) -> Step {
    Step::new(q(at), value)
}

fn line(at: i64, value: f64) -> Step {
    Step::line(q(at), value)
}

fn points(steps: &[Step], edits: &[Replacement]) -> Vec<(Step, Option<usize>)> {
    splice(steps, Some(0.0), edits)
        .unwrap()
        .into_iter()
        .map(|p| (p.step, p.source))
        .collect()
}

#[test]
fn an_interval_without_points_carries_both_ends_of_its_line() {
    // [1,3) of the first ramp goes to [5,7) of a much steeper one.
    let steps = [line(0, 0.0), line(4, 4.0), hold(8, 36.0)];
    let piece = |mut step: Step, offset, from, to| {
        step.source_line = Some(std::sync::Arc::new(model::SourceLine {
            length: q(4),
            offset: q(offset),
            from,
            to,
        }));
        step
    };
    assert_eq!(
        points(&steps, &[put(5, 7, 4)]),
        [
            (steps[0].clone(), Some(0)),
            (piece(steps[1].clone(), 0, 4.0, 36.0), Some(1)),
            (hold(5, 12.0), None),
            (piece(line(5, 1.0), 1, 0.0, 4.0), None),
            (hold(7, 3.0), None),
            (piece(line(7, 28.0), 3, 4.0, 36.0), None),
            (steps[2].clone(), Some(2)),
        ]
    );
    assert_eq!(
        points(&steps, &[clear(1, 3)]),
        [
            (piece(steps[0].clone(), 0, 0.0, 4.0), Some(0)),
            (hold(1, 1.0), None),
            (piece(line(3, 3.0), 3, 0.0, 4.0), None),
            (steps[1].clone(), Some(1)),
            (steps[2].clone(), Some(2)),
        ]
    );
}

#[test]
fn a_jump_belongs_to_its_own_beat_and_only_the_arrival_ends_a_line() {
    let steps = [
        line(0, 0.0),
        hold(1, 1.0),
        line(1, 4.0),
        hold(2, 6.0),
        line(2, 8.0),
        hold(3, 10.0),
        line(3, 12.0),
        hold(5, 16.0),
        line(5, 20.0),
        hold(7, 28.0),
        hold(7, 30.0),
        hold(8, 30.0),
    ];
    // Every real point on the two copied beats owns its own extra fields.
    // At 5 the former ramp must still see 16. At 7 both existing points stay.
    assert_eq!(
        points(&steps, &[put(5, 7, 4), clear(1, 3)]),
        [
            (steps[0].clone(), Some(0)),
            (hold(1, 1.0), None),
            (steps[5].clone(), Some(5)),
            (steps[6].clone(), Some(6)),
            (hold(5, 16.0), None),
            (hold(5, 1.0), Some(1)),
            (line(5, 4.0), Some(2)),
            (hold(6, 6.0), Some(3)),
            (line(6, 8.0), Some(4)),
            (hold(7, 10.0), None),
            (steps[9].clone(), Some(9)),
            (steps[10].clone(), Some(10)),
            (steps[11].clone(), Some(11)),
        ]
    );
}

#[test]
fn a_cut_holds_the_left_side_even_when_pasting_over_its_start() {
    let steps = [hold(0, 1.0), hold(2, 9.0), hold(3, 7.0), hold(5, 3.0)];
    // Move [2,5) left two quarters. The uncovered [3,5) keeps the 1.0
    // from before the cut. None of the copied data comes from the cleared lane.
    let expected = [
        (hold(0, 9.0), Some(1)),
        (hold(1, 7.0), Some(2)),
        (hold(3, 1.0), None),
        (steps[3].clone(), Some(3)),
    ];
    assert_eq!(points(&steps, &[put(0, 3, -2), clear(2, 5)]), expected);
    assert_eq!(points(&steps, &[clear(2, 5), put(0, 3, -2)]), expected);
}

#[test]
fn adjacent_clips_are_one_interval_and_gaps_keep_repeated_holds() {
    let steps = [
        hold(0, 1.0),
        hold(1, 2.0),
        hold(2, 3.0),
        hold(3, 3.0),
        hold(4, 3.0),
        hold(5, 6.0),
        hold(6, 7.0),
        hold(7, 9.0),
    ];
    let edits = [
        put(10, 11, 5),
        clear(5, 6),
        put(7, 8, 6),
        clear(2, 3),
        put(8, 9, 6),
        clear(1, 2),
    ];
    assert_eq!(
        points(&steps, &edits),
        [
            (steps[0].clone(), Some(0)),
            (steps[3].clone(), Some(3)),
            (steps[4].clone(), Some(4)),
            (steps[6].clone(), Some(6)),
            (hold(7, 2.0), Some(1)),
            (hold(8, 3.0), Some(2)),
            (hold(9, 9.0), None),
            (hold(10, 6.0), Some(5)),
            (hold(11, 9.0), None),
        ]
    );
}

#[test]
fn unknown_is_possible_only_before_any_instruction() {
    let steps = [hold(2, 4.0), hold(3, 6.0), hold(5, 8.0)];
    // Remove the first step without inventing an initial setting.
    assert_eq!(
        splice(&steps, None, &[clear(2, 3)]).unwrap(),
        [
            Point {
                copied: false,
                step: steps[1].clone(),
                source: Some(1)
            },
            Point {
                copied: false,
                step: steps[2].clone(),
                source: Some(2)
            }
        ]
    );
    // A destination that writes before the first point would have to
    // restore an unknown value. A source that starts blank needs it too.
    for edit in [put(0, 1, -2), put(4, 5, 4)] {
        let why = splice(&steps, None, &[edit]).unwrap_err();
        assert!(why.contains("plugin"), "{why}");
    }
    // Nothing needs restoring if a real point takes over at the end.
    assert_eq!(
        splice(&steps, None, &[put(1, 2, -2)]).unwrap()[0],
        Point {
            copied: true,
            step: hold(1, 6.0),
            source: Some(1)
        }
    );
    assert_eq!(splice(&[], None, &[put(1, 3, 1)]).unwrap(), []);
}

#[test]
fn a_move_by_a_fraction_keeps_each_stored_value_bit_for_bit() {
    let first = Quarters::new(1, 3).unwrap();
    let last = Quarters::new(2, 3).unwrap();
    let steps = [
        Step::new(first, 12.0 / 127.0),
        Step::new(last, -0.0),
        hold(1, 1.0),
    ];
    let copy = Replacement {
        from: Quarters::new(5, 6).unwrap(),
        to: Quarters::new(3, 2).unwrap(),
        shift: Some(Quarters::new(1, 2).unwrap()),
    };
    let made = splice(&steps, Some(0.0), &[copy]).unwrap();
    let at = |i: usize| {
        (
            made[i].step.at,
            made[i].step.value.to_bits(),
            made[i].source,
        )
    };
    assert_eq!(
        at(2),
        (
            Quarters::new(5, 6).unwrap(),
            (12.0_f64 / 127.0).to_bits(),
            Some(0)
        )
    );
    assert_eq!(
        at(3),
        (Quarters::new(7, 6).unwrap(), (-0.0_f64).to_bits(), Some(1))
    );
    assert_eq!(
        at(4),
        (Quarters::new(3, 2).unwrap(), 1.0_f64.to_bits(), None)
    );
}

// Count sixteenths of a whole note, four to each quarter. The lane is
// piecewise integral on that grid. The last line has no target and holds.
fn original(t: i32) -> i32 {
    match t {
        0..4 => t,
        4..8 => 16 - t,
        8..12 => 8,
        12..20 => t - 10,
        20..24 => 1,
        _ => -8,
    }
}

fn left(t: i32) -> i32 {
    match t {
        4 => 4,
        12 => 8,
        20 => 10,
        24 => 1,
        _ => original(t),
    }
}

fn tick(t: i32) -> Quarters {
    Quarters::new(i64::from(t), 4).unwrap()
}

fn ticks(at: Quarters) -> i32 {
    let (top, bottom) = at.ratio();
    assert_eq!(top * 4 % bottom, 0);
    i32::try_from(top * 4 / bottom).unwrap()
}

// Cross multiply to test the line through the two written points. All
// operands are small integers, so even steep lines need no tolerance.
#[track_caller]
fn check(out: &[Point], t: i32, value: i32) {
    let next = out.partition_point(|p| p.step.at <= tick(t));
    let Some(p) = out[..next].last() else {
        assert_eq!(value, 0);
        return;
    };
    let from = &p.step;
    let value = f64::from(value);
    if let Some(q) = out.get(next).filter(|_| from.line) {
        let delta = f64::from(t - ticks(from.at));
        let length = f64::from(ticks(q.step.at) - ticks(from.at));
        assert_eq!(
            (value - from.value) * length,
            (q.step.value - from.value) * delta,
            "tick {t}"
        );
    } else {
        assert_eq!(value, from.value, "tick {t}");
    }
}

#[test]
fn every_copy_and_move_on_half_quarters_over_two_bars() {
    let lane = [
        line(0, 0.0),
        hold(1, 4.0),
        line(1, 12.0),
        hold(2, 8.0),
        line(3, 2.0),
        hold(5, 10.0),
        hold(5, 1.0),
        line(6, -8.0),
    ];
    let mut tried = 0;
    for length in (2..=32).step_by(2) {
        for source in (0..=32 - length).step_by(2) {
            for dest in (0..=32 - length).step_by(2) {
                let copy = Replacement {
                    from: tick(dest),
                    to: tick(dest + length),
                    shift: Some(tick(dest - source)),
                };
                let cut = Replacement {
                    from: tick(source),
                    to: tick(source + length),
                    shift: None,
                };
                for moving in [false, true] {
                    let edits = [copy, cut];
                    let edits = &edits[..if moving { 2 } else { 1 }];
                    let out = splice(&lane, Some(0.0), edits).unwrap();
                    assert!(out.is_sorted_by_key(|p| p.step.at));
                    for t in 0..=34 {
                        let expected = if (dest..dest + length).contains(&t) {
                            original(t - dest + source)
                        } else if moving && (source..source + length).contains(&t) {
                            left(source)
                        } else {
                            original(t)
                        };
                        check(&out, t, expected);
                    }
                    tried += 1;
                }
            }
        }
    }
    assert_eq!(tried, 2992);
}

#[test]
fn copying_a_copy_always_reads_the_unchanged_lane() {
    let lane = [hold(0, 1.0), hold(1, 2.0), hold(2, 3.0), hold(3, 4.0)];
    let edits = [put(2, 3, 1), put(1, 2, 1), put(0, 1, -2)];
    assert_eq!(
        points(&lane, &edits),
        [
            (hold(0, 3.0), Some(2)),
            (hold(1, 1.0), Some(0)),
            (hold(2, 2.0), Some(1)),
            (lane[3].clone(), Some(3)),
        ]
    );
}

#[test]
fn conflicting_sources_and_unrepresentable_edges_refuse_the_whole_edit() {
    let steps = [line(0, 1.0), hold(2, 2.0)];
    for edit in [put(0, 1, 1), clear(-1, 1), clear(2, 2)] {
        assert!(splice(&steps, Some(0.0), &[edit]).err().is_some());
    }
    assert!(
        splice(&steps, Some(0.0), &[put(3, 6, 1), put(5, 8, 2)])
            .err()
            .is_some()
    );
    let bottom = 1_i128 << 65;
    let at = Quarters::from_ratio(1, bottom).unwrap();
    let next = Quarters::from_ratio(1, bottom - 1).unwrap();
    let cut = Replacement {
        from: next,
        to: q(1),
        shift: None,
    };
    let steps = [Step::line(at, 1.0), hold(2, 2.0)];
    assert_eq!(splice(&steps, Some(0.0), &[cut]).err(), Some(super::RANGE));
}

#[test]
fn many_destinations_share_a_single_copy_budget() {
    let steps = vec![hold(0, 1.0); 1024];
    let edits: Vec<_> = (1..=257).map(|n| put(n, n + 1, n)).collect();
    assert_eq!(splice(&steps, Some(0.0), &edits).err(), Some(super::LIMIT));
}

#[test]
fn the_player_switches_at_both_edges_even_between_grid_ticks() {
    use model::{Performance, Song};
    use timing::{Occurrence, Tempo, TempoMap};

    // Paste [1, 2½) of a rising ramp over [5, 6½) of the falling one.
    // At 24,000 frames per quarter the restore falls halfway between ticks.
    let steps = [line(0, 0.0), line(4, 1.0), hold(8, 0.0)];
    let paste = Replacement {
        from: q(5),
        to: Quarters::new(13, 2).unwrap(),
        shift: Some(q(4)),
    };
    let pasted = splice(&steps, Some(0.0), &[paste]).unwrap();
    let lane = pasted.into_iter().map(|point| point.step.into()).collect();
    let tempo = Tempo::new(48_000, 120, 1).unwrap();
    let map = TempoMap::steady(tempo).unwrap();
    let song = Song::new(map, vec![], vec![])
        .unwrap()
        .with_controls(vec![lane])
        .unwrap();
    let mut live = Performance::new(&song);
    let mut edges = Vec::new();
    for end in (2_400..160_000).step_by(256) {
        for (at, value) in live.play_control(&song, 0, Occurrence::new(end)).unwrap() {
            let frame = at.get();
            if frame % 64 != 0 || frame == 120_000 {
                edges.push((frame, value));
            }
        }
    }
    assert_eq!(edges, [(120_000, 0.25), (156_000, 0.375)]);
}
