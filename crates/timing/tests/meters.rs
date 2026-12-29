//! Bars, against bars that are counted one at a time.

use timing::{BarPlace, Meter, MeterChange, MeterError, MeterMap, OutOfRange, Quarters};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn meter(beats: u8, unit: u8) -> Meter {
    Meter::new(beats, unit).expect("a real meter")
}

fn map(changes: &[(u32, u8, u8)]) -> MeterMap {
    let change = |&(bar, beats, unit): &_| MeterChange {
        bar,
        meter: meter(beats, unit),
    };
    MeterMap::new(changes.iter().map(change).collect()).expect("valid in these tests")
}

fn place(bar: i64, beat: u32, past: Quarters) -> BarPlace {
    BarPlace { bar, beat, past }
}

#[test]
fn a_meter_has_from_one_to_ninety_nine_beats_of_a_written_length() {
    for beats in 0..=255 {
        for unit in 0..=255 {
            let allowed = (1..=99).contains(&beats) && [1, 2, 4, 8, 16, 32].contains(&unit);
            let made = Meter::new(beats, unit);
            assert_eq!(made.is_some(), allowed, "{beats}/{unit}");
            if let Some(made) = made {
                assert_eq!((made.beats(), made.unit()), (beats, unit));
                assert_eq!(made.bar(), q(4 * i64::from(beats), unit.into()));
                assert_eq!(made.beat(), q(4, unit.into()));
            }
        }
    }
    assert_eq!(meter(7, 8).bar(), q(7, 2));
}

#[test]
fn a_map_that_makes_no_sense_says_why() {
    let change = |bar| MeterChange {
        bar,
        meter: meter(4, 4),
    };
    let refused = |bars: &[u32]| {
        let changes = bars.iter().copied().map(change).collect();
        MeterMap::new(changes).unwrap_err()
    };
    assert_eq!(refused(&[]), MeterError::NoStart);
    assert_eq!(refused(&[1]), MeterError::NoStart);
    assert_eq!(refused(&[0, 4, 4]), MeterError::Order { change: 2 });
    assert_eq!(refused(&[0, 4, 3]), MeterError::Order { change: 2 });
    let said = [refused(&[]), refused(&[0, 0])].map(|error| error.to_string());
    assert_ne!(said[0], said[1]);
}

#[test]
fn bars_beats_and_what_is_left_are_exact() {
    // Two bars of 4/4, two of 7/8, then 3/4.
    let map = map(&[(0, 4, 4), (2, 7, 8), (4, 3, 4)]);
    let bars: Vec<_> = (-2..7).map(|bar| map.bar_start(bar).unwrap()).collect();
    let starts = [
        q(-8, 1),
        q(-4, 1),
        q(0, 1),
        q(4, 1),
        q(8, 1),
        q(23, 2),
        q(15, 1),
        q(18, 1),
        q(21, 1),
    ];
    assert_eq!(bars, starts);
    for (position, there) in [
        (q(0, 1), place(0, 0, q(0, 1))),
        (q(29, 4), place(1, 3, q(1, 4))),
        (q(8, 1), place(2, 0, q(0, 1))),
        // The fourth eighth of a 7/8 bar and a third of another.
        (q(29, 3), place(2, 3, q(1, 6))),
        (q(45, 4), place(2, 6, q(1, 4))),
        (q(15, 1), place(4, 0, q(0, 1))),
        (q(-1, 3), place(-1, 3, q(2, 3))),
        (q(-4, 1), place(-1, 0, q(0, 1))),
        (q(-13, 3), place(-2, 3, q(2, 3))),
    ] {
        assert_eq!(map.place_at(position), Ok(there), "{position:?}");
        assert_eq!(map.position_of(there), Ok(position));
        assert_eq!(map.bar_at(position), Ok(there.bar));
    }
    assert_eq!(map.meter_at(q(23, 2)), Ok(meter(7, 8)));
    assert_eq!(map.meter_at(q(-1, 9)), Ok(meter(4, 4)));
    let meters = [-9, 1, 2, 3, 4, 900].map(|bar| map.meter_in(bar));
    let expected = [(4, 4), (4, 4), (7, 8), (7, 8), (3, 4), (3, 4)];
    assert_eq!(meters, expected.map(|(beats, unit)| meter(beats, unit)));
    assert_eq!(map.changes().len(), 3);
}

#[test]
fn the_next_bar_line_is_at_a_position_or_after_it() {
    let map = map(&[(0, 4, 4), (1, 5, 16)]);
    let next = |position| map.bar_at_or_after(position).unwrap();
    assert_eq!(next(q(0, 1)), (0, q(0, 1)));
    assert_eq!(next(q(1, 1_000)), (1, q(4, 1)));
    assert_eq!(next(q(4, 1)), (1, q(4, 1)));
    assert_eq!(next(q(401, 100)), (2, q(21, 4)));
    assert_eq!(next(q(-1, 1_000)), (0, q(0, 1)));
    assert_eq!(next(q(-4, 1)), (-1, q(-4, 1)));
    let after = |position| map.bar_after(position).unwrap();
    assert_eq!(after(q(0, 1)), (1, q(4, 1)));
    assert_eq!(after(q(-1, 1)), (0, q(0, 1)));
    assert_eq!(after(q(4, 1)), (2, q(21, 4)));
}

#[test]
fn a_place_that_its_bar_does_not_have_is_an_error() {
    let map = map(&[(0, 4, 4), (1, 3, 8)]);
    let position = |bar, beat, past| map.position_of(place(bar, beat, past));
    assert_eq!(position(0, 3, q(1, 2)), Ok(q(7, 2)));
    assert_eq!(position(0, 4, q(0, 1)), Err(OutOfRange));
    assert_eq!(position(1, 3, q(0, 1)), Err(OutOfRange));
    assert_eq!(position(1, 2, q(1, 2)), Err(OutOfRange));
    assert_eq!(position(1, 2, q(-1, 9)), Err(OutOfRange));
    assert_eq!(map.bar_start(i64::MAX), Err(OutOfRange));
    assert_eq!(map.bar_start(i64::MIN), Err(OutOfRange));
    assert_eq!(map.place_at(q(i64::MAX, 1)), Err(OutOfRange));
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(end)).expect("below a small number")
    }
}

#[test]
fn any_song_has_the_bars_that_counting_finds() {
    for seed in 1..=600 {
        let mut dice = Dice(seed);
        let (mut bar, mut changes) = (0, vec![]);
        for _ in 0..=dice.below(6) {
            let beats = u8::try_from(1 + dice.below(99)).unwrap();
            let unit = [1, 2, 4, 8, 16, 32][dice.below(6) as usize];
            changes.push((bar, beats, unit));
            bar += 1 + dice.below(9);
        }
        let map = map(&changes);
        // Lay every bar after the one before it, and look.
        let meter_of = |bar: i64| {
            let holds = |change: &&(u32, u8, u8)| i64::from(change.0) <= bar;
            let &(_, beats, unit) = changes.iter().rev().find(holds).unwrap_or(&changes[0]);
            (beats, q(4, unit.into()))
        };
        let length = |bar| {
            let (beats, beat) = meter_of(bar);
            beat.times(beats.into()).unwrap()
        };
        let mut starts = vec![(0, Quarters::ZERO)];
        for bar in 0..40 {
            let start = starts[starts.len() - 1].1;
            starts.push((bar + 1, start.plus(length(bar)).unwrap()));
        }
        for bar in 1..5 {
            let start = starts[0].1.minus(length(-bar)).unwrap();
            starts.insert(0, (-bar, start));
        }
        for pair in starts.windows(2) {
            let ((bar, start), (next, end)) = (pair[0], pair[1]);
            assert_eq!(map.bar_start(bar), Ok(start), "seed {seed}, bar {bar}");
            let (beats, beat) = meter_of(bar);
            for _ in 0..6 {
                let thousandths = i64::from(dice.below(1_000));
                let count = dice.below(beats.into());
                let (top, bottom) = beat.times(thousandths).unwrap().ratio();
                let past = Quarters::from_ratio(top, bottom * 1_000).unwrap();
                let position = start.plus(beat.times(count.into()).unwrap());
                let position = position.and_then(|on| on.plus(past)).unwrap();
                let there = place(bar, count, past);
                assert_eq!(map.place_at(position), Ok(there), "seed {seed}");
                assert_eq!(map.position_of(there), Ok(position));
                let line = if position == start {
                    (bar, start)
                } else {
                    (next, end)
                };
                assert_eq!(map.bar_at_or_after(position), Ok(line));
                assert_eq!(map.bar_after(position), Ok((next, end)));
            }
        }
    }
}
