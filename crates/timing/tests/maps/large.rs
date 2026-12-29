//! Long songs with many points, where nobody can walk along.

use timing::{Curve, ProjectFrame, Quarters, TempoError, TempoMap, TempoPoint};

use crate::support::{Dice, at, map, q, roughly};

/// The rules of the contract for the frame that `beat` lands on.
fn lands(map: &TempoMap, beat: Quarters) -> ProjectFrame {
    let frame = map.frame_at(beat).expect("a beat in the song");
    let before = map.quarters_at(at(frame.get() - 1));
    assert!(map.quarters_at(frame) >= beat, "{beat:?} is early");
    assert!(before < beat, "{beat:?} is a frame late");
    frame
}

#[test]
#[expect(clippy::cast_precision_loss, reason = "it is only a check")]
fn long_songs_keep_every_rule() {
    let (mut songs, mut longest) = (0, 0);
    for seed in 1..=240 {
        let mut dice = Dice(seed);
        let rate = [44_100, 48_000, 96_000, 192_000][dice.below(4) as usize];
        let count = [1, 2, 10, 1_000][dice.below(4) as usize];
        // About ten hours, however many points there are.
        let points = dice.points(count, 9_000_000 / count);
        let map = match TempoMap::new(rate, points.clone()) {
            Err(TempoError::RampTooLong { .. }) => continue,
            map => map.unwrap(),
        };
        songs += 1;
        for (index, point) in points.iter().enumerate() {
            let frame = lands(&map, point.at).get();
            if index % 50 == 0 || index == points.len() - 1 {
                let late = frame as f64 - roughly(rate, &points, point.at);
                assert!((late - 0.5).abs() < 0.51, "seed {seed}: {late}");
            }
            longest = longest.max(frame / i64::from(rate));
        }
        let last = map.frame_at(points.last().unwrap().at).unwrap().get();
        for _ in 0..60 {
            let near = points[dice.below(count) as usize].at;
            let near = map.frame_at(near).unwrap().get() + dice.below_long(5) - 2;
            for frame in [near, dice.below_long(last + 100_000_000)] {
                let beat = map.quarters_at(at(frame));
                assert_eq!(map.frame_at(beat), Ok(at(frame)), "seed {seed}");
                assert!(beat < map.quarters_at(at(frame + 1)), "seed {seed}");
                assert_eq!(map.stretch_at(at(frame)).quarters_at(at(frame)), Ok(beat));
                // Less than a grain later is the next frame's.
                let hair = Quarters::from_ratio(1, 181_440_000 * i128::from(rate));
                let later = beat.plus(hair.unwrap()).unwrap();
                assert_eq!(map.frame_at(later), Ok(at(frame + 1)), "seed {seed}");
            }
        }
        let beats = points.last().unwrap().at.whole_steps(q(1, 1));
        for _ in 0..60 {
            let bottom = 1 + dice.below(2_000);
            let top = dice.below_long((beats.unwrap() + 100) * i64::from(bottom));
            lands(&map, q(top, bottom));
        }
    }
    assert!(longest > 36_000, "only {longest} seconds");
    assert!(songs > 180, "only {songs}");
}

#[test]
fn points_closer_than_a_frame_keep_every_rule() {
    let mut crowds = 0;
    for seed in 1..=1_000 {
        let mut dice = Dice(seed);
        let (mut beat, mut points) = (Quarters::ZERO, vec![]);
        for _ in 0..40 {
            let curve = [Curve::Hold, Curve::Ramp][dice.below(2) as usize];
            points.push(TempoPoint {
                at: beat,
                speed: dice.speed(),
                curve,
            });
            // A frame at 120 is 2.7 of these.
            beat = beat.plus(q(i64::from(dice.below(9)), 65_536)).unwrap();
        }
        let map = map(48_000, &points);
        let end = lands(&map, beat).get();
        crowds += usize::from(end < 40);
        for frame in -3..end + 3 {
            let here = map.quarters_at(at(frame));
            assert!(here < map.quarters_at(at(frame + 1)), "seed {seed}");
            assert_eq!(map.frame_at(here), Ok(at(frame)), "seed {seed}");
        }
        for point in &points {
            lands(&map, point.at);
        }
    }
    assert!(crowds > 100, "only {crowds} with more points than frames");
}

#[test]
fn the_longest_ramp_there_can_be_keeps_every_rule() {
    // 2^33 frames, which is over 12 hours at 192 kHz.
    let hours = q(357_000, 1);
    for (from, to) in [(1, 999), (999, 1), (500, 501), (499, 498)] {
        let speeds = [from, to].map(|speed| q(speed, 1));
        let points = [
            TempoPoint {
                at: Quarters::ZERO,
                speed: speeds[0],
                curve: Curve::Ramp,
            },
            TempoPoint {
                at: hours,
                speed: speeds[1],
                curve: Curve::Hold,
            },
        ];
        let map = map(192_000, &points);
        let end = lands(&map, hours).get();
        assert!(end > 8_200_000_000 && end < 1 << 33, "{end}");
        let mut dice = Dice(7);
        for frame in (0..2_000).map(|_| dice.below_long(end)).chain([end - 1]) {
            let beat = map.quarters_at(at(frame));
            assert!(beat < map.quarters_at(at(frame + 1)));
            assert_eq!(map.frame_at(beat), Ok(at(frame)));
        }
        assert!(map.quarters_at(at(end - 1)) < hours);
        assert_eq!(map.speed_at(at(end)), speeds[1]);
    }
}
