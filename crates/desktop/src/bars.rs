//! Bars on screen, and what snaps to them. They are as long as the time signatures of
//! the song have them.

use std::fmt::Write;

use studio::{point, signature};
use timing::{Meter, MeterMap, Quarters};

use crate::notes::beats;

/// How much room a number in the ruler needs, and one with a time signature.
const NUMBER: f32 = 32.0;
const SIGNED: f32 = 52.0;

/// What is pulled on the Arrangement goes from one of these to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Snap {
    Bar,
    /// A beat of the time signature, which is an eighth note in 7/8.
    Beat,
    Sixteenth,
    Fixed(Quarters),
}

/// The nearest place to something on screen, in quarter notes.
#[expect(clippy::cast_possible_truncation, reason = "a place on screen")]
fn quarters(beats: f32) -> Quarters {
    let parts = (beats * 4_096.0).round() as i64;
    Quarters::new(parts, 4_096).unwrap_or_default()
}

impl Snap {
    /// A place so many steps later than another one, or earlier. A place inside a bar
    /// stays as far into it when it goes by bars.
    pub(crate) fn later(self, meters: &MeterMap, at: Quarters, steps: i64) -> Quarters {
        let sixteenth = Quarters::new(1, 4).unwrap_or_default();
        let step = match self {
            Self::Bar => {
                let place = || {
                    let bar = meters.bar_at(at)?;
                    let into = at.minus(meters.bar_start(bar)?)?;
                    meters.bar_start(bar.saturating_add(steps))?.plus(into)
                };
                return place().unwrap_or(at);
            }
            Self::Beat => {
                let Ok(place) = meters.place_at(at) else {
                    return at;
                };
                let previous = steps < 0 && place.beat == 0;
                meters
                    .meter_in(place.bar.saturating_sub(i64::from(previous)))
                    .beat()
            }
            Self::Sixteenth => sixteenth,
            Self::Fixed(step) => step,
        };
        let by = step.times(steps);
        by.and_then(|by| at.plus(by)).unwrap_or(at)
    }

    /// The last of its places at or before one on screen.
    pub(crate) fn before(self, meters: &MeterMap, at: f32) -> Quarters {
        // A triplet line need not land on a 4096th. Choose the line
        // before converting its index back to exact musical time.
        let exact = quarters(at);
        match self {
            Self::Fixed(step) => Self::floor_fixed(at, step),
            Self::Sixteenth => Self::floor_fixed(at, Quarters::new(1, 4).unwrap_or_default()),
            Self::Bar => meters
                .bar_at(exact)
                .and_then(|bar| meters.bar_start(bar))
                .unwrap_or(exact),
            Self::Beat => meters
                .place_at(exact)
                .and_then(|place| exact.minus(place.past))
                .unwrap_or(exact),
        }
    }

    /// The one that is nearest to a place on screen. In the middle it is the later one.
    pub(crate) fn nearest(self, meters: &MeterMap, at: f32) -> Quarters {
        let before = self.before(meters, at);
        let after = self.later(meters, before, 1);
        if at - beats(before) < beats(after) - at {
            before
        } else {
            after
        }
    }

    /// Where something goes that is pulled this many beats, by whole steps from where
    /// it is.
    pub(crate) fn pulled(self, meters: &MeterMap, at: Quarters, by: f32) -> Quarters {
        let to = beats(at) + by;
        let step = match self {
            Self::Bar => {
                let bar = |at| meters.bar_at(at).unwrap_or(0);
                // It can be one off, because it need not be at the start of its bar.
                let near = bar(quarters(to)) - bar(at);
                let all = (near - 1..=near + 1).map(|steps| self.later(meters, at, steps));
                let away = |place: &Quarters| (beats(*place) - to).abs();
                // Of two that are as near it is the later one.
                let nearest = all.rev().min_by(|a, b| away(a).total_cmp(&away(b)));
                return nearest.unwrap_or(at);
            }
            Self::Beat => {
                // Move the beat under it, then put back the exact offset.
                let Ok(place) = meters.place_at(at) else {
                    return at;
                };
                let base = at.minus(place.past).unwrap_or(at);
                let line = self.nearest(meters, beats(base) + by);
                return line.plus(place.past).unwrap_or(at);
            }
            Self::Sixteenth => Quarters::new(1, 4).unwrap_or_default(),
            Self::Fixed(step) => step,
        };
        at.plus(Self::pulled_fixed(by, step)).unwrap_or(at)
    }

    pub(crate) fn floor_fixed(at: f32, step: Quarters) -> Quarters {
        #[expect(clippy::cast_possible_truncation, reason = "a place on screen")]
        let steps = (at / beats(step)).floor() as i64;
        let line = step.times(steps).unwrap_or_default();
        // Division can put a pointer on the previous line. Compare the
        // two exact candidates in the coordinates used to draw them.
        if let Ok(next) = line.plus(step)
            && beats(next) <= at
        {
            next
        } else if beats(line) > at {
            line.minus(step).unwrap_or(line)
        } else {
            line
        }
    }

    pub(crate) fn pulled_fixed(by: f32, step: Quarters) -> Quarters {
        #[expect(clippy::cast_possible_truncation, reason = "a place on screen")]
        let steps = (by / beats(step) + 0.5).floor() as i64;
        step.times(steps).unwrap_or_default()
    }
}

/// The bars from which on a time signature holds, up to the one that ends each. The last
/// has no end.
fn sections(meters: &MeterMap) -> impl Iterator<Item = (i64, Option<i64>, Meter)> {
    let changes = meters.changes();
    let ends = changes.iter().skip(1).map(|next| Some(i64::from(next.bar)));
    let all = changes.iter().zip(ends.chain([None]));
    all.map(|(change, end)| (i64::from(change.bar), end, change.meter))
}

/// The numbers over the bars, and where they are. Far away not every one fits. Where the
/// time signature changes, it says so.
pub(crate) fn numbers(meters: &MeterMap, width: f32, beat: f32) -> Vec<(f32, String)> {
    let is_common = meters.changes().len() == 1 && meters.meter_in(0) == Meter::default();
    let start = |bar| meters.bar_start(bar).unwrap_or_default();
    let mut numbers = vec![];
    for (first, end, meter) in sections(meters) {
        let bar = beats(meter.bar()) * beat;
        let every = [1_i64, 2, 4, 8, 16].into_iter();
        let mut every = every.zip([1.0, 2.0, 4.0, 8.0, 16.0]);
        let every = every.find(|&(_, bars)| bars * bar >= NUMBER);
        let every = every.map_or(16, |(every, _)| every);
        let ends = end.map(|end| beats(start(end)) * beat);
        let mut free = 0.0;
        for number in (first..).step_by(usize::try_from(every).unwrap_or(1)) {
            let at = start(number);
            let x = beats(at) * beat;
            if x >= width || ends.is_some_and(|ends| x >= ends) {
                break;
            }
            let is_first = number == first;
            let mut words = point(at, meters);
            let mut room = NUMBER;
            if is_first && !is_common {
                // Writing to text can't fail.
                let _always = write!(words, " {}", signature(meter));
                room = SIGNED;
            }
            let fits = ends.is_none_or(|ends| x + room <= ends);
            if is_first || (x >= free && fits) {
                numbers.push((x, words));
                free = x + room;
            }
        }
    }
    numbers
}

/// A line for every bar, or for every fourth where they are close together.
pub(crate) fn lines(meters: &MeterMap, width: f32, beat: f32, height: f32) -> String {
    let mut lines = String::new();
    for (first, end, _) in sections(meters) {
        for bar in (first..).step_by(if beat < 4.0 { 4 } else { 1 }) {
            let x = beats(meters.bar_start(bar).unwrap_or_default()) * beat;
            if x > width || end.is_some_and(|end| bar >= end) {
                break;
            }
            // Writing to text can't fail.
            let _always = write!(lines, "M{x} 0 V{height} ");
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use timing::MeterChange;

    use super::*;

    fn q(top: i64, bottom: u32) -> Quarters {
        Quarters::new(top, bottom).unwrap()
    }

    fn meters(changes: &[(u32, u8, u8)]) -> MeterMap {
        let change = |&(bar, beats, unit): &_| MeterChange {
            bar,
            meter: Meter::new(beats, unit).unwrap(),
        };
        MeterMap::new(changes.iter().map(change).collect()).unwrap()
    }

    /// Bars at 0, 4, 8, 11.5, 15 and 18.
    fn odd() -> MeterMap {
        meters(&[(0, 4, 4), (2, 7, 8), (4, 3, 4)])
    }

    #[test]
    fn each_drawn_triplet_line_is_its_own_floor() {
        for parts in [3_u16, 6, 12] {
            for step in 0..512_u16 {
                let drawn = f32::from(step) / f32::from(parts);
                let line = Snap::Fixed(q(1, parts.into()));
                assert_eq!(line.before(&odd(), drawn), q(step.into(), parts.into()));
            }
        }
    }

    #[test]
    fn a_triplet_line_is_its_own_floor() {
        let step = Snap::Fixed(q(1, 3));
        assert_eq!(step.before(&odd(), 1.0 / 3.0), q(1, 3));
        assert_eq!(step.before(&odd(), 0.333), Quarters::ZERO);
        assert_eq!(step.before(&odd(), 1.0), q(1, 1));
        assert_eq!(step.pulled(&odd(), q(1, 5), 1.0 / 6.0), q(8, 15));
    }

    #[test]
    fn a_beat_backward_crosses_a_meter_change_by_the_previous_beat() {
        let map = odd();
        assert_eq!(Snap::Beat.later(&map, q(8, 1), -1), q(7, 1));
        assert_eq!(Snap::Beat.later(&map, q(15, 1), -1), q(29, 2));
        assert_eq!(Snap::Beat.pulled(&map, q(8, 1), -0.9), q(7, 1));
    }

    #[test]
    fn what_is_pulled_goes_from_line_to_line() {
        let odd = odd();
        for (snap, at, by, to) in [
            (Snap::Bar, q(4, 1), 1.9, q(4, 1)),
            (Snap::Bar, q(4, 1), 2.0, q(8, 1)),
            (Snap::Bar, q(4, 1), 7.0, q(23, 2)),
            (Snap::Bar, q(8, 1), -2.1, q(4, 1)),
            // A beat into its bar it stays.
            (Snap::Bar, q(5, 1), 3.9, q(9, 1)),
            (Snap::Bar, q(0, 1), 17.9, q(18, 1)),
            (Snap::Beat, q(1, 1), 1.4, q(2, 1)),
            (Snap::Beat, q(1, 1), -0.5, q(1, 1)),
            // An eighth note.
            (Snap::Beat, q(8, 1), 1.4, q(19, 2)),
            (Snap::Sixteenth, q(1, 3), 0.3, q(7, 12)),
        ] {
            assert_eq!(snap.pulled(&odd, at, by), to, "{snap:?} {at:?} {by}");
        }
        for (snap, at, before, nearest) in [
            (Snap::Bar, 9.8, q(8, 1), q(23, 2)),
            (Snap::Bar, 9.7, q(8, 1), q(8, 1)),
            (Snap::Beat, 8.6, q(17, 2), q(17, 2)),
            (Snap::Beat, 3.5, q(3, 1), q(4, 1)),
            (Snap::Sixteenth, 0.9, q(3, 4), q(1, 1)),
        ] {
            assert_eq!(snap.before(&odd, at), before);
            assert_eq!(snap.nearest(&odd, at), nearest, "{snap:?} {at}");
        }
    }

    #[test]
    fn numbers_say_where_the_time_signature_changes() {
        let words =
            |meters: &MeterMap, width, beat| -> Vec<(f32, String)> { numbers(meters, width, beat) };
        let plain = |x, words: &str| (x, words.to_owned());
        let common = words(&MeterMap::default(), 100.0, 8.0);
        let expected = [(0.0, "1"), (32.0, "2"), (64.0, "3"), (96.0, "4")];
        assert_eq!(common, expected.map(|(x, words)| plain(x, words)));
        let far = words(&MeterMap::default(), 100.0, 1.0);
        let expected = [(0.0, "1"), (32.0, "9"), (64.0, "17"), (96.0, "25")];
        assert_eq!(far, expected.map(|(x, words)| plain(x, words)));
        let close = words(&odd(), 400.0, 20.0);
        let expected = [
            (0.0, "1 4/4"),
            (80.0, "2"),
            (160.0, "3 7/8"),
            (230.0, "4"),
            (300.0, "5 3/4"),
            (360.0, "6"),
        ];
        assert_eq!(close, expected.map(|(x, words)| plain(x, words)));
        // There is only room for where it changes.
        let expected = [(0.0, "1 4/4"), (64.0, "3 7/8"), (120.0, "5 3/4")];
        let narrow = words(&odd(), 150.0, 8.0);
        assert_eq!(narrow, expected.map(|(x, words)| plain(x, words)));
        let lines = lines(&odd(), 40.0, 2.0, 9.0);
        assert_eq!(lines, "M0 0 V9 M16 0 V9 M30 0 V9 ");
    }
}
