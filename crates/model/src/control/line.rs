//! Interpolating between two rounded cuts can move a switch across its threshold.
//! A surviving piece still reads the line the musician drew.

use std::sync::Arc;
use timing::{OutOfRange, Quarters};

use super::Step;

/// The original values of a line, its whole length and where this piece begins.
/// Distances are relative so moving the whole piece keeps the same shape.
#[derive(Clone, Copy, Debug)]
pub struct SourceLine {
    pub offset: Quarters,
    pub length: Quarters,
    pub from: f64,
    pub to: f64,
}

impl PartialEq for SourceLine {
    fn eq(&self, other: &Self) -> bool {
        self.offset == other.offset
            && self.length == other.length
            && self.from.to_bits() == other.from.to_bits()
            && self.to.to_bits() == other.to.to_bits()
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the share is used with double precision values"
)]
fn number(beats: Quarters) -> f64 {
    let (top, bottom) = beats.ratio();
    top as f64 / bottom as f64
}

impl SourceLine {
    fn value(self, elapsed: Quarters) -> Result<f64, OutOfRange> {
        if self.from.to_bits() == self.to.to_bits() {
            return Ok(self.from);
        }
        let distance = if self.offset == Quarters::ZERO {
            elapsed
        } else {
            self.offset.plus(elapsed)?
        };
        if distance == Quarters::ZERO {
            return Ok(self.from);
        }
        if distance == self.length {
            return Ok(self.to);
        }
        let share = number(distance) / number(self.length);
        // Each part is smaller than its end, so this fits however far apart they are.
        Ok(self.from.mul_add(1.0 - share, self.to * share))
    }

    /// Check both ends before using an original that came with a file or survived an edit.
    #[must_use]
    pub fn fits(self, start: &Step, end: &Step) -> bool {
        let Ok(span) = end.at.minus(start.at) else {
            return false;
        };
        start.line
            && self.offset >= Quarters::ZERO
            && span > Quarters::ZERO
            && self.offset.plus(span).is_ok_and(|at| at <= self.length)
            && self.from.is_finite()
            && self.to.is_finite()
            && self.value(Quarters::ZERO).map(f64::to_bits) == Ok(start.value.to_bits())
            && self.value(span).map(f64::to_bits) == Ok(end.value.to_bits())
    }
}

impl Step {
    /// The whole line to the next point, even if this is already a piece of it.
    ///
    /// # Errors
    /// Its length is not a positive number of beats that fits.
    pub fn original(&self, next: &Self) -> Result<SourceLine, OutOfRange> {
        if let Some(line) = &self.source_line {
            return Ok(**line);
        }
        if !self.line || self.at >= next.at {
            return Err(OutOfRange);
        }
        Ok(SourceLine {
            offset: Quarters::ZERO,
            length: next.at.minus(self.at)?,
            from: self.value,
            to: next.value,
        })
    }

    /// Follow the same line from this beat on.
    ///
    /// # Errors
    /// The beat is outside the line or the offset does not fit.
    pub fn resume(&self, next: &Self, at: Quarters) -> Result<Self, OutOfRange> {
        if at < self.at || at >= next.at || !self.line {
            return Err(OutOfRange);
        }
        if self.at == at {
            return Ok(self.clone());
        }
        let mut line = self.original(next)?;
        line.offset = line.offset.plus(at.minus(self.at)?)?;
        Ok(Self {
            at,
            value: line.value(Quarters::ZERO)?,
            line: true,
            source_line: Some(Arc::new(line)),
        })
    }
}

pub(super) fn between(from: &Step, to: &Step, at: Quarters) -> Result<f64, OutOfRange> {
    if from.value.to_bits() == to.value.to_bits() && from.source_line.is_none() {
        return Ok(from.value);
    }
    from.original(to)?.value(at.minus(from.at)?)
}
