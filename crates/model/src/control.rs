mod line;
mod overdub;

use overdub::{Change, Hands};

pub use line::SourceLine;
use line::between;
use std::{error::Error, fmt, sync::Arc};

use timing::{Occurrence, OutOfRange, Pass, Quarters};

use crate::{Performance, Song};

/// How often a line is followed, in frames of the song. It counts from the song's
/// own first frame, so the way blocks fall can never be heard.
pub const GRID: i64 = 64;

/// A control takes this value, and keeps it until the next step or goes in a
/// straight line to that.
///
/// Several can be on one beat. The first is what a line before them goes to, and
/// the last holds from there.
#[derive(Clone, Debug)]
pub struct Step {
    pub at: Quarters,
    pub value: f64,
    pub line: bool,
    /// The line before a cut, kept to avoid rounding its endpoints twice.
    pub source_line: Option<Arc<SourceLine>>,
}

/// Switching thresholds and the sign of zero both survive a take.
impl PartialEq for Step {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at
            && self.line == other.line
            && self.value.to_bits() == other.value.to_bits()
            && self.source_line == other.source_line
    }
}

impl Step {
    /// A step that keeps its value.
    #[must_use]
    pub const fn new(at: Quarters, value: f64) -> Self {
        let line = false;
        Self {
            at,
            value,
            line,
            source_line: None,
        }
    }

    /// One that goes in a line to the next.
    #[must_use]
    pub const fn line(at: Quarters, value: f64) -> Self {
        let line = true;
        Self {
            at,
            value,
            line,
            source_line: None,
        }
    }
}

/// Why a control was not turned. It stays as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnError {
    NoSuchControl,
    NotANumber,
    /// That moment has already been played.
    TooLate,
    OutOfRange,
}

impl fmt::Display for TurnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchControl => f.write_str("there is no such control"),
            Self::NotANumber => f.write_str("a control needs a finite value"),
            Self::TooLate => f.write_str("that moment has already been played"),
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl Error for TurnError {}

/// One control as it is being performed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hand {
    /// Turned by hand, in the order they are played.
    turns: Vec<Change>,
    played_to: Occurrence,
    /// The last value handed over, or where the device starts. `None` if only the
    /// device knows.
    value: Option<f64>,
    starts: Option<f64>,
    /// Nothing has been handed over since it was picked up part way.
    fresh: bool,
    /// The device may not have the last value.
    unsure: bool,
}

impl Hand {
    pub(crate) const fn new(starts: Option<f64>) -> Self {
        Self {
            turns: vec![],
            played_to: Occurrence::new(0),
            value: starts,
            starts,
            fresh: false,
            unsure: false,
        }
    }

    /// One that comes in while others have been played this far.
    pub(crate) const fn joining(starts: Option<f64>, from: Occurrence) -> Self {
        let mut hand = Self::new(starts);
        hand.pick_up(from);
        hand
    }

    /// Go on in another song from where this one has been played to. The last of
    /// it may never have reached the device.
    pub(crate) const fn go_on_from(&mut self, other: &Self) {
        self.played_to = other.played_to;
        self.value = other.value;
        self.fresh = true;
        self.unsure = true;
    }

    pub(crate) const fn pick_up(&mut self, from: Occurrence) {
        self.played_to = from;
        self.value = self.starts;
        self.fresh = true;
        self.unsure = false;
    }

    /// Go on after it was taken away. It can have been further than the others by then.
    pub(crate) fn come_back(&mut self, from: Occurrence) {
        self.pick_up(from.max(self.played_to));
    }

    /// Set it to where it belongs, even if that was decided earlier.
    pub(crate) fn follows(&mut self, starts: Option<f64>, lane_changed: bool) {
        if self.starts.map(f64::to_bits) != starts.map(f64::to_bits) || lane_changed {
            self.starts = starts;
            self.fresh = true;
        }
    }
}

/// The step that a lane is on at a beat, and the next one if a line goes there.
fn on(steps: &[Step], at: Quarters) -> Option<(&Step, Option<&Step>)> {
    let begun = steps.partition_point(|step| step.at <= at);
    let last = steps.get(begun.checked_sub(1)?)?;
    Some((last, steps.get(begun).filter(|_| last.line)))
}

/// A step that goes on as the lane does at a beat. `None` before the first.
fn from_there(steps: &[Step], at: Quarters) -> Result<Option<Step>, OutOfRange> {
    let Some((last, next)) = on(steps, at) else {
        return Ok(None);
    };
    let Some(next) = next else {
        return Ok(Some(Step::new(at, last.value)));
    };
    last.resume(next, at).map(Some)
}

struct Arrival {
    value: f64,
    source: Option<Arc<SourceLine>>,
}

/// The first point of a jump ends an incoming line. At an interior
/// cut also keep where the original line came from.
fn arrival(lane: &[Step], at: Quarters) -> Result<Option<Arrival>, OutOfRange> {
    let first = lane.partition_point(|step| step.at < at);
    if let Some(step) = lane.get(first).filter(|step| step.at == at) {
        return Ok(Some(Arrival {
            value: step.value,
            source: None,
        }));
    }
    let Some((last, next)) = on(lane, at) else {
        return Ok(None);
    };
    let Some(next) = next else {
        return Ok(Some(Arrival {
            value: last.value,
            source: None,
        }));
    };
    let value = between(last, next, at)?;
    let source = Some(Arc::new(last.original(next)?));
    Ok(Some(Arrival { value, source }))
}

/// Move a cut's original to the step the line starts on. A pass
/// may already have shortened the line at the other end.
fn finish(steps: &mut Vec<Step>, at: Quarters, end: Arrival) {
    if let Some(start) = steps.last_mut()
        && start.source_line.is_none()
    {
        start.source_line = end.source;
    }
    steps.push(Step::new(at, end.value));
}

/// Only simplify new holds. An existing point can own data we do not know.
fn hold(steps: &mut Vec<Step>, starts: Option<f64>, step: Step) {
    let previous = steps.last().map(|last| last.value).or(starts);
    if step.line || previous.is_none_or(|old| old.to_bits() != step.value.to_bits()) {
        steps.push(step);
    }
}

/// End a played line before a hand takes over or a long capture ends.
fn cut(steps: &mut Vec<Step>, at: Quarters) -> Result<(), OutOfRange> {
    let before = steps.partition_point(|step| step.at < at);
    let moving = steps[..before].last().is_some_and(|step| step.line);
    let ends = if moving { arrival(steps, at)? } else { None };
    steps.truncate(before);
    if let Some(end) = ends {
        finish(steps, at, end);
    }
    Ok(())
}

/// Where some steps have a control on a beat, if they are in time order. `None` before
/// the first.
#[must_use]
pub fn lane_at(steps: &[Step], at: Quarters) -> Option<f64> {
    let (last, next) = on(steps, at)?;
    match next {
        Some(next) => between(last, next, at).ok(),
        None => Some(last.value),
    }
}

impl Song {
    /// Where the lane of a control has it on a beat of the song. `None` if only the
    /// device knows.
    #[must_use]
    pub fn value_at(&self, control: usize, at: Quarters) -> Option<f64> {
        lane_at(self.control(control), at).or(self.starts(control))
    }
}

/// The last point before the block gives both the value on entry and
/// the winner when several points round up to its first frame. The
/// first beyond the block gives the arrival value of a line.
fn nearby(steps: &[Step], from: Quarters, until: Quarters) -> std::ops::Range<usize> {
    let left = steps.partition_point(|step| step.at < from);
    let right = steps.partition_point(|step| step.at <= until);
    left.saturating_sub(1)..right.saturating_add(1).min(steps.len())
}

/// Measure both edges in this pass. The last point before a block
/// and the first point after it determine its slope.
fn in_pass(
    steps: &[Step],
    pass: &Pass,
    from: Option<Quarters>,
    until: Quarters,
) -> std::ops::Range<usize> {
    let local = |at: Quarters| pass.to.map_or(at, |to| to.min(at)).minus(pass.repeated);
    if let Some(from) = from
        && let (Ok(first), Ok(last)) = (local(from), local(until))
    {
        return nearby(steps, first, last);
    }
    // Capture needs the entire pass. Also keep it if narrowing the search
    // would need a finer unit than can be stored. No beat is rounded.
    0..steps.len()
}

impl Performance {
    /// Turn a control by hand from an exact beat until release or Stop.
    ///
    /// # Errors
    /// The control cannot follow. It stays as it was.
    pub fn turn(
        &mut self,
        song: &Song,
        control: usize,
        value: f64,
        at: Quarters,
    ) -> Result<(), TurnError> {
        self.change(song, control, Some(value), at)
    }

    /// Give a control back to its lane, on this beat. Also cancels
    /// a turn waiting for this beat or a later one.
    ///
    /// # Errors
    /// The control is missing or the beat is unplayable or already played.
    pub fn release(&mut self, song: &Song, control: usize, at: Quarters) -> Result<(), TurnError> {
        self.change(song, control, None, at)
    }

    fn change(
        &mut self,
        song: &Song,
        control: usize,
        value: Option<f64>,
        at: Quarters,
    ) -> Result<(), TurnError> {
        let frame = self.route().frame_at(at);
        let hand = self.hands.get_mut(control);
        let hand = hand.filter(|_| control < song.control_count());
        let hand = hand.ok_or(TurnError::NoSuchControl)?;
        if value.is_some_and(|v| !v.is_finite()) {
            return Err(TurnError::NotANumber);
        }
        let frame = frame.map_err(|OutOfRange| TurnError::OutOfRange)?;
        if frame < hand.played_to {
            return Err(TurnError::TooLate);
        }
        let keep = hand.turns.partition_point(|turn| turn.at < at);
        hand.turns.truncate(keep);
        if value.is_some() || hand.turns.last().is_some_and(|c| c.value.is_some()) {
            hand.turns.push(Change { at, value });
        }
        Ok(())
    }

    /// A processor has already played this value. Keep its exact
    /// input frame for Capture, even when the schedule runs ahead.
    /// No retroactive request is sent. A turn waiting beyond this
    /// one still wins on its frame, returned here if there is one.
    /// Only the same editor's pending automatic lift can be cancelled.
    ///
    /// # Errors
    /// The lane is missing, the value is not finite or the frame
    /// cannot be represented in the performance.
    pub fn observed(
        &mut self,
        control: usize,
        frame: Occurrence,
        value: f64,
        lift: Option<Quarters>,
    ) -> Result<Option<Occurrence>, TurnError> {
        if !value.is_finite() {
            return Err(TurnError::NotANumber);
        }
        let out = |OutOfRange| TurnError::OutOfRange;
        let at = self.route().quarters_at(frame).map_err(out)?;
        let hand = self.hands.get(control).ok_or(TurnError::NoSuchControl)?;
        let i = hand.turns.partition_point(|change| change.at < at);
        let after = hand.turns.partition_point(|change| change.at <= at);
        let pending = hand
            .turns
            .get(after)
            .filter(|change| change.value.is_none() && Some(change.at) == lift);
        let skip = usize::from(pending.is_some());
        let next = hand
            .turns
            .get(after.saturating_add(skip))
            .map(|change| self.route().frame_at(change.at));
        let next = next.transpose().map_err(out)?;
        let hand = &mut self.hands[control];
        if skip == 1 {
            hand.turns.remove(after);
        }
        let change = Change {
            at,
            value: Some(value),
        };
        if i < after {
            hand.turns[i] = change;
        } else {
            hand.turns.insert(i, change);
        }
        if next.is_none_or(|next| next >= hand.played_to) && frame < hand.played_to {
            hand.value = Some(value);
            // Update the two engines' own setting caches once. The
            // device itself already has this value.
            hand.fresh = true;
            hand.unsure = true;
        }
        Ok(next)
    }

    /// The first frame of a control that can still be changed.
    #[must_use]
    pub fn control_played_to(&self, control: usize) -> Occurrence {
        self.hands[control].played_to
    }

    /// What a hand has asked for, including a turn yet to sound.
    #[must_use]
    pub fn held_control(&self, control: usize) -> Option<f64> {
        self.hands.get(control)?.turns.last()?.value
    }

    /// The last value of a control to be played. `None` if there was none yet and
    /// only the device knows where it is.
    #[must_use]
    pub fn sent(&self, control: usize) -> Option<f64> {
        self.hands.get(control)?.value
    }

    /// Every change of a control from where this left off up to `end`. They can
    /// no longer be changed afterwards.
    ///
    /// # Errors
    /// A position does not fit. Nothing counts as played.
    pub fn play_control(
        &mut self,
        song: &Song,
        control: usize,
        end: Occurrence,
    ) -> Result<Vec<(Occurrence, f64)>, OutOfRange> {
        let hand = &self.hands[control];
        let frames = hand.played_to..end;
        if frames.is_empty() {
            return Ok(vec![]);
        }
        let beat = |frame| self.route().quarters_at(frame);
        let (mut from, until) = (beat(frames.start)?, beat(frames.end)?);
        let mut changes: Vec<(Occurrence, f64)> = vec![];
        // Of several on one frame, only the last can be heard.
        let mut say = |frame: Occurrence, value: f64| {
            while changes.last().is_some_and(|&(before, _)| before >= frame) {
                changes.pop();
            }
            changes.push((frame, value));
        };
        // A line can reach the end of a pass. Its last point gives the
        // slope but only the next pass may send a value on that frame.
        let mut start = frames.start;
        while start < end {
            let (steps, to) = self.steps(song, control, Some(from), until)?;
            let stop = to.map_or(Ok(end), |to| self.route().frame_at(to))?;
            let pickup = (hand.fresh && start == frames.start).then_some(from);
            self.play_in_pass(&steps, start..stop, pickup, until, &mut say)?;
            let Some(to) = to else { break };
            (start, from) = (stop, to);
        }
        let mut value = hand.value;
        // What was never sure to arrive is said once more.
        // A resting value belongs to the song, even when a plugin
        // starts with some other value in its saved state.
        let entering = hand.fresh || frames.start.get() == 0;
        let mut unsure = hand.unsure || (entering && song.sets_base(control));
        changes.retain(|&(_, new)| {
            let same = value.is_some_and(|value| value.to_bits() == new.to_bits());
            let differs = std::mem::take(&mut unsure) || !same;
            value = Some(new);
            differs
        });
        let hand = &mut self.hands[control];
        hand.value = value;
        (hand.fresh, hand.unsure) = (false, unsure);
        hand.played_to = hand.played_to.max(end);
        Ok(changes)
    }

    fn play_in_pass(
        &self,
        steps: &[Step],
        frames: std::ops::Range<Occurrence>,
        pickup: Option<Quarters>,
        until: Quarters,
        mut say: impl FnMut(Occurrence, f64),
    ) -> Result<(), OutOfRange> {
        if let Some(from) = pickup
            && let Some(step) = from_there(steps, from)?
        {
            // Whatever was set before it was picked up is set there.
            say(frames.start, step.value);
        }
        let next = steps.iter().skip(1).map(Some).chain([None]);
        for (step, next) in steps.iter().zip(next) {
            // A point beyond the block sets the slope of the line into it.
            // Its frame may be far outside the range that we can play.
            if step.at > until {
                break;
            }
            let begins = self.route().frame_at(step.at)?;
            if frames.contains(&begins) {
                say(begins, step.value);
            }
            let Some(next) = next.filter(|_| step.line) else {
                continue;
            };
            let ends = if next.at > until {
                frames.end
            } else {
                self.route().frame_at(next.at)?.min(frames.end)
            };
            // The first of the grid that is in both.
            let first = begins.get().max(frames.start.get().saturating_sub(1));
            let grid = first.div_euclid(GRID).checked_add(1).ok_or(OutOfRange)?;
            let mut at = grid.checked_mul(GRID).ok_or(OutOfRange)?;
            while at < ends.get() {
                let frame = Occurrence::new(at);
                say(
                    frame,
                    between(step, next, self.route().quarters_at(frame)?)?,
                );
                at = at.checked_add(GRID).ok_or(OutOfRange)?;
            }
        }
        Ok(())
    }

    /// A control's lane with what was played written into it, up to `until`.
    pub(crate) fn written_control(
        &self,
        song: &Song,
        control: usize,
        until: Quarters,
        looping: bool,
    ) -> Result<Vec<Step>, OutOfRange> {
        if !looping {
            return Hands::within(&self.hands[control].turns, Quarters::ZERO, until).on(
                song.control(control),
                song.starts(control),
                Quarters::ZERO,
            );
        }
        let (mut played, _) = self.steps(song, control, None, until)?;
        cut(&mut played, until)?;
        Ok(played)
    }

    /// The same for one pass of the loop, by its place in the song.
    pub(crate) fn control_take(
        &self,
        song: &Song,
        control: usize,
        pass: &Pass,
        until: Quarters,
    ) -> Result<Vec<Step>, OutOfRange> {
        Hands::within(
            &self.hands[control].turns,
            pass.from.unwrap_or(Quarters::ZERO),
            until,
        )
        .on(song.control(control), song.starts(control), pass.repeated)
    }

    /// An unrolled lane needs a real hold after a line. When the next
    /// pass starts with no value, keep the last change that was heard,
    /// on the song grid or at the beginning of the line itself.
    fn keep_last(&self, steps: &mut Vec<Step>, at: Quarters) -> Result<(), OutOfRange> {
        let limit = self.route().frame_at(at)?;
        // A point just before the end can also round onto the next pass.
        // Keep it as the slope's target, never as a value we heard.
        let mut before = steps.as_slice();
        while let Some((last, earlier)) = before.split_last()
            && self.route().frame_at(last.at)? == limit
        {
            before = earlier;
        }
        let Some(end) = steps.get(before.len()) else {
            return Ok(());
        };
        let Some(last) = before.last() else {
            // No value was ever sent, so there is nothing to hold.
            steps.clear();
            return Ok(());
        };
        let frame = limit.get().checked_sub(1).ok_or(OutOfRange)?;
        let grid = frame.div_euclid(GRID).checked_mul(GRID).ok_or(OutOfRange)?;
        let tick = Occurrence::new(grid);
        let value = if last.line && tick > self.route().frame_at(last.at)? {
            between(last, end, self.route().quarters_at(tick)?)?
        } else {
            last.value
        };
        hold(steps, None, Step::new(at, value));
        Ok(())
    }

    /// Everything up to the next pass, and where that pass starts.
    /// With no starting beat, write the whole performance. The device already
    /// knows its initial value, so only resets need synthetic points then.
    fn steps(
        &self,
        song: &Song,
        control: usize,
        from: Option<Quarters>,
        until: Quarters,
    ) -> Result<(Vec<Step>, Option<Quarters>), OutOfRange> {
        let lane = song.control(control);
        let hand = &self.hands[control];
        let mut turns = hand.turns.as_slice();
        if let Some(from) = from
            && !turns.is_empty()
        {
            let played = |at| self.route().frame_at(at).is_ok_and(|f| f < hand.played_to);
            turns = overdub::nearby(turns, from, until, played);
            if let Some(held) = overdub::held(turns, from) {
                return Ok((held, None));
            }
        }
        let mut steps: Vec<Step> = vec![];
        let first = self.route().pass_at(from.unwrap_or(Quarters::ZERO))?;
        let mut following = None;
        for number in first.. {
            let pass = self.route().pass(number)?;
            let Pass { to, repeated, .. } = pass;
            let begins = pass.from.unwrap_or(Quarters::ZERO);
            let start = begins.minus(repeated)?;
            let here = &lane[lane.partition_point(|step| step.at < start)..];
            let keep = in_pass(here, &pass, from, until);
            let mut first_new = steps.len();
            let mut starts = song.starts(control);
            if keep.start == 0 && here.first().is_none_or(|step| step.at != start) {
                let initial = song.starts(control);
                let reset =
                    from_there(lane, start)?.or_else(|| initial.map(|v| Step::new(start, v)));
                if let Some(reset) = reset {
                    starts = Some(reset.value);
                    let point = Step {
                        at: begins,
                        ..reset
                    };
                    if from.is_none() {
                        hold(&mut steps, initial, point);
                    } else {
                        steps.push(point);
                    }
                } else if from.is_none() && !steps.is_empty() {
                    self.keep_last(&mut steps, begins)?;
                    first_new = steps.len();
                }
            }
            for step in &here[keep] {
                let at = step.at.plus(repeated)?;
                if to.is_some_and(|to| at >= to) {
                    break;
                }
                steps.push(Step { at, ..step.clone() });
            }
            if let Some(to) = to
                && steps.last().is_some_and(|last| last.line)
                && let Some(end) = arrival(lane, to.minus(repeated)?)?
            {
                finish(&mut steps, to, end);
            }
            let end = to.map_or(until, |to| to.min(until));
            Hands::within(turns, begins, end).apply(
                &mut steps,
                first_new,
                starts,
                from.is_some(),
            )?;
            if from.is_some() {
                following = to.filter(|&to| to < until);
                break;
            }
            if to.is_none_or(|to| to > until) {
                break;
            }
        }
        Ok((steps, following))
    }
}

#[cfg(test)]
mod tests;
