//! The natural clock runs from the latest attack. Only an attack
//! boundary starts it again, including on either side of a join.

use crate::Follow;
use timing::{Attack, Grain, Occurrence, OutOfRange, Path, Quarters, Route};

/// A captured return can leave the same attack a different number
/// of frames in the past, even on a reading without an envelope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Phase {
    /// The first physical sample of the attack.
    pub frame: u32,
    /// How many quarters earlier the natural clock begins.
    pub shift: Quarters,
}

pub(crate) struct Interval {
    pub attack: Attack,
    pub start: Quarters,
    pub origin: Quarters,
    next: Option<Quarters>,
}

impl Follow {
    pub(crate) fn interval(
        &self,
        zero: Quarters,
        reverse: bool,
        at: Quarters,
    ) -> Result<Interval, OutOfRange> {
        let beat = if reverse {
            zero.minus(at)?
        } else {
            at.minus(zero)?
        };
        let (attack, next) = self.map.attack(beat, reverse).ok_or(OutOfRange)?;
        let when = |beat| {
            if reverse {
                zero.minus(beat)
            } else {
                zero.plus(beat)
            }
        };
        let start = when(attack.beat)?;
        let origin = match self.phase {
            Some(phase) if phase.frame == attack.first => start.minus(phase.shift)?,
            _ => start,
        };
        Ok(Interval {
            attack,
            start,
            origin,
            next: next.map(when).transpose()?,
        })
    }
}

impl super::Clock {
    pub(super) fn grain(
        &self,
        route: &Route,
        at: Occurrence,
        path: &mut Path,
        follow: &Follow,
        reverse: bool,
    ) -> Result<Option<Grain>, OutOfRange> {
        let Some((cents, _)) = follow.map.pitch() else {
            return Ok(None);
        };
        let Some(motion) = path.motion else {
            return Ok(None);
        };
        let output = route.tempo().sample_rate();
        let Some(step) = Grain::step(follow.map.rate(), output, cents, reverse) else {
            path.motion = None;
            return Ok(None);
        };
        let part = follow.interval(self.zero, reverse, route.quarters_at(at)?)?;
        if let Some(next) = part.next {
            path.end = path.end.min(route.frame_at(next)?);
            if path.end <= at {
                return Err(OutOfRange);
            }
        }
        let start = route.began(part.origin, self.since)?;
        let age = path
            .first
            .get()
            .checked_sub(start.get())
            .ok_or(OutOfRange)?;
        let Attack {
            first,
            last,
            lag,
            guard,
            ..
        } = part.attack;
        let grain = Grain {
            first,
            last,
            lag,
            guard,
            step,
            age,
        };
        Ok((!grain.aligned(motion)).then_some(grain))
    }
}
