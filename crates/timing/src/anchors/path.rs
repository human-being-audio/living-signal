//! Turn one line of the recording and one stretch of the song
//! into a single quadratic, including at a seek into a ramp.

use super::{BeatMap, Slope};
use crate::{Occurrence, OutOfRange, ProjectFrame, Quarters, Route, Stretch, moment::FRAME};

const SPAN: i64 = 65_536;
const LIMIT: i128 = 8 * FRAME;

/// P + S k + B k² in original frames. A message contains only
/// integers. They need never be integrated from a preceding block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Motion {
    /// In 2⁻²⁴ frames.
    pub place: i64,
    /// In 2⁻⁵² frames per output frame.
    pub step: i64,
    /// In 2⁻⁵⁹ frames per output frame squared.
    pub bend: i64,
}

impl Motion {
    /// Position and signed derivative, both in 2⁻⁵⁹ frames.
    /// Allow a retiring voice a further 64 frames of the same motion.
    #[must_use]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "each term is below 2^98 even for arbitrary coefficients"
    )]
    pub fn at(self, elapsed: u32) -> (i128, i128) {
        let k = i128::from(elapsed.min(65_535 + 64));
        let place = i128::from(self.place) << 35;
        let step = i128::from(self.step) << 7;
        let change = k * i128::from(self.bend);
        (place + k * (step + change), step + 2 * change)
    }
}

/// The maximal piece on this clock, up to the regular reset.
/// A piece beyond the filter's speed limit keeps its time in silence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Path {
    pub first: Occurrence,
    pub end: Occurrence,
    pub motion: Option<Motion>,
}

impl Slope {
    /// Divide the fixed point number first, carrying the remainder
    /// into the product. A slope has at most 64 bits above the line
    /// and 56 below, so the product with the remainder always fits.
    fn scale(self, value: i128) -> Option<i128> {
        let whole = value.checked_div_euclid(self.bottom)?;
        let rest = value.checked_rem_euclid(self.bottom)?;
        let part = rest.checked_mul(self.top)?.checked_div(self.bottom)?;
        whole.checked_mul(self.top)?.checked_add(part)
    }

    fn motion(self, piece: &Piece) -> Result<Option<Motion>, OutOfRange> {
        // Nothing steeper can play even at 1 BPM at the highest rate.
        if self.top > self.bottom.checked_mul(1 << 29).ok_or(OutOfRange)? {
            return Ok(None);
        }
        let clock = |frame| {
            piece
                .tempo
                .motion(ProjectFrame::new(frame), piece.origin)
                .ok_or(OutOfRange)
        };
        let rate = |n| {
            self.scale(n)
                .and_then(|s| s.checked_div(piece.tempo.grains().into()))
        };
        let (beats, speed, bend) = clock(piece.first)?;
        let step = rate(speed).ok_or(OutOfRange)?;
        let last = piece.end.checked_sub(1).ok_or(OutOfRange)?;
        if step > LIMIT || rate(clock(last)?.1).ok_or(OutOfRange)? > LIMIT {
            return Ok(None);
        }
        // A sub-frame ramp can have an arbitrarily large bend.
        // Its only sample needs the position and tangent alone.
        let bend = if last == piece.first {
            0
        } else {
            rate(bend).ok_or(OutOfRange)?
        };
        let signed = |n: i128| {
            if piece.reverse {
                n.checked_neg()
            } else {
                Some(n)
            }
        };
        let start = i128::from(piece.frame).checked_sub(i128::from(piece.reverse));
        let offset = signed(self.scale(beats).ok_or(OutOfRange)?).ok_or(OutOfRange)?;
        let position = start
            .and_then(|p| p.checked_mul(FRAME))
            .and_then(|p| p.checked_add(offset))
            .ok_or(OutOfRange)?;
        Ok(Some(Motion {
            place: rounded(position, 40)?,
            step: rounded(signed(step).ok_or(OutOfRange)?, 12)?,
            bend: rounded(signed(bend).ok_or(OutOfRange)?, 5)?,
        }))
    }
}

fn rounded(n: i128, bits: u32) -> Result<i64, OutOfRange> {
    let half = (1_i128 << bits) >> 1;
    let raised = n.checked_add(half).ok_or(OutOfRange)?;
    i64::try_from(raised >> bits).map_err(|_| OutOfRange)
}

struct Piece {
    tempo: Stretch,
    // On this pass the anchor is at this song beat and file frame.
    origin: Quarters,
    frame: u64,
    reverse: bool,
    first: i64,
    end: i64,
}

impl BeatMap {
    /// The curve at an occurrence. `zero` is the unrolled song beat
    /// on which the recording would be at its beat zero.
    ///
    /// # Errors
    /// The requested time or file position does not fit.
    pub fn path(
        &self,
        route: &Route,
        at: Occurrence,
        zero: Quarters,
        reverse: bool,
    ) -> Result<Path, OutOfRange> {
        let (tempo, repeated, turn) = route.clock(at)?;
        let now = tempo
            .quarters_at(ProjectFrame::new(at.get()))?
            .plus(repeated)?;
        let beat = if reverse {
            zero.minus(now)?
        } else {
            now.minus(zero)?
        };
        let i = self.line(|a| {
            if reverse {
                a.beat < beat
            } else {
                a.beat <= beat
            }
        });
        let song = |b| if reverse { zero.minus(b) } else { zero.plus(b) };
        let anchor = self.points[i];
        let mut first = tempo.first().get();
        let mut end = tempo.end().map_or(i64::MAX, ProjectFrame::get);
        if let Some(turn) = turn {
            end = end.min(turn.get());
        }
        // The two outer lines extrapolate. Only the interior
        // anchors change a slope. On a reversal exchange the bounds.
        let left = (i > 0).then_some(anchor.beat);
        let right = i
            .checked_add(1)
            .filter(|&j| j < self.points.len().saturating_sub(1))
            .map(|j| self.points[j].beat);
        let (past, next) = if reverse {
            (right, left)
        } else {
            (left, right)
        };
        if let Some(past) = past {
            first = first.max(route.frame_at(song(past)?)?.get());
        }
        if let Some(next) = next {
            end = end.min(route.frame_at(song(next)?)?.get());
        }
        let elapsed = at.get().checked_sub(first).ok_or(OutOfRange)?;
        first = at
            .get()
            .checked_sub(elapsed.rem_euclid(SPAN))
            .ok_or(OutOfRange)?;
        end = end.min(first.saturating_add(SPAN));
        if end <= at.get() {
            return Err(OutOfRange);
        }
        let piece = Piece {
            tempo,
            origin: song(anchor.beat)?.minus(repeated)?,
            frame: anchor.frame,
            reverse,
            first,
            end,
        };
        Ok(Path {
            first: Occurrence::new(first),
            end: Occurrence::new(end),
            motion: self.slope(i).ok_or(OutOfRange)?.motion(&piece)?,
        })
    }
}
