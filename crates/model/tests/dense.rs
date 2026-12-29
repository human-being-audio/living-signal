//! A control played a little at a time. At this tempo a quarter lasts
//! 24,000 frames and a sixty-fourth of a quarter lasts 375.

use model::{Performance, Song, Step};
use timing::{Loop, Occurrence, Quarters, Tempo, TempoMap};

fn lane(steps: Vec<Step>) -> Song {
    let tempo = Tempo::new(48_000, 120, 1).expect("a desktop tempo");
    let map = TempoMap::steady(tempo).expect("a steady map");
    Song::new(map, vec![], vec![])
        .expect("an empty song")
        .with_controls(vec![steps])
        .expect("one lane")
}

fn point(n: i64) -> Quarters {
    Quarters::new(n, 64).expect("a small fraction")
}

fn read(mut live: Performance, song: &Song, from: i64, until: i64, size: i64) -> Vec<(i64, f64)> {
    let mut out = Vec::new();
    let mut frame = from;
    while frame < until {
        frame = (frame + size).min(until);
        let changes = live
            .play_control(song, 0, Occurrence::new(frame))
            .expect("a playable block");
        out.extend(changes.into_iter().map(|(at, value)| (at.get(), value)));
    }
    out
}

#[test]
fn a_distant_point_is_converted_to_a_frame_only_when_it_falls_due() {
    // The beat is representable, but its frame cannot fit in an i64.
    let far = Quarters::new(i64::MAX, 1).unwrap();
    let song = lane(vec![
        Step::line(Quarters::ZERO, 0.0),
        Step::new(point(1), 1.0),
        Step::new(far, 0.0),
    ]);
    let expected = vec![(64, 64.0 / 375.0), (128, 128.0 / 375.0)];
    assert_eq!(read(Performance::new(&song), &song, 0, 192, 64), expected);
}

#[test]
fn ramps_and_jumps_follow_the_song_grid_through_seeks_and_short_loops() {
    let mut steps = vec![Step::line(Quarters::ZERO, 0.0)];
    for i in 1..=256 {
        steps.push(Step::new(point(i), 1.0));
        steps.push(Step::line(point(i), 0.0));
    }
    let song = lane(steps);
    let region = Loop::new(Quarters::ZERO, point(23)).unwrap();
    for start in [137, 374, 375, 8_623, 8_625, 8_626] {
        let until = start + 19_200;
        let expected: Vec<_> = (start..until)
            .filter(|&t| t == start || t % 64 == 0 || t % 375 == 0)
            .filter(|&t| t != start || t % 375 != 0)
            .map(|t| (t, f64::from(i32::try_from(t % 375).unwrap()) / 375.0))
            .collect();
        for size in [32, 64, 127, 256, 1_024, 19_200] {
            let pass = Performance::new(&song).in_loop(region).unwrap();
            let picked = pass.picked_up(&[], &[Occurrence::new(start)]);
            let actual = read(picked, &song, start, until, size);
            assert_eq!(
                actual.len(),
                expected.len(),
                "start {start}, blocks of {size}"
            );
            for (got, wanted) in actual.iter().zip(&expected) {
                assert_eq!(got, wanted, "start {start}, blocks of {size}");
            }
        }
    }
}

#[test]
fn all_points_that_round_to_the_first_frame_give_way_to_the_last_one() {
    let mut steps = vec![];
    for n in 1..=96_i32 {
        for tenth in [2, 4, 8] {
            let beat = Quarters::new(i64::from(10 * n - 10 + tenth), 240_000).unwrap();
            steps.push(Step::new(beat, f64::from(10 * n + tenth)));
        }
    }
    let song = lane(steps);
    for size in [1, 16, 32, 64, 96] {
        let got = read(Performance::new(&song), &song, 0, 97, size);
        assert_eq!(got.len(), 96);
        for (n, change) in (1_i32..).zip(got) {
            assert_eq!(change, (i64::from(n), f64::from(10 * n + 8)));
        }
    }
}

#[test]
fn a_hand_replaces_only_later_turns_across_a_loop_and_tempo_change() {
    use timing::{Curve, TempoPoint};

    // Each loop lasts 24,000 + 12,000 frames. Its ends fall between
    // grid ticks. On the next pass a hand takes over after one quarter.
    let beat = Quarters::whole;
    let hold = |at, speed| TempoPoint {
        at: beat(at),
        speed: beat(speed),
        curve: Curve::Hold,
    };
    let map = TempoMap::new(48_000, vec![hold(0, 120), hold(1, 240)]).unwrap();
    let song = Song::new(map, vec![], vec![])
        .unwrap()
        .with_controls(vec![vec![
            Step::line(beat(0), 0.0),
            Step::new(beat(2), 1.0),
            Step::new(beat(2), -0.25),
        ]])
        .unwrap();
    let region = Loop::new(beat(0), beat(2)).unwrap();
    let mut live = Performance::new(&song).in_loop(region).unwrap();
    live.turn(&song, 0, -1.0, beat(3)).unwrap();
    live.turn(&song, 0, 0.25, point(224)).unwrap();
    live.turn(&song, 0, 0.875, point(208)).unwrap();

    let mut expected = vec![];
    for frame in 1..60_000_i32 {
        if frame % 64 == 0 || frame == 36_000 {
            let t = frame % 36_000;
            let value = if t < 24_000 {
                f64::from(t) / 48_000.0
            } else {
                f64::from(t - 12_000) / 24_000.0
            };
            expected.push((i64::from(frame), value));
        }
    }
    expected.extend([(60_000, -1.0), (63_000, 0.875)]);
    for size in [32, 64, 128, 256, 512, 1_024, 84_000] {
        let got = read(live.clone(), &song, 0, 84_000, size);
        assert_eq!(got.len(), expected.len(), "block {size}");
        for (actual, wanted) in got.iter().zip(&expected) {
            assert_eq!(actual, wanted, "block {size}");
        }
    }
}
