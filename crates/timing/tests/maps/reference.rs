//! What `tests/reference/tempo_map.py` found, which knows nothing of this code.

use timing::{Curve, Lap, Quarters, TempoMap, TempoPoint};

use crate::{
    json::Json,
    support::{at, cycle, on},
};

const FOUND: &str = include_str!("../../../../tests/reference/tempo_map.json");

fn frame(number: i128) -> i64 {
    number.try_into().expect("a frame")
}

fn beat(top: i128, bottom: i128) -> Quarters {
    Quarters::from_ratio(top, bottom).expect("a real fraction")
}

fn map_of(case: &Json) -> TempoMap {
    let rate = u32::try_from(case.get("rate").number()).expect("a rate");
    let point = |row: &Json| {
        let row = row.numbers();
        TempoPoint {
            at: beat(row[0], row[1]),
            speed: beat(row[2], row[3]),
            curve: if row[4] == 1 {
                Curve::Ramp
            } else {
                Curve::Hold
            },
        }
    };
    let points = case.get("points").list().iter().map(point).collect();
    TempoMap::new(rate, points).expect("a song that can be played")
}

/// Never behind what the reference has, and ahead by `slack` grains at most.
fn check(place: Quarters, expected: Quarters, slack: i128, map: &TempoMap, what: &str) {
    if slack == 0 {
        assert_eq!(place, expected, "{what}");
        return;
    }
    let grain = beat(slack, 60_480_000 * i128::from(map.sample_rate()));
    let most = expected.plus(grain).expect("a short song");
    assert!(
        (expected..=most).contains(&place),
        "{what}: {place:?} against {expected:?}"
    );
}

#[test]
fn every_song_agrees_with_a_playhead_that_walks_through_it() {
    let found = Json::read(FOUND).expect("what the reference writes");
    let (mut places, mut frames) = (0, 0);
    for case in found.list() {
        let (map, name) = (map_of(case), case.get("name"));
        let what = |row: &[i128]| format!("{name:?}, {row:?}");
        let rows = case.get("places").list().iter().map(Json::numbers);
        let looping = case.get("loop").numbers();
        if looping.is_empty() && case.get("frames").list().is_empty() {
            let lap = Lap::start(&map, on(0), Quarters::ZERO).unwrap();
            for row in rows {
                let expected = beat(row[1], row[2]);
                let place = map.quarters_at(at(frame(row[0])));
                check(place, expected, row[4], &map, &what(&row));
                assert_eq!(lap.place_at(&map, on(frame(row[0]))), Ok(place));
                places += 1;
            }
        } else if looping.is_empty() {
            for row in rows {
                let here = at(frame(row[0]));
                check(
                    map.quarters_at(here),
                    beat(row[1], row[2]),
                    row[5],
                    &map,
                    &what(&row),
                );
                let speed = beat(row[3], row[4]);
                assert_eq!(map.speed_at(here), speed, "{}", what(&row));
                places += 1;
            }
        } else {
            let [start, end] = [0, 2].map(|i| beat(looping[i], looping[i + 1]));
            let repeat = map.repeat(cycle(start, end)).unwrap();
            let first = Lap::start(&map, on(0), Quarters::ZERO).unwrap();
            for row in rows {
                let here = on(frame(row[0]));
                let lap = first.under_way(&map, &repeat, here).unwrap();
                assert_eq!(i128::from(lap.number()), row[3], "{}", what(&row));
                let place = lap.place_at(&map, here).unwrap();
                check(place, beat(row[1], row[2]), row[4], &map, &what(&row));
                places += 1;
            }
        }
        for row in case.get("frames").list().iter().map(Json::numbers) {
            let first = map.frame_at(beat(row[0], row[1]));
            assert_eq!(first, Ok(at(frame(row[2]))), "{}", what(&row));
            frames += 1;
        }
    }
    assert!(places > 1_700 && frames > 100, "{places} and {frames}");
}
