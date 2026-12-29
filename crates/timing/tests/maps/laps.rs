//! Loops over parts of a song in which the tempo changes.

use timing::{Curve, Lap, Loop, OutOfRange, Quarters, TempoError, TempoMap, TempoPoint};

use crate::support::{Dice, at, cycle, hold, map, on, q, ramp, roughly};

fn song(dice: &mut Dice) -> (u32, Vec<TempoPoint>, TempoMap) {
    let rate = [44_100, 48_000, 96_000, 192_000][dice.below(4) as usize];
    let count = 1 + dice.below(12);
    let points = dice.points(count, 60);
    let map = map(rate, &points);
    (rate, points, map)
}

fn anywhere(dice: &mut Dice) -> Option<Loop> {
    let mut beat = || {
        let bottom = [1, 3, 4, 7, 11, 96][dice.below(6) as usize];
        q(i64::from(dice.below(40 * bottom)), bottom)
    };
    Loop::new(beat(), beat())
}

#[test]
#[expect(clippy::cast_precision_loss, reason = "it is only a check")]
fn a_loop_over_any_changes_never_drifts() {
    let mut loops = 0;
    for seed in 1..=3_000 {
        let mut dice = Dice(seed);
        let (rate, points, map) = song(&mut dice);
        let Some(looping) = anywhere(&mut dice) else {
            continue;
        };
        let Ok(repeat) = map.repeat(looping) else {
            continue;
        };
        loops += 1;
        let start = Lap::start(&map, on(0), Quarters::ZERO).unwrap();
        let one = start.next(&map, &repeat).unwrap();
        let [ends, begins] = [looping.end(), looping.start()];
        let time = roughly(rate, &points, ends) - roughly(rate, &points, begins);
        for passes in [1, 2, 3, 4_000, 1_000_000] {
            let lap = start.ahead(&map, &repeat, 1 + passes).unwrap();
            let since = (lap.first().get() - one.first().get()) as f64;
            let exact = time * passes as f64;
            assert!(
                (since - exact).abs() < 1.01,
                "seed {seed}, pass {passes}: {since} for {exact}"
            );
        }
    }
    assert!(loops > 1_200, "only {loops}");
}

#[test]
fn a_pass_begins_on_the_first_frame_at_or_after_its_beat() {
    let mut checked = 0;
    for seed in 1..=2_000 {
        let mut dice = Dice(seed);
        let (_, points, map) = song(&mut dice);
        let Some(repeat) = anywhere(&mut dice).and_then(|on| map.repeat(on).ok()) else {
            continue;
        };
        let looping = repeat.looping();
        let start = Lap::start(&map, on(0), Quarters::ZERO).unwrap();
        // The first pass is the song as it is without a loop.
        let end = map.frame_at(looping.end()).unwrap().get();
        assert_eq!(start.next(&map, &repeat).unwrap().first(), on(end));
        let mut lap = start;
        for number in 1..=40 {
            let next = lap.next(&map, &repeat).unwrap();
            let first = next.first();
            assert_eq!(next.number(), number);
            let passes = i64::try_from(number).unwrap();
            let repeated = looping.length().unwrap().times(passes).unwrap();
            assert_eq!(next.repeated(), repeated);
            let last = lap.place_at(&map, on(first.get() - 1)).unwrap();
            assert!(last < looping.end(), "seed {seed}, pass {number}");
            let place = next.place_at(&map, first).unwrap();
            assert!(place >= looping.start(), "seed {seed}, pass {number}");
            assert_eq!(next.frame_at(&map, looping.start()), Ok(first));
            // A frame earlier it would not have been there yet, so it is less
            // than a frame late.
            let stretch = next.stretch_at(&map, first).unwrap();
            let inside = |point: &TempoPoint| point.at > looping.start() && point.at <= place;
            if !points.iter().any(inside) {
                let before = stretch.quarters_at(at(first.get() - 1)).ok();
                let is_early = before.is_none_or(|before| before < looping.start());
                assert!(is_early, "seed {seed}, pass {number}");
                checked += 1;
            }
            let lasts = u64::try_from(first.get() - lap.first().get()).unwrap();
            if number > 1 {
                let shortest = repeat.shortest_pass();
                assert!((shortest..=shortest + 1).contains(&lasts), "seed {seed}");
            }
            assert_eq!(start.ahead(&map, &repeat, number), Ok(next), "seed {seed}");
            for frame in [first.get(), first.get() + 1] {
                assert_eq!(start.under_way(&map, &repeat, on(frame)), Ok(next));
            }
            let before = on(first.get() - 1);
            assert_eq!(start.under_way(&map, &repeat, before), Ok(lap));
            lap = next;
        }
    }
    assert!(checked > 30_000, "only {checked}");
}

#[test]
fn every_place_in_a_pass_has_its_frame() {
    for seed in 1..=1_000 {
        let mut dice = Dice(seed);
        let (_, points, map) = song(&mut dice);
        let Some(repeat) = anywhere(&mut dice).and_then(|on| map.repeat(on).ok()) else {
            continue;
        };
        let looping = repeat.looping();
        let start = Lap::start(&map, on(3), Quarters::ZERO).unwrap();
        for number in [0, 1, 2, 77] {
            let lap = start.ahead(&map, &repeat, number).unwrap();
            let end = lap.next(&map, &repeat).unwrap().first().get();
            let len = end - lap.first().get();
            for _ in 0..30 {
                let frame = lap.first().get() + dice.below_long(len);
                let place = lap.place_at(&map, on(frame)).unwrap();
                assert_eq!(lap.frame_at(&map, place), Ok(on(frame)), "seed {seed}");
                let next = lap.place_at(&map, on(frame + 1)).unwrap();
                assert!(place < next, "seed {seed}");
                let stretch = lap.stretch_at(&map, on(frame)).unwrap();
                assert!(stretch.first().get() <= frame);
                assert!(stretch.end().is_none_or(|end| end.get() > frame));
            }
            // Every change of tempo is heard on the frame of its own beat.
            for point in &points {
                if point.at < looping.start() || point.at >= looping.end() {
                    continue;
                }
                let frame = lap.frame_at(&map, point.at).unwrap().get();
                assert!(lap.place_at(&map, on(frame)).unwrap() >= point.at);
                if frame > lap.first().get() {
                    assert!(lap.place_at(&map, on(frame - 1)).unwrap() < point.at);
                }
            }
        }
    }
}

/// The points of a song in which this part is written out so many times. `None` if
/// the loop starts or ends inside a ramp, where no step of speed is quite right.
fn written_out(points: &[TempoPoint], looping: Loop, passes: i64) -> Option<Vec<TempoPoint>> {
    let mut points = points.to_vec();
    // It had nothing to go to, and now it would.
    points.last_mut()?.curve = Curve::Hold;
    let last = |beat| points.partition_point(|point: &TempoPoint| point.at <= beat) - 1;
    let (first, end) = (last(looping.start()), last(looping.end()));
    let inside = |index: usize, beat| {
        let point: TempoPoint = points[index];
        point.curve == Curve::Ramp && point.at < beat
    };
    if inside(first, looping.start()) || inside(end, looping.end()) {
        return None;
    }
    let before = |beat| points.iter().copied().filter(move |point| point.at < beat);
    let mut written: Vec<_> = before(looping.end()).collect();
    for pass in 1..=passes {
        let repeated = looping.length().ok()?.times(pass).ok()?;
        let before_that = looping.length().ok()?.times(pass - 1).ok()?;
        if let Some(target) = points.iter().find(|point| point.at == looping.end()) {
            // A ramp up to here still has to know where it was going.
            let at = looping.end().plus(before_that).ok()?;
            written.push(hold(at, target.speed));
        }
        let begins = TempoPoint {
            at: looping.start(),
            ..points[first]
        };
        let rest = before(looping.end()).filter(|point| point.at > looping.start());
        for point in [begins].into_iter().chain(rest) {
            let at = point.at.plus(repeated).ok()?;
            written.push(TempoPoint { at, ..point });
        }
    }
    Some(written)
}

#[test]
fn a_loop_plays_like_a_song_with_every_pass_written_out() {
    const PASSES: i64 = 5;
    let (mut songs, mut changing) = (0, 0);
    for seed in 1..=3_000 {
        let mut dice = Dice(seed);
        let (rate, points, map) = song(&mut dice);
        let Some(repeat) = anywhere(&mut dice).and_then(|on| map.repeat(on).ok()) else {
            continue;
        };
        let looping = repeat.looping();
        let Some(written) = written_out(&points, looping, PASSES) else {
            continue;
        };
        let written = match TempoMap::new(rate, written) {
            // An odd loop and an odd point can have no fraction in common.
            Err(TempoError::TooFine { .. }) => continue,
            written => written.unwrap(),
        };
        songs += 1;
        changing += usize::from(written.points().len() > 2 * points.len());
        let mut lap = Lap::start(&map, on(0), Quarters::ZERO).unwrap();
        for _ in 0..PASSES {
            let next = lap.next(&map, &repeat).unwrap();
            let (from, to) = (lap.first().get(), next.first().get());
            let played = looping.end().plus(lap.repeated()).unwrap();
            assert_eq!(written.frame_at(played), Ok(at(to)), "seed {seed}");
            let near = [from, from + 1, to - 2, to - 1];
            let far = (0..40).map(|_| from + dice.below_long(to - from));
            for frame in near.into_iter().chain(far.collect::<Vec<_>>()) {
                if (from..to).contains(&frame) {
                    let place = lap.place_at(&map, on(frame)).unwrap();
                    let beat = place.plus(lap.repeated()).unwrap();
                    assert_eq!(written.quarters_at(at(frame)), beat, "seed {seed}");
                }
            }
            lap = next;
        }
    }
    assert!(songs > 700 && changing > 100, "{songs}, {changing}");
}

#[test]
fn a_loop_can_change_in_the_middle_of_a_pass() {
    let points = [
        hold(q(0, 1), q(120, 1)),
        ramp(q(4, 1), q(174, 1)),
        hold(q(8, 1), q(90, 1)),
    ];
    let map = map(48_000, &points);
    let [one, other] = [(2, 9), (5, 7)].map(|(start, end)| {
        let looping = cycle(q(start, 1), q(end, 1));
        map.repeat(looping).unwrap()
    });
    let start = Lap::start(&map, on(0), Quarters::ZERO).unwrap();
    let lap = start.ahead(&map, &one, 5).unwrap();
    // The pass goes on as it was, and only its end is new.
    let next = lap.next(&map, &other).unwrap();
    assert_eq!(lap.frame_at(&map, q(7, 1)), Ok(next.first()));
    assert_eq!(next.number(), 6);
    assert_eq!(next.repeated(), q(5 * 7 + 2, 1));
    let again = next.ahead(&map, &one, 1).unwrap();
    assert_eq!(next.frame_at(&map, q(9, 1)), Ok(again.first()));
}

#[test]
fn a_loop_shorter_than_a_frame_is_refused() {
    let map = map(100, &[ramp(q(0, 1), q(60, 1)), hold(q(8, 1), q(999, 1))]);
    let refused = map.repeat(cycle(q(7, 1), q(701, 100)));
    assert_eq!(refused, Err(OutOfRange));
    let shortest = map.repeat(cycle(q(7, 1), q(8, 1))).unwrap();
    assert_eq!(shortest.shortest_pass(), 6);
}

#[test]
fn what_belongs_to_another_map_is_an_error_at_worst() {
    let points: Vec<_> = (0..9).map(|n| hold(q(n, 1), q(60 + n, 1))).collect();
    let [long, short] = [9, 2].map(|count| map(48_000, &points[..count]));
    let repeat = long.repeat(cycle(q(6, 1), q(8, 1))).unwrap();
    let lap = Lap::start(&long, on(0), Quarters::ZERO).unwrap();
    assert_eq!(lap.next(&short, &repeat), Err(OutOfRange));
    let far = lap.ahead(&long, &repeat, 3).unwrap();
    assert_eq!(far.stretch_at(&short, far.first()), Err(OutOfRange));
}

#[test]
fn before_a_song_starts_its_first_pass_runs_up_to_it() {
    let map = map(48_000, &[ramp(q(0, 1), q(60, 1)), hold(q(8, 1), q(90, 1))]);
    let lap = Lap::start(&map, on(100), Quarters::ZERO).unwrap();
    assert_eq!(lap.place_at(&map, on(100 - 4_800)), Ok(q(-1, 10)));
    assert_eq!(lap.frame_at(&map, q(-1, 10)), Ok(on(100 - 4_800)));
    // Later passes have nothing before their first frame.
    let repeat = map.repeat(cycle(q(2, 1), q(10, 1))).unwrap();
    let next = lap.next(&map, &repeat).unwrap();
    assert_eq!(next.frame_at(&map, q(1, 1)), Ok(next.first()));
}
