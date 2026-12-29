//! On the same beat, a line arrives at the first point. Playback continues
//! from the last. A hand turn or a loop may begin on that very beat.

use model::{Performance, Song, Step};
use timing::{Loop, Occurrence, Quarters, Tempo, TempoMap};

fn beat(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn sweep() -> Song {
    let tempo = Tempo::new(48_000, 120, 1).expect("desktop rate");
    let map = TempoMap::steady(tempo).expect("a steady song");
    let points = vec![
        Step::line(beat(0), 0.0),
        Step::new(beat(4), 1.0),
        Step::new(beat(4), -0.5),
        Step::new(beat(4), 0.25),
        Step::new(beat(6), 0.75),
    ];
    Song::new(map, vec![], vec![])
        .expect("an empty song")
        .with_controls(vec![points])
        .expect("one jump")
}

/// Check every 64-frame change on an untouched line, including the
/// single transition at its end. The start is the previous known value.
fn check(mut live: Performance, song: &Song, end: i64, size: i64, expected: &[(i64, f64)]) {
    let mut to = 0;
    let mut wanted = expected.iter().copied();
    while to < end {
        to = (to + size).min(end);
        let changes = live
            .play_control(song, 0, Occurrence::new(to))
            .expect("timed changes");
        for (at, value) in changes {
            assert_eq!(
                Some((at.get(), value)),
                wanted.next(),
                "block {size}, up to {to}"
            );
        }
    }
    assert_eq!(wanted.next(), None, "missing change at block size {size}");
}

fn ramp(base: i64) -> Vec<(i64, f64)> {
    (1..1_500_i32)
        .map(|i| (base + i64::from(i) * 64, f64::from(i) / 1_500.0))
        .collect()
}

#[test]
fn the_arriving_value_survives_a_loop_and_writing_out_all_passes() {
    let song = sweep();
    let region = Loop::new(beat(0), beat(4)).unwrap();
    let mut expected = ramp(0);
    expected.push((96_000, 0.0));
    expected.extend(ramp(96_000));
    for block in [32, 64, 128, 256, 512, 1024, 1919] {
        let live = Performance::new(&song).in_loop(region).unwrap();
        let captured = live.capture(&song, beat(8)).unwrap();
        check(live, &song, 192_000, block, &expected);
        check(
            Performance::new(&captured),
            &captured,
            192_000,
            block,
            &expected,
        );
    }
}

#[test]
fn a_turn_on_a_jump_cannot_change_the_ramp_in_live_play_or_any_take() {
    let song = sweep();
    let mut expected = ramp(0);
    expected.push((96_000, 0.875));
    let mut live = Performance::new(&song);
    live.turn(&song, 0, 0.875, beat(4)).unwrap();
    let take = live.take(&song, beat(6)).unwrap();
    check(live, &song, 144_000, 256, &expected);
    check(Performance::new(&take), &take, 144_000, 256, &expected);
    assert_eq!(take.value_at(0, beat(6)), Some(0.75));

    let region = Loop::new(beat(1), beat(6)).unwrap();
    let mut pass = Performance::new(&song).in_loop(region).unwrap();
    pass.turn(&song, 0, 0.875, beat(9)).unwrap();
    let takes = pass.takes(&song, beat(11)).unwrap();
    assert_eq!(takes.len(), 2);
    assert_eq!(takes[0].song.control(0), song.control(0));
    let second = &takes[1].song;
    check(Performance::new(second), second, 144_000, 256, &expected);
}

#[test]
fn a_turn_before_a_loop_starts_does_not_bend_a_line_leading_into_its_later_passes() {
    let song = sweep();
    let region = Loop::new(beat(4), beat(6)).unwrap();
    let mut live = Performance::new(&song).in_loop(region).unwrap();
    live.turn(&song, 0, 0.875, beat(3)).unwrap();
    let takes = live.takes(&song, beat(8)).unwrap();
    let mut expected = ramp(0);
    expected.push((96_000, 0.875));
    let second = &takes[1].song;
    check(Performance::new(second), second, 144_000, 256, &expected);
}

#[test]
fn a_turn_can_start_exactly_where_a_loop_with_a_jump_ends() {
    let song = sweep();
    let region = Loop::new(beat(0), beat(4)).unwrap();
    let mut live = Performance::new(&song).in_loop(region).unwrap();
    live.turn(&song, 0, 0.875, beat(4)).unwrap();
    let mut expected = ramp(0);
    expected.push((96_000, 0.875));
    check(live, &song, 144_000, 256, &expected);
}
