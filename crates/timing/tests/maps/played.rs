//! Songs as they are played: the loop and the tempo change on the way, and the
//! model, the devices and the launch grid all have to agree with a playhead that is
//! moved a frame at a time in exact fractions.

use timing::{
    Curve, Grid, HistoryError, Loop, Meter, MeterChange, MeterMap, Moment, Occurrence, Pulse,
    Quarters, RenderFrame, Route, TempoMap, TempoPoint, Transport, TransportHistory, commit_launch,
};

use crate::{
    support::{Dice, at, cycle, hold, map, on, q, ramp},
    walked::{Playhead, small},
};

/// Anywhere but inside a ramp, where the exact moment has no fraction.
fn outside(dice: &mut Dice, points: &[TempoPoint]) -> Option<Loop> {
    let mut beat = || {
        let beat = q(i64::from(dice.below(150)), 12);
        let last = points.partition_point(|point| point.at <= beat) - 1;
        let ramps = points[last].curve == Curve::Ramp && last + 1 < points.len();
        (!ramps || points[last].at == beat).then_some(beat)
    };
    Loop::new(beat()?, beat()?)
}

/// The same song up to a place, and another one after it. `None` if a ramp is under
/// way there, because where that goes is part of how it began.
fn other_end(dice: &mut Dice, points: &[TempoPoint], place: Quarters) -> Option<Vec<TempoPoint>> {
    let known = points.partition_point(|point| point.at <= place);
    let mut points = points[..known].to_vec();
    let last = points.last_mut()?;
    if last.curve == Curve::Ramp {
        return None;
    }
    let mut beat = place;
    for _ in 0..dice.below(4) {
        beat = beat.plus(q(i64::from(1 + dice.below(40)), 12)).ok()?;
        // The beat of a frame is finer than a point can be.
        let steps = beat.whole_steps(q(1, 12)).ok()?;
        points.push(TempoPoint {
            at: q(steps + 1, 12),
            speed: q(i64::from(1 + dice.below(999)), 1),
            curve: [Curve::Hold, Curve::Ramp][dice.below(2) as usize],
        });
        beat = q(steps + 1, 12);
    }
    Some(points)
}

/// What one frame is, by everyone who has to know.
struct Walked {
    beats: Vec<Quarters>,
    places: Vec<(Quarters, u64)>,
}

#[test]
fn everyone_agrees_with_a_playhead_whatever_changes_on_the_way() {
    const FRAMES: i64 = 160;
    let (mut frames, mut wraps, mut loops, mut tempos) = (0, 0, 0, 0);
    for seed in 1..=4_000 {
        let mut dice = Dice(seed);
        let (rate, mut points) = small(&mut dice);
        let mut map = map(rate, &points);
        let sensible = |map: &TempoMap, looping: &Loop| map.repeat(*looping).is_ok();
        let first = outside(&mut dice, &points).filter(|on| sensible(&map, on));
        let mut route = Route::new(map.clone(), first).unwrap();
        let begun = 3;
        let mut history =
            TransportHistory::new(on(begun), Quarters::ZERO, map.clone(), first, 200).unwrap();
        let mut head = Playhead::new(rate, &points, first).expect("nothing has moved");
        let (mut looping, mut repeated, mut passes) = (first, Quarters::ZERO, 0);
        let mut walked = Walked {
            beats: vec![],
            places: vec![],
        };
        for frame in 0..FRAMES {
            let Some(place) = head.rounded(rate) else {
                break;
            };
            while passes < head.pass {
                passes += 1;
                let length = looping.expect("it came back").length().unwrap();
                repeated = repeated.plus(length).unwrap();
            }
            if dice.below(40) == 0 {
                let next = outside(&mut dice, &points).filter(|on| sensible(&map, on));
                route.change(on(frame), next).unwrap();
                history.change(on(frame + begun), next).unwrap();
                // What it is behind it never comes back to.
                looping = next.filter(|next| place < next.end());
                head.repeat(looping);
                loops += 1;
            }
            if dice.below(40) == 0
                && let Some(others) = other_end(&mut dice, &points, place)
                && let next = self::map(rate, &others)
                && route.looping().is_none_or(|on| sensible(&next, &on))
                && !looping.is_some_and(|looping| ends_in_a_ramp(looping, &others))
            {
                (points, map) = (others, next);
                route.change_tempo(on(frame), map.clone()).unwrap();
                let repeat = route.looping().map(|on| map.repeat(on).unwrap());
                let pulse = Pulse::from(map.clone());
                history
                    .go_on(on(frame + begun), &pulse, repeat.as_ref())
                    .unwrap();
                if head.go_on_in(rate, &points).is_none() {
                    break;
                }
                tempos += 1;
            }
            let beat = place.plus(repeated).unwrap();
            let what = format!("seed {seed}, frame {frame}");
            assert_eq!(route.quarters_at(on(frame)), Ok(beat), "{what}");
            walked.beats.push(beat);
            walked.places.push((place, head.pass));
            history.record_to(on(frame + begun + 1)).unwrap();
            let moment = Moment {
                position: place,
                pass: head.pass,
            };
            let there = history.at(on(frame + begun));
            assert_eq!(there, Ok(Transport::Rolling(moment)), "{what}");
            if head.step().is_none() {
                break;
            }
        }
        frames += walked.beats.len();
        wraps += head.pass;
        assert!(walked.beats.is_sorted_by(|a, b| a < b), "seed {seed}");
        for (frame, (&beat, &(place, pass))) in walked.beats.iter().zip(&walked.places).enumerate()
        {
            let frame = i64::try_from(frame).unwrap();
            let what = format!("seed {seed}, frame {frame}");
            assert_eq!(route.quarters_at(on(frame)), Ok(beat), "{what}");
            assert_eq!(route.frame_at(beat), Ok(on(frame)), "{what}");
            assert_eq!(route.place(beat), Ok(place), "{what}");
            assert_eq!(route.pass_at(beat), Ok(i64::try_from(pass).unwrap()));
        }
        between(&mut dice, &route, &walked, seed);
        in_pieces(&mut dice, &history, &walked, begun);
    }
    let counts = format!("{frames}, {wraps}, {loops}, {tempos}");
    assert!(
        frames > 400_000 && wraps > 8_000 && loops > 10_000 && tempos > 5_000,
        "{counts}"
    );
}

fn ends_in_a_ramp(looping: Loop, points: &[TempoPoint]) -> bool {
    [looping.start(), looping.end()].into_iter().any(|beat| {
        let last = points.partition_point(|point| point.at <= beat) - 1;
        let ramps = points[last].curve == Curve::Ramp && last + 1 < points.len();
        ramps && points[last].at != beat
    })
}

/// A beat that falls between two frames lands on the second.
fn between(dice: &mut Dice, route: &Route, walked: &Walked, seed: u64) {
    let last = *walked.beats.last().expect("the first frame");
    for _ in 0..20 {
        let beat = q(i64::from(dice.below(9_000)), 1 + dice.below(300));
        if beat <= last {
            let lands = (0..).zip(&walked.beats).find(|(_, there)| **there >= beat);
            let (first, _) = lands.expect("the last is not before it");
            assert_eq!(route.frame_at(beat), Ok(on(first)), "seed {seed}, {beat:?}");
        }
    }
}

/// However a device's time is cut, what it works out from a piece is what the
/// playhead had.
fn in_pieces(dice: &mut Dice, history: &TransportHistory, walked: &Walked, begun: i64) {
    let count = u32::try_from(walked.places.len()).expect("a few frames");
    for _ in 0..4 {
        let from = dice.below(count);
        let len = 1 + dice.below(count - from);
        let mut next = 0;
        for piece in history.pieces(on(i64::from(from) + begun), len) {
            let piece = piece.expect("all of it was recorded");
            assert_eq!(piece.offset, next);
            next += piece.len;
            for into in 0..piece.len {
                let frame = (from + piece.offset + into) as usize;
                let place = piece.tempo.quarters_at(at(into.into()));
                assert_eq!(place, Ok(walked.places[frame].0));
            }
        }
        assert_eq!(next, len);
    }
}

#[test]
fn a_tempo_cannot_change_where_the_song_has_been() {
    let points = [
        hold(q(0, 1), q(120, 1)),
        ramp(q(4, 1), q(120, 1)),
        hold(q(8, 1), q(60, 1)),
        hold(q(16, 1), q(90, 1)),
    ];
    let rate = 100;
    let song = map(rate, &points);
    let frame = |beat| song.frame_at(q(beat, 1)).unwrap().get();
    let with = |point: usize, new: TempoPoint| {
        let mut points = points.to_vec();
        points[point] = new;
        map(rate, &points)
    };
    let later = with(3, hold(q(15, 1), q(200, 1)));
    let steeper = with(2, hold(q(8, 1), q(61, 1)));
    let faster = with(0, hold(q(0, 1), q(121, 1)));
    for (next, last) in [
        // Up to the frame before the first beat on which they differ.
        (&later, frame(15)),
        // A ramp has begun on its way to somewhere.
        (&steeper, frame(4)),
        // The very first frame has a beat, and the second is already another one.
        (&faster, 0),
    ] {
        for from in last - 3..last + 3 {
            if from < 0 {
                continue;
            }
            let mut route = Route::straight(song.clone());
            let before = route.clone();
            let changed = route.change_tempo(on(from), next.clone());
            let pulse = Pulse::from(song.clone());
            let mut history = TransportHistory::new(on(0), Quarters::ZERO, pulse, None, 8).unwrap();
            let told = history.go_on(on(from), &next.clone().into(), None);
            // Where they are still together, nobody can tell which it is.
            if from < last {
                assert_eq!((changed, told), (Ok(()), Ok(())), "from {from}");
                assert_eq!(route.tempo(), next);
            } else if from > last {
                let late = Err(HistoryError::Late);
                assert_eq!((changed, told), (late, late), "from {from}");
                assert_eq!(route, before, "nothing has changed");
            }
        }
    }
    // The same tempo with another point that changes nothing is the same.
    let mut route = Route::straight(song.clone());
    let mut idle = points.to_vec();
    idle.insert(1, hold(q(2, 1), q(120, 1)));
    assert_eq!(route.change_tempo(on(9_000), map(rate, &idle)), Ok(()));
}

#[test]
fn a_transport_that_does_not_roll_goes_at_the_speed_it_has_there() {
    let points = [ramp(q(0, 1), q(60, 1)), hold(q(8, 1), q(180, 1))];
    let song = map(100, &points);
    let speed = |history: &TransportHistory, frame: i64| {
        let mut pieces = history.pieces(on(frame), 1);
        let piece = pieces.next().unwrap().unwrap();
        assert_eq!(piece.transport, Transport::Stopped);
        let [now, later] = [0, 1_000_000].map(|frame| piece.tempo.speed_at(at(frame)).unwrap());
        assert_eq!(now, later, "it stays so");
        now
    };
    let history = |from| {
        let mut history = TransportHistory::new(on(50), from, song.clone(), None, 4).unwrap();
        history.stop(on(250)).unwrap();
        history.record_to(on(10_000)).unwrap();
        history
    };
    let whole = history(Quarters::ZERO);
    assert_eq!(speed(&whole, 0), q(60, 1));
    // 200 of 400 frames up from 60 to 180, less the one it never came to.
    assert_eq!(speed(&whole, 250), song.speed_at(at(199)));
    assert_eq!(speed(&whole, 9_999), song.speed_at(at(199)));
    assert_eq!(speed(&history(q(9, 1)), 10), q(180, 1));
}

/// A piece is only good for one time signature, too.
#[test]
fn pieces_are_cut_where_the_time_signature_changes() {
    let change = |bar, beats, unit| MeterChange {
        bar,
        meter: Meter::new(beats, unit).unwrap(),
    };
    // Two beats a second at 100 frames a second: a quarter note is 50 frames.
    let pulse = Pulse {
        tempo: map(100, &[hold(q(0, 1), q(120, 1))]),
        meters: MeterMap::new(vec![change(0, 4, 4), change(1, 7, 8), change(2, 3, 4)]).unwrap(),
    };
    let looping = Some(cycle(q(2, 1), q(10, 1)));
    let mut history = TransportHistory::new(on(0), Quarters::ZERO, pulse, looping, 8).unwrap();
    history.record_to(on(1_000)).unwrap();
    let pieces = history.pieces(on(100), 700);
    let cuts: Vec<_> = pieces.map(|piece| piece.unwrap().offset + 100).collect();
    // Bars at 4 and 15/2, the loop at 10, and then the same again from beat 2.
    assert_eq!(cuts, [100, 200, 375, 500, 600, 775]);
}

/// The first bar line that can still be reached is the first frame on which a
/// playhead that looks at every frame sees a new bar, or the loop's start.
#[test]
fn a_launch_lands_on_the_next_bar_of_a_song_that_goes_round() {
    let points = [
        hold(q(0, 1), q(174, 1)),
        ramp(q(4, 1), q(174, 1)),
        hold(q(19, 2), q(90, 1)),
    ];
    let song = map(1_000, &points);
    let change = |bar, beats, unit| MeterChange {
        bar,
        meter: Meter::new(beats, unit).unwrap(),
    };
    let meters = MeterMap::new(vec![change(0, 4, 4), change(1, 7, 8), change(3, 3, 16)]).unwrap();
    let mut landed = 0;
    for looping in [
        None,
        Some(cycle(q(4, 1), q(11, 1))),
        Some(cycle(q(5, 1), q(47, 4))),
        Some(cycle(q(1, 3), q(6, 1))),
    ] {
        let route = Route::new(song.clone(), looping).unwrap();
        let seen = |frame: i64| {
            let beat = route.quarters_at(on(frame)).unwrap();
            let pass = route.pass_at(beat).unwrap();
            (pass, meters.bar_at(route.place(beat).unwrap()).unwrap())
        };
        let origin = 77;
        let frames: Vec<_> = (0..20_000)
            .filter(|&f| f == 0 || seen(f) != seen(f - 1))
            .collect();
        let grid = Grid::bars(RenderFrame::new(origin), &route, &meters);
        let mut dice = Dice(5);
        for _ in 0..500 {
            let asked = dice.below_long(*frames.last().unwrap());
            let from = RenderFrame::new(asked + origin);
            let launch = commit_launch(&[], from, grid).unwrap();
            let expected = frames.iter().copied().find(|&line| line >= asked);
            assert_eq!(Some(launch.frame.get() - origin), expected, "{looping:?}");
            let on_time = route.frame_at(launch.position).unwrap();
            assert_eq!(Some(on_time.get()), expected, "at its exact beat");
            landed += 1;
        }
    }
    assert_eq!(landed, 2_000);
}

#[test]
fn a_frame_far_into_a_loop_is_found_as_quickly_as_any() {
    let points = [
        ramp(q(0, 1), q(60, 1)),
        ramp(q(4, 1), q(240, 1)),
        hold(q(8, 1), q(60, 1)),
    ];
    let song = map(48_000, &points);
    let looping = cycle(q(1, 1), q(6, 1));
    let route = Route::new(song, Some(looping)).unwrap();
    let far = Occurrence::new(192_000 * 3_600 * 10);
    let beat = route.quarters_at(far).unwrap();
    assert_eq!(route.frame_at(beat), Ok(far));
    let place = route.place(beat).unwrap();
    assert!(place >= looping.start() && place < looping.end());
}
