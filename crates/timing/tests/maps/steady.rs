//! With one constant tempo, everything is what `Tempo` makes of it, exactly.

use timing::{
    Lap, Loop, Quarters, Route, Tempo, TempoError, TempoMap, Transport, TransportHistory,
};

use crate::support::{Dice, at, cycle, hold, map, on, q, ramp};

fn tempos(dice: &mut Dice) -> (Tempo, TempoMap) {
    let rate = [1, 37, 8_000, 44_100, 48_000, 96_000, 192_000, 768_000][dice.below(8) as usize];
    let speed = match dice.below(3) {
        0 => q(i64::from(1 + dice.below(1_000)), 1),
        1 => q(i64::from(9 + dice.below(8_990)), 9),
        _ => dice.speed(),
    };
    let tempo = Tempo::at_speed(rate, speed).expect("a real tempo");
    (tempo, TempoMap::steady(tempo).expect("a playable tempo"))
}

/// Any fraction, most of which no grid holds.
fn beat(dice: &mut Dice, whole: u32) -> Quarters {
    let bottom = 1 + dice.below(500);
    q(i64::from(dice.below(whole * bottom)), bottom)
}

#[test]
fn a_map_of_one_tempo_is_that_tempo() {
    for seed in 1..=2_000 {
        let mut dice = Dice(seed);
        let (tempo, map) = tempos(&mut dice);
        assert_eq!(map.sample_rate(), tempo.sample_rate());
        let far = [0, 1, -1, i64::MAX, i64::MIN, i64::MAX - 1];
        let near = (0..40).map(|_| dice.below_long(1 << 40) - (1 << 39));
        for frame in far.into_iter().chain(near.collect::<Vec<_>>()).map(at) {
            let beat = tempo.quarters_at(frame);
            assert_eq!(map.quarters_at(frame), beat, "seed {seed}, {frame:?}");
            assert_eq!(map.speed_at(frame), tempo.speed());
            assert_eq!(map.frame_at(beat), Ok(frame), "seed {seed}");
        }
        for _ in 0..40 {
            let beat = beat(&mut dice, 100_000).minus(q(50_000, 1)).unwrap();
            assert_eq!(map.frame_at(beat), tempo.frame_at(beat), "seed {seed}");
        }
        // Less than a grain to either side of a frame's own beat.
        let hair = Quarters::from_ratio(1, 181_440_000 * i128::from(map.sample_rate())).unwrap();
        for _ in 0..10 {
            let frame = dice.below_long(1 << 30);
            let beat = tempo.quarters_at(at(frame));
            for (beat, lands) in [(beat.plus(hair), frame + 1), (beat.minus(hair), frame)] {
                assert_eq!(tempo.frame_at(beat.unwrap()), Ok(at(lands)));
                assert_eq!(map.frame_at(beat.unwrap()), Ok(at(lands)), "seed {seed}");
            }
        }
        for beat in [i64::MAX, i64::MIN + 1, i64::MAX / 1_000].map(|top| q(top, 1)) {
            assert_eq!(map.frame_at(beat), tempo.frame_at(beat), "seed {seed}");
        }
    }
}

#[test]
fn points_that_change_nothing_are_not_there() {
    let plain = map(44_100, &[hold(Quarters::ZERO, q(174, 1))]);
    let mut idle = vec![ramp(Quarters::ZERO, q(174, 1))];
    for n in 1..300 {
        let point = [hold, ramp][n % 2];
        idle.push(point(q(i64::try_from(n).unwrap() * 9, 7), q(174, 1)));
    }
    let idle = map(44_100, &idle);
    assert_eq!(idle.points().len(), 300);
    for frame in (0..40_000_000).step_by(99_991).map(at) {
        assert_eq!(idle.quarters_at(frame), plain.quarters_at(frame));
        assert_eq!(idle.stretch_at(frame).end(), None);
    }
}

#[test]
fn a_loop_in_one_tempo_plays_as_it_did() {
    let mut passes = 0;
    for seed in 1..=1_500 {
        let mut dice = Dice(seed);
        let (tempo, map) = tempos(&mut dice);
        let start = beat(&mut dice, 20);
        let end = start.plus(beat(&mut dice, 9)).unwrap();
        let Some(looping) = Loop::new(start, end) else {
            continue;
        };
        let shortest = looping.shortest_pass(tempo);
        let Ok(repeat) = map.repeat(looping) else {
            assert_eq!(shortest, 0, "only a loop shorter than a frame is refused");
            continue;
        };
        assert_eq!(repeat.shortest_pass(), shortest, "seed {seed}");
        assert_eq!(repeat.looping(), looping);

        let begun = on(i64::from(dice.below(9)));
        let from = [Quarters::ZERO, beat(&mut dice, 9).min(start)][dice.below(2) as usize];
        let mut history =
            TransportHistory::new(begun, from, map.clone(), Some(looping), 4_000).unwrap();
        let first = Lap::start(&map, begun, from).unwrap();
        let mut lap = first;
        for _ in 0..30 {
            // The last frames of this pass and the first of the next.
            let next = lap.next(&map, &repeat).unwrap();
            let turn = next.first().get();
            history.record_to(on(turn + 2)).unwrap();
            for frame in turn - 2..turn + 2 {
                if frame < lap.first().get() {
                    continue;
                }
                let here = if frame < turn { lap } else { next };
                let Ok(Transport::Rolling(moment)) = history.at(on(frame)) else {
                    panic!("seed {seed}: nothing at {frame}");
                };
                if moment.pass != here.number() {
                    // The next pass is over already.
                    assert!(shortest < 3);
                    continue;
                }
                let place = here.place_at(&map, on(frame)).unwrap();
                assert_eq!(place, moment.position, "seed {seed}, {frame}");
                assert_eq!(here.frame_at(&map, place), Ok(on(frame)));
            }
            assert_eq!(first.ahead(&map, &repeat, next.number()), Ok(next));
            lap = next;
            passes += 1;
        }
    }
    assert!(passes > 40_000, "only {passes}");
}

#[test]
fn beats_that_are_played_are_where_a_route_has_them() {
    let (tempo, map) = (Tempo::new(48_000, 174, 1).unwrap(), 48_000);
    let map = self::map(map, &[hold(Quarters::ZERO, q(174, 1))]);
    let looping = cycle(q(8, 1), q(83, 7));
    let route = Route::new(map.clone(), Some(looping)).unwrap();
    let repeat = map.repeat(looping).unwrap();
    let first = Lap::start(&map, on(0), Quarters::ZERO).unwrap();
    let mut dice = Dice(3);
    for number in [0, 1, 2, 3, 500, 1_000_000] {
        let lap = first.ahead(&map, &repeat, number).unwrap();
        let pass = route.pass(i64::try_from(number).unwrap()).unwrap();
        assert_eq!(lap.repeated(), pass.repeated);
        let begins = pass.from.unwrap_or(Quarters::ZERO);
        assert_eq!(
            Ok(lap.first().get()),
            tempo.frame_at(begins).map(timing::ProjectFrame::get)
        );
        let frame = lap.first().get() + 1_234;
        let played = tempo.quarters_at(at(frame));
        assert_eq!(lap.place_at(&map, on(frame)), route.place(played));
        assert_eq!(first.under_way(&map, &repeat, on(frame)), Ok(lap));
        for _ in 0..200 {
            // Any beat of this pass, most of which fall between two frames.
            let place = beat(&mut dice, 4).plus(looping.start()).unwrap();
            if place >= looping.end() {
                continue;
            }
            let played = tempo.frame_at(place.plus(lap.repeated()).unwrap());
            let played = played.map(timing::ProjectFrame::get);
            assert_eq!(
                lap.frame_at(&map, place).map(timing::Occurrence::get),
                played
            );
        }
    }
}

#[test]
fn a_tempo_that_no_map_can_hold_is_refused() {
    let steady = |rate, beats, minutes| {
        TempoMap::steady(Tempo::new(rate, beats, minutes).unwrap()).unwrap_err()
    };
    assert_eq!(steady(48_000, 1_001, 1), TempoError::Speed { point: 0 });
    assert_eq!(steady(48_000, 999, 1_000), TempoError::Speed { point: 0 });
    assert_eq!(steady(48_000, 1_000, 11), TempoError::Speed { point: 0 });
    assert_eq!(steady(u32::MAX, 120, 1), TempoError::SampleRate);
}
