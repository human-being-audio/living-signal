//! Notes that come again right after themselves, and the clip that gets longer for them.

use timing::{OutOfRange, Quarters};

use super::{clips::put_notes, expansion::Expansion};
use crate::{Clip, Cut, Edit, Note, Project};

/// The first whole number of steps that gets this far.
fn up_to(place: Quarters, step: Quarters) -> Result<Quarters, OutOfRange> {
    let before = step.times(place.whole_steps(step)?)?;
    if before < place {
        before.plus(step)
    } else {
        Ok(before)
    }
}

/// The common shift and the size of each extension, even for several clips.
pub(super) fn spacing(
    first: Quarters,
    end: Quarters,
    length: Quarters,
    step: Quarters,
    bar: Quarters,
    all: impl FnOnce(std::ops::Range<Quarters>) -> bool,
) -> Result<(Quarters, Quarters), OutOfRange> {
    let later = up_to(end.minus(first)?, step)?;
    // The last bar of a clip can be a short one.
    let bars = bar.times(first.whole_steps(bar)?)?..up_to(end, bar)?.min(length);
    if end.plus(later)? > bars.end && all(bars.clone()) {
        let whole = bars.end.minus(bars.start)?;
        return Ok((whole, whole));
    }
    Ok((later, bar))
}

/// A partial last turn of a sound would bring the first piece back too
/// soon on the next loop. Keep the old period even after the new clip ends.
fn complete_turn(clip: &Clip, length: Quarters) -> Result<Quarters, OutOfRange> {
    if length <= clip.length || clip.sounds.is_empty() {
        return Ok(length);
    }
    up_to(length, clip.length)
}

pub(super) fn extended(
    clip: &Clip,
    end: Quarters,
    later: Quarters,
    more: Quarters,
) -> Result<Quarters, OutOfRange> {
    let missing = end.plus(later)?.minus(clip.length)?.max(Quarters::ZERO);
    complete_turn(clip, clip.length.plus(up_to(missing, more)?)?)
}

/// The same pieces of sound in a longer clip, coming back as often as they did. The first
/// time they are the ones that were there.
pub(super) fn repeated(
    clip: &Clip,
    length: Quarters,
    budget: &mut Expansion,
) -> Result<Vec<Cut>, OutOfRange> {
    let (cuts, was, mut count) = (&clip.sounds, clip.length, clip.count());
    if cuts.is_empty() {
        return Ok(Vec::new());
    }
    let cost = cuts.len().saturating_add(1);
    budget.check(length.whole_steps(was)?, cost)?;
    // If it begins later than its clip, it was silent until then each time.
    let has_gap = cuts.iter().all(|cut| cut.at > Quarters::ZERO);
    let (mut all, mut begins) = (vec![], Quarters::ZERO);
    while begins < length {
        budget.spend(cost)?;
        for cut in cuts.iter().filter(|cut| cut.at < was) {
            budget.cut(cut)?;
            let left = was.minus(cut.at)?;
            let lasts = cut.length.map_or(left, |lasts| lasts.min(left));
            let mut cut = Cut {
                at: begins.plus(cut.at)?,
                length: if has_gap { Some(lasts) } else { cut.length },
                ..cut.clone()
            };
            if cut.at < length {
                if let Some(lasts) = cut.length {
                    cut.at.plus(lasts)?;
                }
                if begins > Quarters::ZERO {
                    cut.number = count.next()?;
                }
                all.push(cut);
            }
        }
        begins = begins.plus(was)?;
    }
    Ok(all)
}

impl Project {
    /// The edit that puts some notes of a clip into it again, right after themselves. How
    /// long they are together is rounded up to a `step`.
    ///
    /// If they would run into the next bar that way, and are all that there is in their
    /// own bars, those whole bars come again. So a pattern stays in time, whether or not
    /// its last note reaches the end of the bar. `None` if there are no notes.
    #[must_use]
    pub fn again(&self, clip: usize, notes: &[Note], step: Quarters) -> Option<Edit> {
        let on = self.clips.get(clip)?;
        let first = notes.iter().map(|note| note.at).min()?;
        let edit = || {
            let ends = notes.iter().map(|note| note.at.plus(note.length));
            let end = ends.collect::<Result<Vec<_>, _>>()?;
            let end = end.into_iter().max().unwrap_or(first);
            let bar = self.bar_at(Quarters::ZERO);
            let (later, more) = spacing(first, end, on.length, step, bar, |bars| {
                on.notes.iter().filter(|n| bars.contains(&n.at)).count() == notes.len()
            })?;
            let length = extended(on, end, later, more)?;
            let moved = notes.iter().map(|note| {
                let at = note.at.plus(later)?;
                Ok(Note { at, ..note.clone() })
            });
            let add = moved.collect::<Result<_, _>>()?;
            Ok::<_, OutOfRange>(Edit::Repeat { clip, add, length })
        };
        edit().ok()
    }

    pub(super) fn repeat(&mut self, clip: usize, add: &[Note], length: Quarters) {
        let Some(on) = self.clips.get(clip) else {
            return;
        };
        let Ok(length) = complete_turn(on, length) else {
            return;
        };
        let mut written = self.clips.only(&[clip]);
        if length > on.length {
            let Ok(sounds) = repeated(on, length, &mut Expansion::default()) else {
                return;
            };
            written[0].length = length;
            written[0].sounds = sounds;
        }
        let mut draws = crate::number::NewDraws::default();
        let mut count = on.count();
        let mut copies = add.to_vec();
        for note in &mut copies {
            let Ok(number) = count.next() else {
                return;
            };
            draws.assign(note, number);
        }
        if put_notes(&mut written[0], copies).is_ok() {
            self.clips.share_into(&[clip], &written);
        }
    }
}
