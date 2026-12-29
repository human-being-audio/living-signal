//! What a map accepts, and what a change of tempo means to those who play by it.

use timing::{Lap, OutOfRange, ProjectFrame, Quarters, TempoError, TempoMap};

use crate::support::{at, hold, map, on, q, ramp};

const START: Quarters = Quarters::ZERO;

#[test]
fn a_map_that_cannot_be_played_says_which_point_is_wrong() {
    let refused = |points: &[_]| TempoMap::new(48_000, points.to_vec()).unwrap_err();
    assert_eq!(refused(&[]), TempoError::NoStart);
    assert_eq!(refused(&[hold(q(1, 1), q(120, 1))]), TempoError::NoStart);
    let after = |point| refused(&[hold(START, q(120, 1)), hold(q(4, 1), q(90, 1)), point]);
    let wrong = |at, speed| after(hold(at, speed));
    assert_eq!(wrong(q(3, 1), q(120, 1)), TempoError::Order { point: 2 });
    for speed in [
        q(0, 1),
        q(-120, 1),
        q(999, 1_000),
        q(1_000_001, 1_000),
        q(120, 11),
    ] {
        assert_eq!(wrong(q(8, 1), speed), TempoError::Speed { point: 2 });
    }
    let fine = wrong(
        q(65_537 * 8, 65_537 * 2).plus(q(1, 65_537)).unwrap(),
        q(120, 1),
    );
    assert_eq!(fine, TempoError::TooFine { point: 2 });
    let long = refused(&[ramp(START, q(1, 1)), hold(q(1_000_000, 1), q(2, 1))]);
    assert_eq!(long, TempoError::RampTooLong { point: 0 });
    // From 59 to 61 at the highest rate, 8,192 beats are 2^33 frames.
    let longest = |end| {
        let points = vec![ramp(START, q(59, 1)), hold(end, q(61, 1))];
        TempoMap::new(1 << 20, points)
    };
    longest(q(8_192, 1)).unwrap();
    let longer = longest(q(8_192 * 65_536 + 1, 65_536));
    assert_eq!(longer, Err(TempoError::RampTooLong { point: 0 }));
    let far = refused(&[hold(START, q(1, 1)), hold(q(i64::MAX, 1), q(2, 1))]);
    assert_eq!(far, TempoError::TooFar { point: 1 });
    let rate = |rate| TempoMap::new(rate, vec![hold(START, q(120, 1))]);
    assert_eq!(rate(0), Err(TempoError::SampleRate));
    assert_eq!(rate(1_048_577), Err(TempoError::SampleRate));
    rate(1_048_576).unwrap();
}

#[test]
fn every_error_says_something_else() {
    let errors = [
        TempoError::SampleRate,
        TempoError::NoStart,
        TempoError::Order { point: 3 },
        TempoError::Speed { point: 3 },
        TempoError::TooFine { point: 3 },
        TempoError::RampTooLong { point: 3 },
        TempoError::TooFar { point: 3 },
    ];
    let mut said: Vec<_> = errors.iter().map(ToString::to_string).collect();
    assert!(said[2..].iter().all(|text| text.contains("point 3")));
    said.sort();
    said.dedup();
    assert_eq!(said.len(), errors.len());
}

#[test]
fn speeds_that_come_from_one_another_stay_exact() {
    // Three against four, seven against four, and a third of a thousandth.
    for speed in [q(400, 3), q(174 * 4, 7), q(174_001, 3_000), q(125, 9)] {
        let map = map(48_000, &[hold(START, speed)]);
        assert_eq!(map.speed_at(at(12_345)), speed);
    }
}

#[test]
fn a_change_holds_from_the_first_frame_at_or_after_its_beat() {
    // Four beats at 174 are 66,206.9 frames.
    let map = map(48_000, &[hold(START, q(174, 1)), hold(q(4, 1), q(87, 1))]);
    assert_eq!(map.frame_at(q(4, 1)), Ok(at(66_207)));
    let speeds = [66_206, 66_207].map(|frame| map.speed_at(at(frame)));
    assert_eq!(speeds, [q(174, 1), q(87, 1)]);
    let (before, after) = (map.quarters_at(at(66_206)), map.quarters_at(at(66_207)));
    assert!(before < q(4, 1) && after > q(4, 1));
    // The part of a frame after the beat already goes at the new speed: 3 of 29.
    let into = after.minus(q(4, 1)).unwrap();
    let exact = q(3 * 87, 29 * 60 * 48_000);
    assert!(into <= exact);
    assert!(into.plus(q(1, 4_000_000_000)).unwrap() > exact);
}

#[test]
fn before_the_song_and_after_the_last_point_the_tempo_holds() {
    let points = [ramp(START, q(120, 1)), ramp(q(4, 1), q(60, 1))];
    let map = map(48_000, &points);
    assert_eq!(map.quarters_at(at(-24_000)), q(-1, 1));
    assert_eq!(map.frame_at(q(-1, 1)), Ok(at(-24_000)));
    assert_eq!(map.speed_at(at(-1)), q(120, 1));
    // Four beats from 120 down to 60 go at 90 on average.
    assert_eq!(map.frame_at(q(4, 1)), Ok(at(128_000)));
    assert_eq!(map.speed_at(at(128_000)), q(60, 1));
    assert_eq!(map.quarters_at(at(128_000 + 48_000 * 60)), q(64, 1));
    assert_eq!(map.points(), points);
}

#[test]
fn a_ramp_gains_the_same_speed_on_every_frame() {
    let map = map(48_000, &[ramp(START, q(60, 1)), hold(q(8, 1), q(180, 1))]);
    // Eight beats at 120 on average take four seconds: 30 more every second.
    let speeds = [0, 48_000, 96_000, 144_000, 191_999, 192_000];
    let speeds = speeds.map(|frame| map.speed_at(at(frame)));
    assert_eq!(speeds[..4], [60, 90, 120, 150].map(|speed| q(speed, 1)));
    assert!(speeds[4] < q(180, 1) && speeds[5] == q(180, 1));
    assert_eq!(map.quarters_at(at(96_000)), q(3, 1));
    let gain = map.stretch_at(at(0)).speed_change();
    assert!((gain * 48_000.0 - 30.0).abs() < 1e-9);
    assert_eq!(map.stretch_at(at(192_000)).speed_change().to_bits(), 0);
}

#[test]
fn a_later_point_never_moves_what_comes_before_it() {
    let points = [
        hold(START, q(174, 1)),
        ramp(q(5, 7), q(133, 1)),
        hold(q(9, 1), q(99, 1)),
        ramp(q(33, 2), q(50, 1)),
        hold(q(40, 1), q(200, 1)),
    ];
    let whole = map(44_100, &points);
    for count in 1..points.len() {
        let part = map(44_100, &points[..count]);
        // A ramp needs the point after it.
        let same = whole.frame_at(points[count - 1].at).unwrap().get();
        for frame in (-9_000..same).step_by(97).map(at) {
            assert_eq!(part.quarters_at(frame), whole.quarters_at(frame));
            assert_eq!(part.speed_at(frame), whole.speed_at(frame));
        }
    }
}

#[test]
fn a_song_takes_the_same_time_at_every_sample_rate() {
    let points: Vec<_> = (0..1_000)
        .map(|n| {
            let speed = q([60, 97, 174, 120][n % 4], 1);
            [hold, ramp][n % 3 / 2](q(i64::try_from(n).unwrap() * 9, 7), speed)
        })
        .collect();
    let [slow, fast] = [48_000, 192_000].map(|rate| map(rate, &points));
    for beat in (0..1_290).map(|beat| q(beat, 1)) {
        let slow = slow.frame_at(beat).unwrap().get() * 4;
        let early = slow - fast.frame_at(beat).unwrap().get();
        assert!((0..4).contains(&early), "beat {beat:?} is {early} off");
    }
}

#[test]
fn a_block_is_cut_into_stretches_that_need_no_map() {
    let points = [
        hold(START, q(174, 1)),
        ramp(q(4, 1), q(87, 1)),
        hold(q(9, 2), q(120, 1)),
    ];
    let map = map(48_000, &points);
    let (from, len) = (66_100, 20_000);
    let (mut frame, mut cuts) = (from, vec![]);
    while frame < from + len {
        let stretch = map.stretch_at(at(frame));
        assert!(stretch.first() <= at(frame));
        // A device counts from the start of its own part.
        let part = stretch.counted_from(at(frame)).unwrap();
        let end = stretch.end().map_or(from + len, ProjectFrame::get);
        let end = end.min(from + len);
        for into in 0..end - frame {
            let here = at(frame + into);
            let beat = map.quarters_at(here);
            assert_eq!(part.quarters_at(at(into)), Ok(beat));
            assert_eq!(stretch.quarters_at(here), Ok(beat));
            assert_eq!(part.speed_at(at(into)), Ok(map.speed_at(here)));
            assert_eq!(part.frame_at(beat), Ok(at(into)));
        }
        cuts.push(frame);
        frame = end;
    }
    let ends = [q(4, 1), q(9, 2)].map(|beat| map.frame_at(beat).unwrap().get());
    assert_eq!(cuts, [from, ends[0], ends[1]]);
}

#[test]
fn a_ramp_only_knows_its_own_frames() {
    let points = [ramp(q(0, 1), q(120, 1)), hold(q(4, 1), q(60, 1))];
    let map = map(48_000, &points);
    let ramp = map.stretch_at(at(0));
    assert_eq!((ramp.first(), ramp.end()), (at(0), Some(at(128_000))));
    assert_eq!(ramp.sample_rate(), 48_000);
    assert_eq!(ramp.quarters_at(at(-1)), Err(OutOfRange));
    assert_eq!(ramp.quarters_at(at(128_000)), Err(OutOfRange));
    assert_eq!(ramp.speed_at(at(128_000)), Err(OutOfRange));
    // A beat after it is not in it. Whoever asks looks again where it ends.
    assert_eq!(ramp.frame_at(q(9, 1)), Ok(at(128_000)));
    assert_eq!(ramp.frame_at(q(-9, 1)), Ok(at(0)));
    let last = map.stretch_at(at(128_000));
    assert_eq!(last.end(), None);
    assert_eq!(last.quarters_at(at(176_000)), Ok(q(5, 1)));
    assert_eq!(last.counted_from(at(i64::MIN)), Err(OutOfRange));
}

#[test]
fn a_beat_too_far_away_is_an_error() {
    let map = map(48_000, &[ramp(START, q(1, 1)), hold(q(4, 1), q(2, 1))]);
    assert_eq!(map.frame_at(q(i64::MAX, 1)), Err(OutOfRange));
    assert_eq!(map.frame_at(q(i64::MIN + 1, 1)), Err(OutOfRange));
    let fine = Quarters::from_ratio(i128::MAX - 1, i128::MAX).unwrap();
    assert_eq!(map.frame_at(fine), Err(OutOfRange));
}

#[test]
fn points_less_than_a_grain_apart_do_no_harm() {
    // At one frame a second a grain is a 60,480,000th of a beat, and these are
    // 71 times closer than that.
    let [near, nearer] = [q(1, 65_536), q(1, 65_535)];
    let points = [
        ramp(START, q(1, 1)),
        ramp(near, q(999, 1)),
        ramp(nearer, q(1, 1)),
        hold(q(16, 1), q(999, 1)),
    ];
    let map = map(1, &points);
    for frame in (0..200).map(at) {
        let beat = map.quarters_at(frame);
        assert!(beat < map.quarters_at(at(frame.get() + 1)));
        assert_eq!(map.frame_at(beat), Ok(frame));
    }
    let frames = [near, nearer, q(16, 1)].map(|beat| map.frame_at(beat).unwrap());
    // Sixteen beats at 500 on average are 1.92 seconds.
    assert_eq!(frames, [1, 1, 2].map(at));
}

#[test]
fn of_several_points_on_the_first_beat_the_last_holds() {
    let points = [
        ramp(START, q(100, 1)),
        hold(START, q(110, 1)),
        hold(START, q(120, 1)),
    ];
    let map = map(48_000, &points);
    assert_eq!(map.quarters_at(at(24_000)), q(1, 1));
    assert_eq!(map.speed_at(at(0)), q(120, 1));
    // The run-up belongs to the first.
    assert_eq!(map.speed_at(at(-1)), q(100, 1));
    // One that lasts no time leaves nothing behind.
    let mut points = vec![hold(START, q(97, 1)), hold(q(13, 11), q(120, 1))];
    points.push(hold(q(13, 11), q(97, 1)));
    let back = self::map(48_000, &points);
    let plain = self::map(48_000, &points[..1]);
    for frame in (0..200_000).step_by(1_009).map(at) {
        assert_eq!(back.quarters_at(frame), plain.quarters_at(frame));
    }
}

#[test]
fn a_clone_shares_the_map() {
    let map = map(48_000, &[ramp(START, q(1, 1)), hold(q(4, 1), q(2, 1))]);
    let copy = map.clone();
    assert_eq!(copy, map);
    assert_eq!(copy.points().as_ptr(), map.points().as_ptr());
}

#[test]
fn a_song_that_starts_part_way_begins_on_that_beat() {
    let points = [
        hold(START, q(174, 1)),
        ramp(q(4, 1), q(87, 1)),
        hold(q(9, 1), q(120, 1)),
    ];
    let map = map(48_000, &points);
    for from in [
        q(0, 1),
        q(1, 3),
        q(4, 1),
        q(5, 1),
        q(26, 3),
        q(9, 1),
        q(99, 7),
    ] {
        let lap = Lap::start(&map, on(500), from).unwrap();
        assert_eq!((lap.number(), lap.first()), (0, on(500)));
        assert_eq!(lap.repeated(), Quarters::ZERO);
        assert_eq!(lap.place_at(&map, on(500)), Ok(from));
        // From there it takes as long as it does in the whole song.
        for beat in [q(29, 3), q(100, 7), q(50, 1)] {
            let frame = |beat| map.frame_at(beat).unwrap().get();
            let whole = frame(beat) - frame(from);
            let part = lap.frame_at(&map, beat).unwrap().get() - 500;
            assert!((-1..=1).contains(&(whole - part)), "{from:?} to {beat:?}");
        }
    }
}
