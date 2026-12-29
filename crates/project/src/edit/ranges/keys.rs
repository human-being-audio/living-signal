//! The keys can play just one attack. A placement can wrap, or
//! begin part way through a cut, without changing the source clip.

use super::{EMPTY, OutOfRange, Placed, Project, Quarters, RANGE, STALE, SoundSelection, pieces};

struct Heard {
    at: Quarters,
    skip: Quarters,
    length: Quarters,
}

fn heard(
    selected: &[Placed],
    clip: usize,
    cycle: Quarters,
    from: Quarters,
    end: Quarters,
) -> Result<Option<Heard>, OutOfRange> {
    if selected.is_empty() {
        return Ok(Some(Heard {
            at: from,
            skip: Quarters::ZERO,
            length: end.minus(from)?,
        }));
    }
    let mut first: Option<Heard> = None;
    for &(_, p) in selected.iter().filter(|(_, p)| p.clip as usize == clip) {
        let mut start = p.at.minus(p.offset)?;
        if p.offset >= end {
            start = start.plus(cycle)?;
        }
        let origin = start.plus(from)?;
        let at = origin.max(p.at);
        let stop = start.plus(end)?.min(p.at.plus(p.length)?);
        if at < stop && first.as_ref().is_none_or(|old| at < old.at) {
            first = Some(Heard {
                at,
                skip: at.minus(origin)?,
                length: stop.minus(at)?,
            });
        }
    }
    Ok(first)
}

impl SoundSelection {
    /// Start a sampler draft from the first selected occurrence of a
    /// piece. Keep the full interval even when it needs shortening.
    ///
    /// # Errors
    /// The song changed, no part of this cut plays or its boundaries
    /// cannot be represented in original frames.
    pub fn on_keys(&self, song: &Project, index: usize) -> Result<crate::Sample, &'static str> {
        if !song.still_hears(&self.before) {
            return Err(STALE);
        }
        let p = self.pieces.get(index).ok_or(EMPTY)?;
        let clip = self.before.clips.get(p.clip).ok_or(STALE)?;
        let mut cut = clip.sounds.get(p.cut).ok_or(STALE)?.clone();
        let end = pieces(clip)
            .map_err(|_| RANGE)?
            .into_iter()
            .find(|&(i, _)| i == p.cut)
            .ok_or(STALE)?
            .1;
        let part = heard(&self.before.selected, p.clip, clip.length, cut.at, end)
            .map_err(|_| RANGE)?
            .ok_or("This cut is outside the selection")?;
        cut.at = Quarters::ZERO;
        cut.offset = cut.offset.plus(part.skip).map_err(|_| RANGE)?;
        cut.length = Some(part.length);
        song.key_interval(cut, part.at, self.rate)
    }
}
