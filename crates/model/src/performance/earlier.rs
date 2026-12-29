//! A launch names a clip, even if later edits move its number.
//! The sound in the engine stops when the clip goes. Preserve the
//! part already handed over separately, for Capture alone.

use std::{cell::OnceCell, collections::HashMap};

use timing::{OutOfRange, Quarters, Route};

use super::{Performance, Playing, Source};
use crate::{Clip, ClipId, Placement, Song};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Earlier {
    clip: Clip,
    /// From the launch to the earlier of the next switch and removal.
    turns: Vec<(Quarters, Quarters)>,
}

struct Changes<'a> {
    before: &'a Song,
    after: &'a Song,
    /// One comparison per source, even in a track full of copies.
    notes: HashMap<ClipId, bool>,
    /// Build only when a numbered clip has disappeared or moved.
    moved: OnceCell<HashMap<u64, ClipId>>,
}

impl Changes<'_> {
    fn edited(&mut self, id: ClipId, before: &Clip, after: &Clip) -> bool {
        *self
            .notes
            .entry(id)
            .or_insert_with(|| !before.same_notes(after))
    }

    fn now(&self, id: ClipId) -> Option<ClipId> {
        let Some(origin) = self.before.clip(id).and_then(Clip::origin) else {
            return self.after.clip(id).map(|_| id);
        };
        if self.after.clip(id).and_then(Clip::origin) == Some(origin) {
            return Some(id);
        }
        let places = self.moved.get_or_init(|| {
            let numbered = self.after.clips().iter().zip(0..);
            numbered
                .filter_map(|(clip, n)| Some((clip.origin()?, ClipId::new(n))))
                .collect()
        });
        places.get(&origin).copied()
    }
}

impl Performance {
    pub(super) fn follow_clips(&mut self, before: &Song, after: &Song) -> Result<(), OutOfRange> {
        let mut changes = Changes {
            notes: HashMap::new(),
            before,
            after,
            moved: OnceCell::new(),
        };
        if before.has_chance || after.has_chance {
            for (i, track) in self.tracks.iter_mut().enumerate() {
                let to = track.handed_to();
                let number = before.track_id(i);
                let now = if i < after.track_count() && after.track_id(i) == number {
                    Some(i)
                } else {
                    after.track_called(number)
                };
                let next = now.map_or(&[][..], |index| after.track(index));
                for (index, placed) in before.track(i).iter().enumerate() {
                    let Some(clip) = before.clip(placed.clip) else {
                        continue;
                    };
                    if let Some(new) = changes.now(placed.clip).and_then(|id| after.clip(id))
                        && (clip.has_chance() || new.has_chance())
                        && (changes.edited(placed.clip, clip, new)
                            || moved_draw(next, index, placed))
                    {
                        if self.route.frame_at(placed.at)? >= to {
                            break;
                        }
                        track
                            .versions
                            .record(placed.clip, clip, to, Some(*placed))?;
                    }
                }
            }
        }
        // A track can return after another clip has claimed its old number.
        let gone = self.gone.iter_mut().map(|(_, track)| track);
        for track in self.tracks.iter_mut().chain(gone) {
            track.follow_clips(&mut changes, &self.route)?;
        }
        Ok(())
    }
}

impl Playing {
    fn follow_clips(&mut self, changes: &mut Changes<'_>, route: &Route) -> Result<(), OutOfRange> {
        let to = self.handed_to();
        let mut stored = HashMap::new();
        let past = self.switches.partition_point(|switch| switch.frame < to);
        for i in 0..past {
            let switch = self.switches[i];
            let Source::Launcher(id) = switch.to else {
                continue;
            };
            if let Some(now) = changes.now(id) {
                let old = changes.before.clip(id).ok_or(OutOfRange)?;
                let new = changes.after.clip(now).ok_or(OutOfRange)?;
                if (old.has_chance() || new.has_chance()) && changes.edited(id, old, new) {
                    self.versions.record(id, old, to, None)?;
                }
                self.switches[i].to = Source::Launcher(now);
                continue;
            }
            self.switches[i].to = Source::Stopped;
            let Some(clip) = changes
                .before
                .clip(id)
                .filter(|clip| clip.origin().is_some())
            else {
                continue;
            };
            let last = match self.switches.get(i.saturating_add(1)) {
                Some(next) if next.frame < to => next.at,
                _ => route.quarters_at(to)?,
            };
            if switch.at < last {
                let index = *stored.entry(id).or_insert_with(|| {
                    let index = self.earlier.len();
                    self.earlier.push(Earlier {
                        clip: clip.clone(),
                        turns: vec![],
                    });
                    index
                });
                self.earlier[index].turns.push((switch.at, last));
            }
        }
        self.switches.retain_mut(|switch| {
            if switch.frame < to {
                return true;
            }
            let Source::Launcher(id) = switch.to else {
                return true;
            };
            let Some(now) = changes.now(id) else {
                return false;
            };
            switch.to = Source::Launcher(now);
            true
        });
        Ok(())
    }

    pub(super) fn recall(
        &self,
        until: Quarters,
        clips: &mut Vec<Clip>,
        line: &mut Vec<Placement>,
    ) -> Result<(), OutOfRange> {
        for earlier in &self.earlier {
            let id = ClipId::new(u32::try_from(clips.len()).map_err(|_| OutOfRange)?);
            let mut heard = false;
            for &(at, end) in &earlier.turns {
                if at >= until {
                    break;
                }
                line.push(Placement {
                    rolls: earlier.clip.launch(id, at),
                    clip: id,
                    at,
                    length: crate::cycle::subtract(end.min(until), at)?,
                    offset: Quarters::ZERO,
                });
                heard = true;
            }
            if heard {
                clips.push(earlier.clip.clone());
            }
        }
        Ok(())
    }
}

/// An edit to a note or a seed leaves the order alone. Only
/// search if a concurrent arrangement edit changed that order.
fn moved_draw(next: &[Placement], index: usize, placed: &Placement) -> bool {
    if let Some(piece) = next.get(index)
        && piece.at == placed.at
    {
        return piece.rolls != placed.rolls;
    }
    next.binary_search_by_key(&placed.at, |p| p.at)
        .is_ok_and(|j| next[j].rolls != placed.rolls)
}
