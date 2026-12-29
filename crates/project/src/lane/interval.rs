//! Write selected pieces of a control lane, always reading the original.

use std::ops::Range;

use timing::Quarters;

use crate::{Step, edit::expansion::Expansion};

const RANGE: &str = "The automation points are too precise to move";
const LIMIT: &str = "Select fewer clips or automation points";
const UNKNOWN: &str = "Only the plugin knows the value before its first automation point";

/// Replace [from, to). A shift reads the original at beat minus shift.
/// Without a shift the interval holds the value just before the cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Replacement {
    pub from: Quarters,
    pub to: Quarters,
    pub shift: Option<Quarters>,
}

/// A real point keeps the index of its original, even in a copy. A newly
/// interpolated endpoint never inherits another point's extra fields.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Point {
    pub step: Step,
    pub source: Option<usize>,
    pub copied: bool,
}

/// Destinations take precedence over cuts. No earlier paste can change
/// what a later one reads. Only the plugin knows its initial setting.
#[cfg(test)]
fn splice(
    steps: &[Step],
    initial: Option<f64>,
    replacements: &[Replacement],
) -> Result<Vec<Point>, &'static str> {
    splice_from(
        steps,
        steps,
        initial,
        replacements,
        &mut Expansion::default(),
    )
}

/// A paste can still see the old points after Cut has removed them.
pub(crate) fn splice_from(
    steps: &[Step],
    copied: &[Step],
    initial: Option<f64>,
    replacements: &[Replacement],
    work: &mut Expansion,
) -> Result<Vec<Point>, &'static str> {
    work.spend(replacements.len()).map_err(|_| LIMIT)?;
    let valid = |points: &[Step]| {
        points.is_sorted_by_key(|step| step.at)
            && points
                .iter()
                .all(|s| s.at >= Quarters::ZERO && s.value.is_finite())
    };
    if !valid(steps) || !valid(copied) || initial.is_some_and(|v| !v.is_finite()) {
        return Err("Check the order and values of the automation points");
    }
    let mut lane = Lane {
        steps,
        initial,
        work,
        copied: false,
        out: Vec::with_capacity(steps.len()),
    };
    let mut at = Quarters::ZERO;
    for (span, read) in changes(replacements, std::ptr::eq(steps, copied))? {
        if at < span.start {
            lane.copy(at, Some(span.start), Quarters::ZERO)?;
        }
        match read {
            Read::Shift(delta) => {
                lane.steps = copied;
                lane.copied = true;
                lane.copy(span.start, Some(span.end), delta)?;
                lane.steps = steps;
                lane.copied = false;
            }
            Read::Hold(before) => {
                let point = lane
                    .left(before)?
                    .map(|step| Step::new(span.start, step.value));
                lane.resume(point)?;
            }
        }
        at = span.end;
    }
    lane.copy(at, None, Quarters::ZERO)?;
    Ok(lane.out)
}

/// Adjacent pieces of the same edit have no boundary to write.
fn joined(mut spans: Vec<Replacement>) -> Result<Vec<Replacement>, &'static str> {
    spans.sort_unstable_by_key(|part| part.from);
    let mut result = Vec::<Replacement>::new();
    for part in spans {
        if part.from < Quarters::ZERO || part.from >= part.to {
            return Err("Select clips that start and end within the song");
        }
        if let Some(last) = result.last_mut() {
            if part.from <= last.to && part.shift == last.shift {
                last.to = last.to.max(part.to);
                continue;
            }
            if part.from < last.to {
                return Err("Two clips would write different automation over the same beats");
            }
        }
        result.push(part);
    }
    Ok(result)
}

enum Read {
    Shift(Quarters),
    Hold(Quarters),
}

/// Subtract the destinations from the cuts. Each list is disjoint, so
/// across all cuts the number of intersections is linear in their counts.
fn changes(
    edits: &[Replacement],
    same: bool,
) -> Result<Vec<(Range<Quarters>, Read)>, &'static str> {
    let (cuts, copies) = edits.iter().copied().partition(|edit| edit.shift.is_none());
    let copies = joined(copies)?;
    let mut pieces = Vec::new();
    for cut in joined(cuts)? {
        let first = copies.partition_point(|dest| dest.to <= cut.from);
        let mut at = cut.from;
        for dest in copies[first..].iter().take_while(|dest| dest.from < cut.to) {
            if at < dest.from {
                pieces.push((at..dest.from, Read::Hold(cut.from)));
            }
            at = dest.to;
        }
        if at < cut.to {
            pieces.push((at..cut.to, Read::Hold(cut.from)));
        }
    }
    for dest in copies {
        if let Some(delta) = dest.shift.filter(|&shift| !same || shift != Quarters::ZERO) {
            pieces.push((dest.from..dest.to, Read::Shift(delta)));
        }
    }
    pieces.sort_unstable_by_key(|(span, _)| span.start);
    Ok(pieces)
}

struct Lane<'a, 'b> {
    steps: &'a [Step],
    initial: Option<f64>,
    work: &'b mut Expansion,
    copied: bool,
    out: Vec<Point>,
}

impl Lane<'_, '_> {
    /// A hold reaches the cut unchanged. A line goes to the first of
    /// several points on the cut, even when the last begins another line.
    fn left(&self, at: Quarters) -> Result<Option<Step>, &'static str> {
        let end = self.steps.partition_point(|step| step.at < at);
        let Some(before) = self.steps[..end].last() else {
            return Ok(self.initial.map(|v| Step::new(at, v)));
        };
        let Some(next) = self.steps.get(end).filter(|_| before.line) else {
            return Ok(Some(Step::new(at, before.value)));
        };
        if next.at == at {
            return Ok(Some(Step::new(at, next.value)));
        }
        let line = model::Step::from(before.clone());
        let step = line.resume(&next.clone().into(), at).map_err(|_| RANGE)?;
        if !step.value.is_finite() {
            return Err(RANGE);
        }
        Ok(Some(step.into()))
    }

    fn push(&mut self, step: Step, source: Option<usize>) {
        let point = Point {
            step,
            source,
            copied: self.copied && source.is_some(),
        };
        // A genuine point can also end the preceding ramp. Never collapse
        // two genuine points, even if everything known about them is equal.
        if let Some(last) = self.out.last_mut()
            && last.source.is_none()
            && last.step.at == point.step.at
            && last.step.value.to_bits() == point.step.value.to_bits()
        {
            *last = point;
            return;
        }
        self.out.push(point);
    }

    /// The lane can say nothing until its first point. Once it has spoken
    /// there is no instruction for going back to an unknown setting.
    fn resume(&mut self, next: Option<Step>) -> Result<(), &'static str> {
        let previous = self.out.last().map(|p| p.step.value).or(self.initial);
        let Some(step) = next else {
            return if previous.is_some() {
                Err(UNKNOWN)
            } else {
                Ok(())
            };
        };
        if step.line || previous.is_none_or(|v| v.to_bits() != step.value.to_bits()) {
            self.work.spend(1).map_err(|_| LIMIT)?;
            self.push(step, None);
        }
        Ok(())
    }

    /// Emit a piece and close its incoming line at the exclusive end.
    /// The next piece owns all real points at that beat.
    fn copy(
        &mut self,
        from: Quarters,
        to: Option<Quarters>,
        shift: Quarters,
    ) -> Result<(), &'static str> {
        let earlier = |beat: Quarters| beat.minus(shift).map_err(|_| RANGE);
        let begin = earlier(from)?;
        if begin < Quarters::ZERO {
            return Err("Automation cannot start before the song");
        }
        let end = to.map(earlier).transpose()?;
        let index = |at| self.steps.partition_point(|step| step.at < at);
        let first = index(begin);
        let last = end.map_or(self.steps.len(), index);
        if self.copied {
            self.work.spend(last - first).map_err(|_| LIMIT)?;
        }
        if self.steps.get(first).is_none_or(|step| step.at != begin) {
            let start = self.left(begin)?.map(|step| Step { at: from, ..step });
            self.resume(start)?;
        }
        for i in first..last {
            let mut step = self.steps[i].clone();
            step.at = step.at.plus(shift).map_err(|_| RANGE)?;
            self.push(step, Some(i));
        }
        if let Some((until, at)) = end.zip(to)
            && self.out.last().is_some_and(|p| p.step.line)
        {
            let arrival = self.left(until)?.ok_or(UNKNOWN)?;
            if arrival.line
                && let Some(point) = self.out.last_mut()
                && point.step.source_line.is_none()
            {
                // This cut is inside a line whose start was copied whole.
                // A cut at both ends already has its offset from left().
                let start = model::Step::from(self.steps[last - 1].clone());
                let line = start
                    .original(&self.steps[last].clone().into())
                    .map_err(|_| RANGE)?;
                point.step.source_line = Some(std::sync::Arc::new(line));
            }
            self.work.spend(1).map_err(|_| LIMIT)?;
            self.push(Step::new(at, arrival.value), None);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
