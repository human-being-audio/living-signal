//! Write the parts of one pass that were taken over by hand.
//! The same cuts serve the live planner, one take and the whole performance.

use super::{OutOfRange, Quarters, Step, arrival, finish, from_there, hold};

/// An empty value gives the control back to the song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Change {
    pub at: Quarters,
    pub value: Option<f64>,
}

/// A release a fraction before the block can round up to its
/// first frame. Keep the hand it lifted only until it is heard.
pub(super) fn nearby(
    actions: &[Change],
    from: Quarters,
    until: Quarters,
    played: impl Fn(Quarters) -> bool,
) -> &[Change] {
    let past = actions.partition_point(|c| c.at < from);
    let prior = past.saturating_sub(1);
    let first = match actions[..past].last() {
        Some(c) if c.value.is_none() && played(c.at) => past,
        Some(c) if c.value.is_none() => prior.saturating_sub(1),
        _ => prior,
    };
    let last = actions
        .partition_point(|c| c.at <= until)
        .saturating_add(1)
        .min(actions.len());
    &actions[first..last]
}

/// A block wholly in one hold can leave the lane alone, including
/// where it would have gone back to the beginning of the loop.
pub(super) fn held(around: &[Change], from: Quarters) -> Option<Vec<Step>> {
    if around.first()?.at > from {
        return None;
    }
    around
        .iter()
        .map(|c| Some(Step::new(c.at, c.value?)))
        .collect()
}

/// An interval of the performance. Only an actual hold can cross
/// a pass boundary. The release of an earlier hand has no effect.
pub(super) struct Hands<'a> {
    changes: &'a [Change],
    begins: Quarters,
    until: Quarters,
}

impl<'a> Hands<'a> {
    pub(super) fn within(actions: &'a [Change], begins: Quarters, until: Quarters) -> Self {
        let end = actions.partition_point(|c| c.at < until);
        let stopped = &actions[..end];
        let first = stopped.partition_point(|c| c.at <= begins);
        let first = if first > 0 && stopped[first.saturating_sub(1)].value.is_some() {
            first.saturating_sub(1)
        } else {
            first
        };
        Self {
            changes: &stopped[first..],
            begins,
            until,
        }
    }

    /// The part of the timeline that remains in a straight song or a single
    /// loop pass. What comes after the take is still there.
    pub(super) fn on(
        &self,
        lane: &[Step],
        starts: Option<f64>,
        repeated: Quarters,
    ) -> Result<Vec<Step>, OutOfRange> {
        if self.changes.is_empty() {
            return Ok(lane.to_vec());
        }
        let mut out = Vec::with_capacity(lane.len());
        let edit = Edit {
            lane,
            starts,
            repeated,
            piece: Piece::Take,
        };
        edit.write(&mut out, self)?;
        Ok(out)
    }

    /// The player already has this pass in performance time, its
    /// synthetic start (if any) and the far end of its last slope.
    pub(super) fn apply(
        &self,
        out: &mut Vec<Step>,
        first: usize,
        starts: Option<f64>,
        live: bool,
    ) -> Result<(), OutOfRange> {
        if self.changes.is_empty() {
            return Ok(());
        }
        let lane = out.split_off(first);
        let piece = if live { Piece::Block } else { Piece::Unrolled };
        let edit = Edit {
            lane: &lane,
            starts,
            repeated: Quarters::ZERO,
            piece,
        };
        edit.write(out, self)
    }
}

#[derive(PartialEq, Eq)]
enum Piece {
    Block,
    Unrolled,
    Take,
}

struct Edit<'a> {
    lane: &'a [Step],
    starts: Option<f64>,
    repeated: Quarters,
    piece: Piece,
}

impl Edit<'_> {
    /// A block cannot tell what the device heard before it. It keeps
    /// the hold even if that is also where the control normally rests.
    fn say(&self, out: &mut Vec<Step>, step: Step) {
        if self.piece == Piece::Block {
            out.push(step);
        } else {
            hold(out, self.starts, step);
        }
    }

    /// Return on the beat of a jump keeps all the sides in order.
    fn back(&self, out: &mut Vec<Step>, at: Quarters) -> Result<usize, OutOfRange> {
        let pos = self.lane.partition_point(|step| step.at < at);
        if self.lane.get(pos).is_none_or(|step| step.at != at)
            && let Some(back) =
                from_there(self.lane, at)?.or_else(|| self.starts.map(|v| Step::new(at, v)))
        {
            self.say(out, back);
        }
        Ok(pos)
    }

    fn write(&self, out: &mut Vec<Step>, hands: &Hands<'_>) -> Result<(), OutOfRange> {
        let mut pos = 0;
        let mut down = false;
        for change in hands.changes {
            let at = change.at.max(hands.begins).minus(self.repeated)?;
            if let Some(value) = change.value {
                if !down {
                    let before = self.lane.partition_point(|step| step.at < at);
                    out.extend_from_slice(&self.lane[pos..before]);
                    if out.last().is_some_and(|point| point.line)
                        && let Some(end) = arrival(self.lane, at)?
                    {
                        finish(out, at, end);
                    }
                }
                self.say(out, Step::new(at, value));
                down = true;
            } else if down {
                pos = self.back(out, at)?;
                down = false;
            }
        }
        if down {
            if self.piece != Piece::Take {
                return Ok(());
            }
            pos = self.back(out, hands.until.minus(self.repeated)?)?;
        }
        out.extend_from_slice(&self.lane[pos..]);
        Ok(())
    }
}
