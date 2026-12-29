use std::{error::Error, fmt, sync::Arc};

use crate::{OutOfRange, Quarters};

/// Every bar line is on a whole number of these to the quarter note.
const EIGHTHS: u32 = 8;

/// A time signature, such as 7/8.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Meter {
    beats: u8,
    unit: u8,
}

/// 4/4, as long as nobody says otherwise.
impl Default for Meter {
    fn default() -> Self {
        Self { beats: 4, unit: 4 }
    }
}

impl Meter {
    /// `beats` is the upper number, from 1 to 99. `unit` is the lower one: 1, 2,
    /// 4, 8, 16 or 32.
    #[must_use]
    pub fn new(beats: u8, unit: u8) -> Option<Self> {
        let real = (1..=99).contains(&beats) && unit.is_power_of_two() && unit <= 32;
        real.then_some(Self { beats, unit })
    }

    /// The upper number.
    #[must_use]
    pub const fn beats(self) -> u8 {
        self.beats
    }

    /// The lower number.
    #[must_use]
    pub const fn unit(self) -> u8 {
        self.unit
    }

    /// How long a bar is.
    #[must_use]
    pub fn bar(self) -> Quarters {
        eighths(self.bar_eighths())
    }

    /// How long one of its beats is. In 7/8 that is an eighth note.
    #[must_use]
    pub fn beat(self) -> Quarters {
        eighths(self.beat_eighths())
    }

    fn beat_eighths(self) -> i64 {
        i64::from(32_u8.checked_div(self.unit).unwrap_or(1))
    }

    fn bar_eighths(self) -> i64 {
        self.beat_eighths().saturating_mul(self.beats.into())
    }
}

fn eighths(count: i64) -> Quarters {
    Quarters::reduced(count.into(), EIGHTHS.into())
}

/// A bar from which on another time signature holds. Bars count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeterChange {
    pub bar: u32,
    pub meter: Meter,
}

/// Why a song could not have these bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeterError {
    /// Bar 0 has no time signature.
    NoStart,
    /// It is not in a later bar than the one that it follows.
    Order { change: usize },
}

impl fmt::Display for MeterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoStart => f.write_str("the song has no time signature in its first bar"),
            Self::Order { change } => {
                write!(f, "time signature {change} is not after the last one")
            }
        }
    }
}

impl Error for MeterError {}

/// A position as musicians count it, from 0. Before the song, bars are negative,
/// and beats still count up inside them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarPlace {
    pub bar: i64,
    /// Beats of the length that the bar's own time signature has.
    pub beat: u32,
    /// How far it is past that beat, in quarter notes. Always less than a beat.
    pub past: Quarters,
}

/// Every time signature of a song, and with it where the bars are. They can only
/// change on a bar line, because they are kept by the number of their bar.
///
/// What comes before the song has the bars that it begins with. The last bar
/// there is −1, and it ends on beat 0. A clone shares the map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeterMap {
    changes: Arc<[MeterChange]>,
    /// Where each of them is, in eighths of a quarter note.
    starts: Arc<[i64]>,
}

/// Every bar is 4/4.
impl Default for MeterMap {
    fn default() -> Self {
        Meter::default().into()
    }
}

/// Every bar is the same.
impl From<Meter> for MeterMap {
    fn from(meter: Meter) -> Self {
        Self {
            changes: [MeterChange { bar: 0, meter }].into(),
            starts: [0].into(),
        }
    }
}

impl MeterMap {
    /// # Errors
    /// What is wrong, and with which change.
    pub fn new(changes: Vec<MeterChange>) -> Result<Self, MeterError> {
        if changes.first().is_none_or(|first| first.bar != 0) {
            return Err(MeterError::NoStart);
        }
        let (mut starts, mut start) = (vec![0], 0_i64);
        for (change, pair) in (1..).zip(changes.windows(2)) {
            let bars = pair[1].bar.checked_sub(pair[0].bar);
            let bars = bars.filter(|&bars| bars > 0);
            let bars = bars.ok_or(MeterError::Order { change })?;
            // Even 2^32 of the longest bars are less than 2^44 of these.
            start = start.saturating_add(pair[0].meter.bar_eighths().saturating_mul(bars.into()));
            starts.push(start);
        }
        Ok(Self {
            changes: changes.into(),
            starts: starts.into(),
        })
    }

    /// Whether both are clones of one map.
    pub(crate) fn is_shared_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.changes, &other.changes)
    }

    #[must_use]
    pub fn changes(&self) -> &[MeterChange] {
        &self.changes
    }

    /// The time signature of a bar.
    #[must_use]
    pub fn meter_in(&self, bar: i64) -> Meter {
        self.changes[self.by_bar(bar)].meter
    }

    /// The time signature at a position.
    ///
    /// # Errors
    /// The position does not fit.
    pub fn meter_at(&self, position: Quarters) -> Result<Meter, OutOfRange> {
        Ok(self.meter_in(self.bar_at(position)?))
    }

    /// Where a bar begins.
    ///
    /// # Errors
    /// That does not fit.
    pub fn bar_start(&self, bar: i64) -> Result<Quarters, OutOfRange> {
        let start = || {
            let change = self.by_bar(bar);
            let MeterChange { bar: from, meter } = self.changes[change];
            let bars = bar.checked_sub(from.into())?;
            let since = bars.checked_mul(meter.bar_eighths())?;
            self.starts[change].checked_add(since)
        };
        start().map(eighths).ok_or(OutOfRange)
    }

    /// The number of the bar that a position is in.
    ///
    /// # Errors
    /// The position does not fit.
    pub fn bar_at(&self, position: Quarters) -> Result<i64, OutOfRange> {
        // Bar lines are on whole eighths, so the rest makes no difference.
        let here = position.whole_steps(eighths(1))?;
        let begun = self.starts.partition_point(|&start| start <= here);
        let change = begun.saturating_sub(1);
        let MeterChange { bar, meter } = self.changes[change];
        let since = here.checked_sub(self.starts[change]).ok_or(OutOfRange)?;
        let bars = since.checked_div_euclid(meter.bar_eighths());
        bars.and_then(|bars| bars.checked_add(bar.into()))
            .ok_or(OutOfRange)
    }

    /// A position by its bar, its beat and what is left, exactly.
    ///
    /// # Errors
    /// The position does not fit.
    pub fn place_at(&self, position: Quarters) -> Result<BarPlace, OutOfRange> {
        let bar = self.bar_at(position)?;
        let (into, length) = (
            position.minus(self.bar_start(bar)?)?,
            self.meter_in(bar).beat(),
        );
        let beat = into.whole_steps(length)?;
        Ok(BarPlace {
            bar,
            beat: u32::try_from(beat).map_err(|_| OutOfRange)?,
            past: into.minus(length.times(beat)?)?,
        })
    }

    /// The position that a bar, a beat and what is left stand for.
    ///
    /// # Errors
    /// The bar has no such beat, the rest is as long as a beat or negative, or
    /// the position does not fit.
    pub fn position_of(&self, place: BarPlace) -> Result<Quarters, OutOfRange> {
        let BarPlace { bar, beat, past } = place;
        let meter = self.meter_in(bar);
        if beat >= meter.beats.into() || past < Quarters::ZERO || past >= meter.beat() {
            return Err(OutOfRange);
        }
        let into = meter.beat().times(beat.into())?.plus(past)?;
        self.bar_start(bar)?.plus(into)
    }

    /// The first bar line at a position or after it, and the number of the bar
    /// that begins there.
    ///
    /// # Errors
    /// It does not fit.
    pub fn bar_at_or_after(&self, position: Quarters) -> Result<(i64, Quarters), OutOfRange> {
        let bar = self.bar_at(position)?;
        let start = self.bar_start(bar)?;
        if start == position {
            Ok((bar, start))
        } else {
            self.bar_after(position)
        }
    }

    /// The first bar line later than a position, and the number of its bar.
    ///
    /// # Errors
    /// It does not fit.
    pub fn bar_after(&self, position: Quarters) -> Result<(i64, Quarters), OutOfRange> {
        let next = self.bar_at(position)?.checked_add(1).ok_or(OutOfRange)?;
        Ok((next, self.bar_start(next)?))
    }

    /// The first bar line later than a position from which on another time signature
    /// holds. `None` if the one there holds for good.
    pub(crate) fn change_after(&self, position: Quarters) -> Option<Quarters> {
        if self.starts.len() < 2 {
            return None;
        }
        let here = position.whole_steps(eighths(1)).ok()?;
        let begun = self.starts.partition_point(|&start| start <= here);
        self.starts.get(begun).copied().map(eighths)
    }

    /// The last change that is in a bar or before it.
    fn by_bar(&self, bar: i64) -> usize {
        let begun = self
            .changes
            .partition_point(|change| i64::from(change.bar) <= bar);
        begun.saturating_sub(1)
    }
}
