//! How fast a song goes, and where its bars are.

use serde::{Deserialize, Serialize};
use timing::{Curve, Meter, MeterError, MeterMap, Pulse, Quarters, TempoError, TempoMap};

use crate::{Project, beats};

/// The slowest and the fastest there is, in quarter notes per minute.
const SLOWEST: Quarters = Quarters::whole(1);
pub(crate) const FASTEST: Quarters = Quarters::whole(1_000);

/// A beat from which on the tempo is another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TempoPoint {
    #[serde(with = "beats")]
    pub at: Quarters,
    /// Quarter notes per minute.
    #[serde(with = "beats")]
    pub speed: Quarters,
    /// It changes evenly over time until it has the speed of the next point there,
    /// instead of holding.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ramp: bool,
}

/// A bar from which on another time signature holds. Bars count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterChange {
    pub bar: u32,
    /// The upper number, and the lower one.
    pub beats: u8,
    pub unit: u8,
}

/// One edit of the tempo. A point is known by its number among
/// [`Project::tempo_points`], and the first of them is always on beat 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TempoEdit {
    /// Put a point on a beat, in place of one that is there.
    Add(TempoPoint),
    /// Move a point as far as the ones before and after it, and set its speed. The
    /// first stays where it is.
    Change {
        point: usize,
        at: Quarters,
        speed: Quarters,
    },
    /// Have it change evenly until the next point, or hold.
    Ramp { point: usize, ramp: bool },
    /// The one before it goes on. The first can't be removed.
    Remove(usize),
}

impl TempoEdit {
    /// What undoing it is called.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Add(_) => "Add tempo",
            Self::Change { .. } => "Tempo",
            Self::Ramp { .. } => "Tempo ramp",
            Self::Remove(_) => "Delete tempo",
        }
    }
}

impl Project {
    /// Every tempo point in time order. The first is where the song begins, and more
    /// than one can be on any other beat.
    #[must_use]
    pub fn tempo_points(&self) -> Vec<TempoPoint> {
        // Of those on beat 0 the last one counts, and the speed comes before them.
        let on_start = |point: &&TempoPoint| point.at == Quarters::ZERO;
        let ahead = self.tempos.iter().take_while(on_start).count();
        let (first, rest) = self.tempos.split_at(ahead);
        let start = first.last().copied().unwrap_or(TempoPoint {
            at: Quarters::ZERO,
            speed: self.speed,
            ramp: false,
        });
        [start].into_iter().chain(rest.iter().copied()).collect()
    }

    /// The number of the point whose speed holds at a place, or changes from there.
    #[must_use]
    pub fn tempo_point_at(&self, place: Quarters) -> usize {
        let points = self.tempo_points();
        let begun = points.partition_point(|point| point.at <= place);
        begun.saturating_sub(1)
    }

    /// Every bar of the song.
    ///
    /// # Errors
    /// What is wrong with a time signature, for whoever wrote it.
    pub fn meters(&self) -> Result<MeterMap, String> {
        let mut changes = vec![];
        if self.meters.first().is_none_or(|first| first.bar > 0) {
            let meter = Meter::default();
            changes.push(timing::MeterChange { bar: 0, meter });
        }
        for &MeterChange { bar, beats, unit } in &self.meters {
            let meter = Meter::new(beats, unit).ok_or_else(|| {
                let bar = u64::from(bar) + 1;
                format!("there is no time signature of {beats}/{unit} for bar {bar}")
            })?;
            changes.push(timing::MeterChange { bar, meter });
        }
        let bars: Vec<_> = changes.iter().map(|change| change.bar).collect();
        MeterMap::new(changes).map_err(|error| {
            let MeterError::Order { change } = error else {
                return error.to_string();
            };
            let bar = bars.get(change).map_or(1, |&bar| u64::from(bar) + 1);
            format!("the time signature of bar {bar} comes after a later one")
        })
    }

    /// How the song goes at a sample rate.
    ///
    /// # Errors
    /// Why it can't be played, for whoever wrote it.
    pub fn pulse(&self, sample_rate: u32) -> Result<Pulse, String> {
        let meters = self.meters()?;
        let start = TempoPoint {
            at: Quarters::ZERO,
            speed: self.speed,
            ramp: false,
        };
        let points: Vec<_> = [&start].into_iter().chain(&self.tempos).copied().collect();
        let made = points.iter().map(|point| timing::TempoPoint {
            at: point.at,
            speed: point.speed,
            curve: if point.ramp { Curve::Ramp } else { Curve::Hold },
        });
        let tempo = TempoMap::new(sample_rate, made.collect());
        let tempo = tempo.map_err(|error| why(error, &points, &meters))?;
        Ok(Pulse { tempo, meters })
    }

    /// Write the tempos and bars that went with an unrolled Arrangement.
    /// The file has an implicit first hold at zero, followed by any
    /// explicit points there. Preserve their order through a jump.
    pub(crate) fn write_performance_clock(
        &mut self,
        before: &Pulse,
        after: &Pulse,
    ) -> Result<(), &'static str> {
        if before.tempo != after.tempo {
            let (first, rest) = after
                .tempo
                .points()
                .split_first()
                .ok_or("The performance has no starting tempo.")?;
            self.speed = first.speed;
            let points = if first.curve == Curve::Hold {
                rest
            } else {
                after.tempo.points()
            };
            self.tempos = points
                .iter()
                .map(|point| TempoPoint {
                    at: point.at,
                    speed: point.speed,
                    ramp: point.curve == Curve::Ramp,
                })
                .collect();
        }
        if before.meters != after.meters {
            self.meters = after
                .meters
                .changes()
                .iter()
                .map(|change| MeterChange {
                    bar: change.bar,
                    beats: change.meter.beats(),
                    unit: change.meter.unit(),
                })
                .collect();
        }
        Ok(())
    }

    pub(crate) fn edit_tempo(&mut self, edit: &TempoEdit) {
        let mut points = self.tempo_points();
        let mut moved = None;
        let sensible = |speed: Quarters| speed.clamp(SLOWEST, FASTEST);
        match *edit {
            TempoEdit::Add(new) if new.at < Quarters::ZERO => return,
            TempoEdit::Add(new) => {
                let new = TempoPoint {
                    speed: sensible(new.speed),
                    ..new
                };
                let after = points.partition_point(|point| point.at <= new.at);
                match after.checked_sub(1).map(|last| &mut points[last]) {
                    Some(last) if last.at == new.at => *last = new,
                    _ => points.insert(after, new),
                }
            }
            TempoEdit::Change { point, at, speed } => {
                let before = point
                    .checked_sub(1)
                    .map(|before| points[before.min(points.len() - 1)].at);
                let after = points.get(point.saturating_add(1)).map(|after| after.at);
                let Some(here) = points.get_mut(point) else {
                    return;
                };
                here.speed = sensible(speed);
                if let Some(before) = before {
                    let at = after.map_or(at, |after| at.min(after)).max(before);
                    moved = Some((point, here.at, Some(at)));
                    here.at = at;
                }
            }
            TempoEdit::Ramp { point, ramp } => {
                if let Some(point) = points.get_mut(point) {
                    point.ramp = ramp;
                }
            }
            TempoEdit::Remove(point) => {
                if point > 0 && point < points.len() {
                    let gone = points.remove(point);
                    moved = Some((point, gone.at, None));
                }
            }
        }
        let mut next = Self {
            speed: points[0].speed,
            ..Self::default()
        };
        // The first point shown is the last one at zero. Preserve the whole
        // group if any of them says something the speed alone cannot carry.
        let keep = self.beside.has_first_tempo();
        let skip = usize::from(!points[0].ramp && !keep);
        let at_zero = self
            .tempos
            .partition_point(|point| point.at == Quarters::ZERO);
        let extra = if keep { at_zero.saturating_sub(1) } else { 0 };
        next.tempos.extend_from_slice(&self.tempos[..extra]);
        next.tempos.extend(points.into_iter().skip(skip));
        next.meters.clone_from(&self.meters);
        // A ramp lasts longer in frames the more of them there are in a second.
        if next.pulse(192_000).is_ok() {
            if let Some((point, from, to)) = moved {
                let before = &next.tempos[..extra + point - skip];
                self.beside
                    .change_point(None, &before.iter().map(|p| p.at), from, to);
            }
            (self.speed, self.tempos) = (next.speed, next.tempos);
        }
    }

    pub(crate) fn edit_meter(&mut self, bar: u32, meter: Option<Meter>) {
        let place = self.meters.partition_point(|change| change.bar < bar);
        let is_there = self.meters.get(place).is_some_and(|there| there.bar == bar);
        if is_there {
            self.meters.remove(place);
        }
        let before = place
            .checked_sub(1)
            .and_then(|before| self.meters.get(before));
        let before = before.map_or((4, 4), |before| (before.beats, before.unit));
        let new = meter.map(|meter| (meter.beats(), meter.unit()));
        if let Some((beats, unit)) = new.filter(|new| *new != before) {
            self.meters.insert(place, MeterChange { bar, beats, unit });
        }
    }
}

/// What is wrong with a tempo, and where that is as a musician counts.
fn why(error: TempoError, points: &[TempoPoint], meters: &MeterMap) -> String {
    let (point, what) = match error {
        TempoError::Order { point } => (point, "comes after a later one"),
        TempoError::Speed { point } => {
            let speed = points.get(point).map(|point| point.speed);
            let what = if speed > Some(FASTEST) {
                "is too fast"
            } else if speed < Some(SLOWEST) {
                "is too slow"
            } else {
                "is finer than can be played"
            };
            (point, what)
        }
        TempoError::TooFine { point } => (point, "is not on a beat that can be played"),
        TempoError::RampTooLong { point } => (point, "takes too long to reach the next"),
        TempoError::TooFar { point } => (point, "is too far into the song"),
        TempoError::SampleRate | TempoError::NoStart => return error.to_string(),
    };
    let at = points.get(point).map_or(Quarters::ZERO, |point| point.at);
    let bar = meters.bar_at(at).unwrap_or(0);
    let is_on_line = meters.bar_start(bar) == Ok(at);
    let where_ = if is_on_line { "at" } else { "in" };
    format!("the tempo {where_} bar {} {what}", bar.saturating_add(1))
}
