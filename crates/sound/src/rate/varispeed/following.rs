//! One changing step on the original samples. All filter tables
//! are prepared together. Nothing here looks up a beat or a tempo.

mod overlap;

use std::{ops::Range, sync::OnceLock};

use super::{Band, Bank, Frame, PART, Patience, Refused, Sound};
use crate::Body;

const WIDTHS: usize = 8 * 32;
const PHASE: u64 = 1 << 32;
const UNIT: i128 = 1 << 59;
const REACH: usize = 8 * 65 + 1;
const ROOM: usize = 2 * REACH + 8 * PART + 2;
const _: () = assert!(ROOM < crate::PAGE);

type Banks = &'static [&'static Bank];

fn prepare() -> Result<Banks, Refused> {
    static ALL: OnceLock<Box<[&Bank]>> = OnceLock::new();
    if let Some(all) = ALL.get() {
        return Ok(all);
    }
    // A step of exactly one between whole positions also needs
    // interpolation. The band for a slower step has unit width.
    let mut all = Vec::with_capacity(WIDTHS + 1);
    for n in 0..=WIDTHS {
        let width = if n <= 32 { 31 } else { n as u64 };
        let bank = Band::for_step(width, 32)?
            .ok_or(Refused::Weights)?
            .prepare()?;
        if bank.reach > REACH {
            return Err(Refused::Weights);
        }
        all.push(bank);
    }
    drop(ALL.set(all.into_boxed_slice()));
    ALL.get().map(AsRef::as_ref).ok_or(Refused::Weights)
}

/// A variable-rate reader for the whole original, in either direction.
pub struct Follower {
    file: Sound,
    reverse: bool,
    banks: Banks,
}

impl std::fmt::Debug for Follower {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Follower")
            .field("file", &self.file)
            .field("reverse", &self.reverse)
            .finish_non_exhaustive()
    }
}

/// In listening order. The whole part always lies inside the file.
#[derive(Clone, Copy)]
struct Position {
    whole: usize,
    part: u64,
    bank: Option<&'static Bank>,
}

impl Position {
    fn needs(self, length: usize) -> Range<usize> {
        let Some(bank) = self.bank else {
            return self.whole..self.whole + 1;
        };
        let past = self.whole + 1;
        past.saturating_sub(bank.reach)..past.saturating_add(bank.reach).min(length)
    }

    fn sample(self, pcm: &[Frame], first: usize, reverse: bool) -> Frame {
        let at = self.whole - first;
        if let Some(bank) = self.bank {
            bank.sample(pcm, reverse, at, self.part, PHASE)
        } else if reverse {
            pcm[pcm.len() - 1 - at]
        } else {
            pcm[at]
        }
    }
}

impl Follower {
    /// Maximum number of original frames needed either side of the position.
    pub const FILTER_REACH: usize = REACH;

    /// Call on the control thread with the original samples.
    ///
    /// # Errors
    /// The file is empty, or preparation of the shared filters failed.
    pub fn new(file: &Sound, reverse: bool) -> Result<Self, Refused> {
        if file.length() == 0 || file.rate() == 0 {
            return Err(Refused::Pcm);
        }
        Ok(Self {
            file: file.playback_only(),
            reverse,
            banks: prepare()?,
        })
    }

    fn position(&self, (place, speed): (i128, i128)) -> Option<Position> {
        let place = if self.reverse {
            let last = i128::try_from(self.file.length() - 1).ok()?;
            (last << 59).checked_sub(place)?
        } else {
            place
        };
        let place = place.checked_add(1 << 26)? >> 27;
        let whole = usize::try_from(place >> 32).ok()?;
        if whole >= self.file.length() {
            return None;
        }
        let part = u64::try_from(place & i128::from(PHASE - 1)).ok()?;
        let speed = speed.unsigned_abs();
        let bank = if speed == UNIT.unsigned_abs() && part == 0 {
            None
        } else {
            // Round the cutoff up. A last-bit coefficient error at
            // the eightfold limit takes the highest prepared band.
            if speed > (8_u128 << 59) + (1 << 18) {
                return None;
            }
            let width = usize::try_from(speed.div_ceil(1 << 54)).ok()?;
            Some(self.banks[width.min(WIDTHS)])
        };
        Some(Position { whole, part, bank })
    }

    /// Samples needed for a detailed view of one position, including
    /// all filter neighbours, in original file order.
    #[must_use]
    pub fn needs(&self, at: (i128, i128)) -> Option<Range<usize>> {
        Some(self.swap(self.position(at)?.needs(self.file.length())))
    }

    /// For each output frame supply the signed position and derivative
    /// in 2⁻⁵⁹ of an original frame. At a missing page, leave silence
    /// exactly where any of the required samples didn't arrive.
    pub fn render(&self, out: &mut [Frame], who: Patience, at: impl Fn(usize) -> (i128, i128)) {
        if let Some(pcm) = self.file.whole() {
            for (i, dst) in out.iter_mut().enumerate() {
                *dst = self
                    .position(at(i))
                    .map_or([0.0; 2], |p| p.sample(pcm, 0, self.reverse));
            }
            return;
        }
        for (first, chunk) in (0..).step_by(PART).zip(out.chunks_mut(PART)) {
            self.paged(chunk, who, |i| at(first + i));
        }
    }

    /// Convert a listening-order range to file order, or back again.
    fn swap(&self, frames: Range<usize>) -> Range<usize> {
        if self.reverse {
            let n = self.file.length();
            n - frames.end..n - frames.start
        } else {
            frames
        }
    }

    fn paged(&self, out: &mut [Frame], who: Patience, at: impl Fn(usize) -> (i128, i128)) {
        let Body::Long(file) = &self.file.0 else {
            return;
        };
        out.fill([0.0; 2]);
        let mut positions = [None; PART];
        let length = self.file.length();
        let (mut first, mut end) = (length, 0);
        for (i, dst) in positions.iter_mut().take(out.len()).enumerate() {
            if let Some(point) = self.position(at(i)) {
                let range = point.needs(length);
                first = first.min(range.start);
                end = end.max(range.end);
                *dst = Some(point);
            }
        }
        if first >= end || end - first > ROOM {
            return;
        }
        let frames = self.swap(first..end);
        self.file.want(
            if self.reverse {
                frames.end - 1
            } else {
                frames.start
            },
            self.reverse,
        );
        let mut pcm = [[0.0; 2]; ROOM];
        let pcm = &mut pcm[..frames.len()];
        let gap = file
            .read_checked(frames.start, pcm, who)
            .map(|missing| self.swap(missing));
        for (point, dst) in positions.into_iter().zip(out) {
            let Some(point) = point else { continue };
            if let Some(gap) = &gap {
                let needs = point.needs(length);
                if needs.start < gap.end && gap.start < needs.end {
                    continue;
                }
            }
            *dst = point.sample(pcm, first, self.reverse);
        }
    }
}
