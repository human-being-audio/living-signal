//! A physical PCM interval, read at constant speed.
//!
//! Age zero starts at the first sample in listening order. Before that,
//! after the last fractional position and outside the interval are zeros.
//! A seek, crop or split changes age, never the convolution neighborhood.
//! Ordinary speed belongs to the existing converter and is refused here.

#[cfg(test)]
mod cases;
mod following;
mod kernel;
mod keyboard;
pub use following::Follower;
pub use keyboard::{Keyboard, Voice};
#[cfg(test)]
mod oracle;

use std::ops::Range;

use crate::{Frame, Patience, Sound};
use kernel::{Band, Bank};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refused {
    Rate,
    Speed,
    Unchanged,
    Cost,
    Pcm,
    Bounds,
    Budget,
    Weights,
}

/// The exact step is numerator / denominator original samples per output.
/// Only the anti-alias filter is shared across steps.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    input: u32,
    numerator: u64,
    denominator: u64,
    band: Option<Band>,
}

#[derive(Clone, Copy, Debug)]
struct Position {
    whole: u64,
    remainder: u64,
}

impl Plan {
    /// Validate one constant speed without allocating a table.
    ///
    /// # Errors
    /// The rates exceed the converter bounds, the speed falls outside
    /// 1/2 to 2, or this is an ordinary read at unchanged speed.
    pub fn new(input: u32, output: u32, speed: (u32, u32)) -> Result<Self, Refused> {
        if input == 0 || output == 0 {
            return Err(Refused::Rate);
        }
        let common = super::common(input, output);
        let (from, to) = (input / common, output / common);
        if (input != output && input < super::LOWEST)
            || from > super::PHASES * 4
            || to > super::PHASES
        {
            return Err(Refused::Rate);
        }
        let (p, q) = (u64::from(speed.0), u64::from(speed.1));
        if p == 0 || p > 2 * q || q > 2 * p {
            return Err(Refused::Speed);
        }
        if p == q {
            return Err(Refused::Unchanged);
        }
        // The rate pair above bounds each product to less than 2^46.
        let numerator = p * u64::from(from);
        let denominator = q * u64::from(to);
        let band = Band::for_step(numerator, denominator)?;
        Ok(Self {
            input,
            numerator,
            denominator,
            band,
        })
    }

    fn at(self, age: u64) -> Option<Position> {
        if let Some(t) = age.checked_mul(self.numerator) {
            return Some(Position {
                whole: t / self.denominator,
                remainder: t % self.denominator,
            });
        }
        let time = u128::from(age) * u128::from(self.numerator);
        let divisor = u128::from(self.denominator);
        Some(Position {
            whole: u64::try_from(time / divisor).ok()?,
            remainder: u64::try_from(time % divisor).ok()?,
        })
    }

    /// Original frames to keep on either side of an interpolated position.
    /// An exact one-to-one reading needs no filter.
    #[must_use]
    pub fn reach(self) -> usize {
        self.band.map_or(0, |band| band.reach() as usize)
    }

    /// How many frames play before silence, or none if it cannot fit.
    #[must_use]
    pub fn duration(self, frames: u64) -> Option<i64> {
        let distance = u128::from(frames) * u128::from(self.denominator);
        i64::try_from(distance.div_ceil(u128::from(self.numerator))).ok()
    }

    /// Pin the recording and prepare its coefficients before playback.
    ///
    /// # Errors
    /// The original recording is missing, out of bounds, lacks
    /// headroom or the filter cannot be prepared.
    pub fn prepare(
        self,
        original: &Sound,
        range: Range<usize>,
        reverse: bool,
    ) -> Result<Reading, Refused> {
        if original.rate() != self.input {
            return Err(Refused::Rate);
        }
        if !original.can_resample() {
            return Err(Refused::Pcm);
        }
        if range.is_empty() || range.end > original.length() {
            return Err(Refused::Bounds);
        }
        let end = self.duration(range.len() as u64).ok_or(Refused::Bounds)?;
        let bank = self.band.map(Band::prepare).transpose()?;
        // A long recording is not in one piece. Allocate room for what
        // one part of the output needs, so that playing never does.
        let near = match self.band {
            Some(kind) if original.whole().is_none() => {
                let step = self.numerator.div_ceil(self.denominator);
                let most = step
                    .checked_mul(PART as u64)
                    .and_then(|n| usize::try_from(n).ok())
                    .and_then(|n| n.checked_add(2 * kind.reach() as usize));
                vec![[0.0; 2]; most.ok_or(Refused::Bounds)?]
            }
            _ => vec![],
        };
        Ok(Reading {
            file: original.clone(),
            range,
            reverse,
            plan: self,
            end,
            bank,
            near: near.into(),
        })
    }
}

/// How many output frames are made at once from a long recording.
const PART: usize = 64;

/// One interval of original PCM and its immutable filter.
/// All positions are in output frames since the start of this interval.
pub struct Reading {
    file: Sound,
    range: Range<usize>,
    reverse: bool,
    plan: Plan,
    end: i64,
    bank: Option<&'static Bank>,
    /// The part of a long recording that the filter looks at.
    near: Box<[Frame]>,
}

impl std::fmt::Debug for Reading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reading")
            .field("file", &self.file)
            .field("range", &self.range)
            .field("reverse", &self.reverse)
            .field("plan", &self.plan)
            .field("end", &self.end)
            .finish_non_exhaustive()
    }
}

impl Reading {
    #[must_use]
    pub fn duration(&self) -> i64 {
        self.end
    }

    /// The recording it reads.
    #[must_use]
    pub const fn file(&self) -> &Sound {
        &self.file
    }

    #[must_use]
    pub const fn is_reversed(&self) -> bool {
        self.reverse
    }

    /// The physical frame that is heard at this age, or at the nearest end.
    #[must_use]
    pub fn place(&self, age: i64) -> usize {
        let age = age.clamp(0, self.end - 1).unsigned_abs();
        let whole = self.plan.at(age).map_or(0, |at| at.whole);
        let last = self.range.len() - 1;
        let whole = usize::try_from(whole).map_or(last, |at| at.min(last));
        if self.reverse {
            self.range.end - 1 - whole
        } else {
            self.range.start + whole
        }
    }

    /// The physical frames that some output frames are made from.
    #[must_use]
    pub fn needs(&self, ages: Range<i64>) -> Range<usize> {
        let [from, to] = [ages.start, ages.end].map(|age| age.clamp(0, self.end).unsigned_abs());
        if from < to {
            self.in_file(self.near(from..to))
        } else {
            self.range.start..self.range.start
        }
    }

    /// The same from where this interval starts, in the direction of playing.
    fn near(&self, ages: Range<u64>) -> Range<usize> {
        let whole = |age| {
            let at = self.plan.at(age).expect("before the checked end");
            usize::try_from(at.whole).expect("a frame of this source")
        };
        // As much on either side as the filter hears, within the range.
        let reach = self.plan.reach();
        let first = whole(ages.start).saturating_sub(reach.saturating_sub(1));
        let last = whole(ages.end - 1) + 1 + reach;
        first..last.min(self.range.len())
    }

    fn in_file(&self, near: Range<usize>) -> Range<usize> {
        let Range { start, end } = self.range;
        if self.reverse {
            end - near.end..end - near.start
        } else {
            start + near.start..start + near.end
        }
    }

    /// The same sample as in a block, for a short fade or a jump.
    #[must_use]
    pub fn frame(&mut self, age: i64, who: Patience) -> Option<Frame> {
        if !(0..self.end).contains(&age) {
            return None;
        }
        let mut one = [[0.0; 2]; 1];
        self.render(age, &mut one, who);
        Some(one[0])
    }

    /// Write exactly this many frames, including leading and trailing silence.
    /// `who` matters only for a long recording, as in [`Sound::read`].
    pub fn render(&mut self, age: i64, out: &mut [Frame], who: Patience) {
        let before = usize::try_from(age.min(0).unsigned_abs())
            .unwrap_or(usize::MAX)
            .min(out.len());
        let (zeros, out) = out.split_at_mut(before);
        zeros.fill([0.0; 2]);
        let start = age.max(0);
        let available = u64::try_from(self.end - start).unwrap_or(0);
        let count = usize::try_from(available)
            .unwrap_or(usize::MAX)
            .min(out.len());
        let (out, zeros) = out.split_at_mut(count);
        zeros.fill([0.0; 2]);
        if out.is_empty() {
            return;
        }
        let start = start.unsigned_abs();
        let Some(source) = self.file.whole() else {
            self.render_long(start, out, who);
            return;
        };
        let source = &source[self.range.clone()];
        if let Some(bank) = self.bank {
            self.filtered((source, 0), bank, start, out);
        } else {
            // Physical step one, for instance 96 kHz at half speed into 48 kHz.
            // The start is inside the slice since a frame remains.
            let first = source.len() - usize::try_from(available).unwrap_or(source.len());
            if self.reverse {
                for (dst, frame) in out
                    .iter_mut()
                    .zip(source[..source.len() - first].iter().rev())
                {
                    *dst = *frame;
                }
            } else {
                out.copy_from_slice(&source[first..first + count]);
            }
        }
    }

    /// The same frames from a recording that is not in one piece.
    fn render_long(&mut self, age: u64, out: &mut [Frame], who: Patience) {
        let Some(bank) = self.bank else {
            let frames = self.in_file(self.near(age..age + out.len() as u64));
            self.file.read(frames.start, out, who);
            if self.reverse {
                out.reverse();
            }
            return;
        };
        let mut near = std::mem::take(&mut self.near);
        for (age, out) in (age..).step_by(PART).zip(out.chunks_mut(PART)) {
            let frames = self.near(age..age + out.len() as u64);
            let near = &mut near[..frames.len()];
            let first = frames.start;
            self.file.read(self.in_file(frames).start, near, who);
            self.filtered((near, first), bank, age, out);
        }
        self.near = near;
    }

    /// `source` has what the filter needs of the range, and the place of its
    /// first frame in the direction of playing.
    fn filtered(&self, source: (&[Frame], usize), bank: &Bank, age: u64, out: &mut [Frame]) {
        let (source, first) = source;
        let mut point = self.plan.at(age).expect("before the checked end");
        let denominator = self.plan.denominator;
        let whole = self.plan.numerator / denominator;
        let fraction = self.plan.numerator % denominator;
        for dst in out {
            // age < ceil(length * d / n) implies floor(age * n / d) < length.
            let at = usize::try_from(point.whole).expect("a frame of this source") - first;
            *dst = bank.sample(source, self.reverse, at, point.remainder, denominator);
            // One extra step still fits. No file has more than 2^40 frames.
            point.whole += whole;
            point.remainder += fraction;
            if point.remainder >= denominator {
                point.whole += 1;
                point.remainder -= denominator;
            }
        }
    }
}
