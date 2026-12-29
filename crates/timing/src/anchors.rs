//! A clock local to a recording. Every use of the map, including
//! the inverse used to draw it, extends the same two outer lines.

mod grains;
mod path;

use std::sync::Arc;

use crate::Quarters;

pub use grains::{Attack, Grain, Overlap, Period};
pub use path::{Motion, Path};

/// A beat in the recording and a boundary in the original file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub beat: Quarters,
    pub frame: u64,
}

/// The shared shape. A cut chooses its own interval and direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BeatMap {
    rate: u32,
    points: Arc<[Anchor]>,
    guide: Option<Arc<grains::Guide>>,
}

/// Integer frames per rational beat. Both parts are positive.
#[derive(Clone, Copy)]
struct Slope {
    top: i128,
    bottom: i128,
}

impl Slope {
    fn between(a: Anchor, b: Anchor) -> Option<Self> {
        let (beats, parts) = b.beat.minus(a.beat).ok()?.ratio();
        let frames = i128::from(b.frame.checked_sub(a.frame)?);
        Some(Self {
            top: frames.checked_mul(parts)?,
            bottom: beats,
        })
    }

    /// Cancel across the product first. In particular the result
    /// of the inverse can be passed straight back to the map.
    fn times(self, number: Quarters) -> Option<Quarters> {
        let (a, b) = number.ratio();
        let (a, d) = Quarters::from_ratio(a, self.bottom)?.ratio();
        let (c, b) = Quarters::from_ratio(self.top, b)?.ratio();
        Quarters::from_ratio(a.checked_mul(c)?, b.checked_mul(d)?)
    }

    const fn inverse(self) -> Self {
        Self {
            top: self.bottom,
            bottom: self.top,
        }
    }
}

impl BeatMap {
    pub const MOST: usize = 65_536;
    pub const LAST_FRAME: u64 = 1 << 32;
    pub const LAST_BEAT: Quarters = Quarters::whole(1 << 24);

    /// Both coordinates must increase. Check the supplied order,
    /// including the last point, before keeping any of them.
    #[must_use]
    pub fn new(rate: u32, points: Vec<Anchor>) -> Option<Self> {
        let valid = |a: &Anchor| {
            a.frame <= Self::LAST_FRAME
                && (Quarters::ZERO..=Self::LAST_BEAT).contains(&a.beat)
                && a.beat.ratio().1 <= 65_536
        };
        let ordered = |ab: &[Anchor]| ab[0].beat < ab[1].beat && ab[0].frame < ab[1].frame;
        ((1..=1 << 20).contains(&rate)
            && (2..=Self::MOST).contains(&points.len())
            && points.iter().all(valid)
            && points.windows(2).all(ordered))
        .then(|| Self {
            rate,
            points: points.into(),
            guide: None,
        })
    }

    #[must_use]
    pub const fn rate(&self) -> u32 {
        self.rate
    }

    #[must_use]
    pub fn points(&self) -> &[Anchor] {
        &self.points
    }

    fn line(&self, before: impl Fn(&Anchor) -> bool) -> usize {
        self.points
            .partition_point(before)
            .saturating_sub(1)
            .min(self.points.len().saturating_sub(2))
    }

    fn slope(&self, i: usize) -> Option<Slope> {
        Slope::between(self.points[i], self.points[i.checked_add(1)?])
    }

    /// Original file position, in exact frames. It can be outside the file.
    #[must_use]
    pub fn frame_at(&self, beat: Quarters) -> Option<Quarters> {
        let i = self.line(|point| point.beat <= beat);
        let a = self.points[i];
        let delta = self.slope(i)?.times(beat.minus(a.beat).ok()?)?;
        original(a.frame).plus(delta).ok()
    }

    /// Beat of a boundary. File edits can fall between whole frames.
    #[must_use]
    pub fn beat_at(&self, frame: Quarters) -> Option<Quarters> {
        let i = self.line(|point| original(point.frame) <= frame);
        let a = self.points[i];
        let delta = self
            .slope(i)?
            .inverse()
            .times(frame.minus(original(a.frame)).ok()?)?;
        a.beat.plus(delta).ok()
    }
}

fn original(frame: u64) -> Quarters {
    Quarters::reduced(i128::from(frame), 1)
}
