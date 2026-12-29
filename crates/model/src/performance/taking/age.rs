//! A launch carries on across the loop. The Arrangement picks up where
//! the song comes back in. When either changes places in a take, the same
//! offset in beats can last a different number of frames.

mod grains;

use std::{collections::HashMap, sync::Arc};

use timing::{OutOfRange, ProjectFrame, Quarters, TempoMap};

use super::{Clip, Performance, Placement, Segment, Source, placement};
use crate::{
    ClipId, Cut, Follow,
    cycle::{add, subtract},
    segment::MOST,
};

pub(super) struct Ages<'a> {
    live: &'a Performance,
    replay: &'a TempoMap,
    /// How far the pass moves back. Zero when writing out all the passes.
    repeated: Quarters,
    originals: usize,
    // Only some cuts can reach into the previous turn. Inspect each
    // source once, even if the performance repeats it many times.
    early: HashMap<ClipId, Result<Arc<[Early]>, OutOfRange>>,
    remaining: usize,
}

struct Early {
    index: usize,
    before: Quarters,
}

/// A recording follows beats. A fade on it still counts output
/// frames, and a join must retain two ordered envelope origins.
fn beats_only(cut: &Cut) -> bool {
    cut.follow.as_ref().is_some_and(|f| f.map.pitch().is_none())
        && cut.crossfade.is_none()
        && cut
            .window()
            .is_some_and(|w| w.fade_in == 0 && w.fade_out == 0)
}

fn pitched(cut: &Cut) -> bool {
    let has = |f: &Arc<Follow>| f.map.pitch().is_some();
    cut.follow.as_ref().is_some_and(has)
        || cut
            .crossfade
            .as_ref()
            .and_then(|old| old.follow.as_ref())
            .is_some_and(has)
}

/// Moving the envelope must never move an anchor.
fn keep_beat(
    side: &mut Option<Arc<Follow>>,
    old: Quarters,
    new: Quarters,
) -> Result<(), OutOfRange> {
    if old != new
        && let Some(follow) = side
    {
        let shift = old.plus(follow.fade_offset)?.minus(new)?;
        Arc::make_mut(follow).fade_offset = shift;
    }
    Ok(())
}

impl Early {
    fn in_clip(clip: &Clip) -> Result<Arc<[Self]>, OutOfRange> {
        let mut early = vec![];
        for (index, cut) in clip.cuts().iter().enumerate() {
            if cut.at >= clip.length() {
                break;
            }
            // A crossfade can reach back across a return even if its
            // incoming sound begins exactly on the return.
            if beats_only(cut) {
                continue;
            }
            let offset = match &cut.crossfade {
                Some(old) => cut.offset.plus(old.before)?,
                None => cut.offset,
            };
            // Preserve the conservative bound on an unrepresentable
            // difference for an ordinary reading.
            let mut before = subtract(offset, cut.at).unwrap_or(offset);
            if pitched(cut) {
                let base = subtract(cut.at, cut.offset)?;
                let first = grains::earliest(cut, base, cut.at)?;
                before = before.max(subtract(Quarters::ZERO, first)?);
            }
            if before > Quarters::ZERO {
                early.push(Self { index, before });
            }
        }
        early.sort_unstable_by_key(|e| std::cmp::Reverse(e.before));
        Ok(early.into())
    }
}

impl<'a> Ages<'a> {
    pub(super) fn new(
        live: &'a Performance,
        replay: &'a TempoMap,
        repeated: Quarters,
        originals: usize,
    ) -> Self {
        Self {
            live,
            replay,
            repeated,
            originals,
            early: HashMap::new(),
            remaining: MOST,
        }
    }

    /// Find the origin on the new clock that gives exactly the heard age.
    fn origin(
        &self,
        edge: Quarters,
        since: Quarters,
        base: Quarters,
    ) -> Result<Quarters, OutOfRange> {
        let old = base.minus(self.repeated)?;
        if base >= edge {
            return Ok(old);
        }
        let route = self.live.route();
        let heard = route.frame_at(edge)?;
        let began = route.began(base, since)?.get();
        let age = heard.get().checked_sub(began).ok_or(OutOfRange)?;
        let here = edge.minus(self.repeated)?;
        let first = self
            .replay
            .frame_at(here)?
            .get()
            .checked_sub(age)
            .ok_or(OutOfRange)?;
        let first = ProjectFrame::new(first);
        if self.replay.frame_at(old)? == first {
            return Ok(old);
        }
        let start = if age == 0 {
            here
        } else {
            self.replay.quarters_at(first)
        };
        if self.replay.frame_at(start)? != first || start > here {
            return Err(OutOfRange);
        }
        Ok(start)
    }

    /// Keep the file frame and the window (including fades) intact. Find
    /// the beat which gives the same age where the loop came back.
    fn correct(
        &self,
        track: usize,
        on: Quarters,
        base: Quarters,
        cut: &Cut,
    ) -> Result<Option<Cut>, OutOfRange> {
        let earliest = match &cut.crossfade {
            Some(other) => subtract(base, other.before)?,
            None => base,
        };
        if beats_only(cut) {
            return Ok(None);
        }
        let route = self.live.route();
        // Compare clocks at the seam. Rounding two beats wholly inside
        // a pass in isolation could move one of them by a frame and
        // invent a change to an untouched Arrangement.
        let pass = route.pass(route.pass_at(on)?)?;
        let first = grains::earliest(cut, base, on)?;
        let Some(edge) = pass.from.filter(|&edge| first < edge) else {
            return Ok(None);
        };
        // A key overdub can have given the placement a different start.
        // Use the launch that played the sound, or the pass it began on.
        let since = match self.live.source_at(track, route.frame_at(on)?) {
            (Source::Launcher(_), Some(at)) => at,
            _ => on,
        };
        let old = base.minus(self.repeated)?;
        let start = self.origin(edge, since, base)?;
        let mut corrected = cut.clone();
        self.keep_attacks(&mut corrected, base, on, edge, since)?;
        keep_beat(&mut corrected.follow, old, start)?;
        if let Some(ref mut other) = corrected.crossfade {
            let was = earliest.minus(self.repeated)?;
            let earlier = self.origin(edge, since, earliest)?;
            let before = subtract(start, earlier)?;
            if before != other.before || earlier != was && other.follow.is_some() {
                let other = Arc::make_mut(other);
                other.before = before;
                keep_beat(&mut other.follow, was, earlier)?;
            }
        }
        if old == start {
            return Ok(
                (cut.crossfade != corrected.crossfade || cut.follow != corrected.follow)
                    .then_some(corrected),
            );
        }
        let before = old.plus(cut.offset)?;
        if start <= before {
            return Ok(Some(Cut {
                offset: before.minus(start)?,
                ..corrected
            }));
        }
        // A new origin after the old cut cannot use a negative offset.
        // Crop just the part before this placement, keeping its end.
        let skipped = on.minus(self.repeated)?.minus(before)?;
        Ok(Some(Cut {
            at: cut.at.plus(skipped)?,
            length: cut.length.map(|length| length.minus(skipped)).transpose()?,
            offset: on.minus(self.repeated)?.minus(start)?,
            ..corrected
        }))
    }

    fn changed(
        &mut self,
        track: usize,
        turn: Segment<'_>,
        origin: Quarters,
        indices: impl Iterator<Item = usize>,
    ) -> Result<Option<Clip>, OutOfRange> {
        let mut changed = None;
        let cuts = turn.clip.cuts();
        for index in indices {
            self.remaining = self.remaining.checked_sub(1).ok_or(OutOfRange)?;
            let Some(piece) = turn.piece(origin, index)? else {
                continue;
            };
            let Some(new) = self.correct(track, piece.on, piece.base, &cuts[index])? else {
                continue;
            };
            if changed.is_none() {
                // Saving the new source also copies its notes.
                let events = cuts.len().saturating_add(turn.clip.notes().len());
                self.remaining = self.remaining.checked_sub(events).ok_or(OutOfRange)?;
            }
            changed.get_or_insert_with(|| cuts.to_vec())[index] = new;
        }
        changed
            .map(|cuts| turn.clip.with_captured_cuts(cuts))
            .transpose()
    }

    pub(super) fn write(
        &mut self,
        track: usize,
        part: Segment<'_>,
        clips: &mut Vec<Clip>,
        out: &mut Vec<Placement>,
    ) -> Result<(), OutOfRange> {
        let mut unchanged = (part.id.index() < self.originals).then_some(part.id);
        let repeated = self.repeated;
        let mut push = |part: Segment<'_>, changed: Option<Clip>| {
            let mut piece = placement(part)?;
            piece.at = piece.at.minus(repeated)?;
            let mut add = |clip: Clip| -> Result<ClipId, OutOfRange> {
                let id = u32::try_from(clips.len()).map_err(|_| OutOfRange)?;
                clips.push(clip);
                Ok(ClipId::new(id))
            };
            piece.clip = if let Some(clip) = changed {
                add(clip)?
            } else if let Some(id) = unchanged {
                id
            } else {
                // Played by hand. Only this pass has it.
                let id = add(part.clip.clone())?;
                unchanged = Some(id);
                id
            };
            out.push(piece);
            Ok::<_, OutOfRange>(())
        };

        if part.clip.cuts().is_empty() {
            return push(part, None);
        }
        let early = self
            .early
            .entry(part.id)
            .or_insert_with(|| Early::in_clip(part.clip))
            .clone()?;
        if early.is_empty() && part.offset == Quarters::ZERO {
            return push(part, None);
        }
        let cycle = part.clip.length();
        let end = part.to.ok_or(OutOfRange)?;
        let mut from = part.from;
        let mut origin = subtract(from, part.offset)?;
        // The opening turn can be partial. On a whole turn only a slip
        // past the beginning of the placement needs a closer look.
        // Split at whole turns so held notes still end as written.
        while origin < end {
            let elapsed = subtract(origin, part.from)?;
            if elapsed >= Quarters::ZERO && early.first().is_none_or(|e| e.before <= elapsed) {
                break;
            }
            let next = add(origin, cycle)?;
            let turn = part.between(Some(origin), Some(next))?.ok_or(OutOfRange)?;
            let changed = if elapsed < Quarters::ZERO {
                let last = subtract(next.min(end), origin)?;
                let indices = part.clip.cuts_around(part.offset, last);
                self.changed(track, turn, origin, indices)?
            } else {
                let indices = early
                    .iter()
                    .take_while(|e| e.before > elapsed)
                    .map(|e| e.index);
                self.changed(track, turn, origin, indices)?
            };
            if let Some(changed) = changed {
                if let Some(before) = part.between(Some(from), Some(turn.from))? {
                    push(before, None)?;
                }
                push(turn, Some(changed))?;
                from = next;
            }
            origin = next;
        }
        if let Some(rest) = part.between(Some(from), None)? {
            push(rest, None)?;
        }
        Ok(())
    }
}
