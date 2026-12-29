//! A set of shared choices in each direction. Compile all recording
//! boundaries once before they enter the scheduler.

use std::sync::Arc;

use crate::{BeatMap, Quarters};

/// Distance from the start in listening order, and a repeat distance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Period {
    pub at: u32,
    pub lag: u32,
}

/// A checked interval of the original recording. The last sample
/// belongs to this interval, the next sample starts the next attack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attack {
    pub beat: Quarters,
    pub first: u32,
    pub last: u32,
    pub lag: u32,
    pub guard: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Guide {
    frames: u64,
    cents: i16,
    attacks: [Box<[Attack]>; 2],
}

impl BeatMap {
    /// Give all readings of this clock one set of pitch decisions.
    /// Reject even one bad shift, gap at zero or repeated start.
    #[must_use]
    pub fn with_periods(
        mut self,
        frames: u64,
        cents: i16,
        forward: &[Period],
        backward: &[Period],
    ) -> Option<Self> {
        if !(1..=Self::LAST_FRAME).contains(&frames)
            || self.points.last()?.frame > frames
            || cents.unsigned_abs() > 1200
        {
            return None;
        }
        let attacks = [
            self.attacks(forward, frames, false)?,
            self.attacks(backward, frames, true)?,
        ];
        self.guide = Some(Arc::new(Guide {
            frames,
            cents,
            attacks,
        }));
        Some(self)
    }

    fn attacks(&self, periods: &[Period], frames: u64, reverse: bool) -> Option<Box<[Attack]>> {
        if periods.first()?.at != 0 || periods.len() > Self::MOST {
            return None;
        }
        let part = |i: usize| {
            let &Period { at, lag } = periods.get(i)?;
            let at = u64::from(at);
            let end = periods
                .get(i.checked_add(1)?)
                .map_or(frames, |p| u64::from(p.at));
            let size = end.checked_sub(at).filter(|n| *n != 0)?;
            let guard = self
                .rate()
                .div_ceil(250)
                .min(1024)
                .min(lag)
                .min(u32::try_from(size / 4).ok()?);
            let width = u64::from(lag).checked_mul(2)?.checked_add(guard.into())?;
            if end > frames || lag > 4096 || (lag == 0) != (size == 1) || width > size {
                return None;
            }
            let physical = |i: u64| {
                let frame = if reverse {
                    frames.checked_sub(i.checked_add(1)?)?
                } else {
                    i
                };
                u32::try_from(frame).ok()
            };
            let boundary = if reverse { frames.checked_sub(at)? } else { at };
            let beat = self.beat_at(Quarters::from_ratio(boundary.into(), 1)?)?;
            Some(Attack {
                beat,
                first: physical(at)?,
                last: physical(end.checked_sub(1)?)?,
                lag,
                guard,
            })
        };
        (0..periods.len()).map(part).collect()
    }

    /// Whether a correction names a real first sample in this direction.
    #[must_use]
    pub fn has_attack(&self, frame: u32, reverse: bool) -> bool {
        let Some(guide) = self.guide.as_ref() else {
            return false;
        };
        let key = |n: u32| if reverse { !n } else { n };
        guide.attacks[usize::from(reverse)]
            .binary_search_by_key(&key(frame), |a| key(a.first))
            .is_ok()
    }

    /// The tuning and length used to prepare this guide.
    #[must_use]
    pub fn pitch(&self) -> Option<(i16, u64)> {
        self.guide.as_ref().map(|g| (g.cents, g.frames))
    }

    /// The attack at this recording beat and the next boundary.
    /// At equal times the new attack counts. A rounding just outside
    /// the recording can still ask for the nearest interval.
    #[must_use]
    pub fn attack(&self, beat: Quarters, reverse: bool) -> Option<(Attack, Option<Quarters>)> {
        let list = &self.guide.as_ref()?.attacks[usize::from(reverse)];
        let through = list.partition_point(|a| {
            if reverse {
                a.beat >= beat
            } else {
                a.beat <= beat
            }
        });
        let index = through.saturating_sub(1);
        Some((
            *list.get(index)?,
            list.get(index.checked_add(1)?).map(|a| a.beat),
        ))
    }
}
