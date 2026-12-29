//! Clips on the Arrangement. The order of the additions matters, even when
//! a clip placed later is earlier in the song.

use std::collections::{BTreeMap, HashMap, HashSet, hash_map::Entry};

use timing::{OutOfRange, Quarters};

use crate::{Id, Placement, Project};

fn left_of(old: Placement, at: Quarters) -> Result<Placement, OutOfRange> {
    // The difference can fit even if adding it back to the start
    // would overflow. Playback needs that sum.
    let length = at.minus(old.at)?;
    old.at.plus(length)?;
    Ok(Placement { length, ..old })
}

impl Project {
    /// Most tracks are in order. If a search misses, the file may have
    /// listed them differently. Walk each affected track no more than once.
    #[must_use]
    pub fn still_selected(&self, selected: &[(usize, Placement)]) -> bool {
        let mut wanted = HashMap::with_capacity(selected.len());
        for (track, p) in selected {
            if wanted.insert(p.id, (*track, p)).is_some() {
                return false;
            }
        }
        if selected.iter().all(|&(track, p)| self.still_on(track, p)) {
            return true;
        }
        let tracks: HashSet<_> = selected.iter().map(|&(track, _)| track).collect();
        for track in tracks {
            let Some(on) = self.tracks.get(track) else {
                return false;
            };
            for p in &on.placements {
                if let Some(expected) = wanted.remove(&p.id)
                    && expected != (track, p)
                {
                    return false;
                }
            }
        }
        wanted.is_empty()
    }

    pub(super) fn source_ids(&self, (track, p): (usize, Placement)) -> Option<(Id, Id, Quarters)> {
        let clip = self.clips.get(p.clip as usize)?;
        Some((self.tracks.get(track)?.id, clip.id, clip.length))
    }

    /// Two clips that play alike need not be the same selection.
    fn still_on(&self, track: usize, p: Placement) -> bool {
        let Some(on) = self.tracks.get(track) else {
            return false;
        };
        let placed = &on.placements;
        placed
            .binary_search_by_key(&p.at, |old| old.at)
            .is_ok_and(|i| placed[i].id == p.id && placed[i] == p)
    }

    /// A split can put back more than it takes off. Require every source
    /// and every result, with the exact identities shown in the preview.
    pub(super) fn replace_selected(
        &mut self,
        remove: &[(usize, Placement)],
        add: &[(usize, Placement)],
    ) -> bool {
        let before = self.tracks.clone();
        if self.take_off(remove) != remove.len()
            || self.place_many(add) != Some(add.len())
            || !add.iter().all(|&(track, p)| self.still_on(track, p))
        {
            self.tracks = before;
            return false;
        }
        true
    }

    pub(in crate::edit) fn place(
        &mut self,
        remove: &[(usize, Placement)],
        add: &[(usize, Placement)],
    ) {
        // A move or a resize is one gesture. Keep the shared tracks until
        // every destination fits, including the pieces left by a cut.
        let before = (!remove.is_empty()).then(|| self.tracks.clone());
        let removed = self.take_off(remove);
        // A delete or a paired move applies to the entire selection.
        // Unequal batches can still make independent additions.
        if (add.is_empty() || add.len() == remove.len())
            && removed != remove.len()
            && let Some(tracks) = before
        {
            self.tracks = tracks;
            return;
        }
        let accepted = if add.len() > 1
            && let Some(count) = self.place_many(add)
        {
            count
        } else {
            // One addition needs no index. This also works on a damaged
            // track where several placements can have the same start.
            let mut count = 0;
            for &(track, placed) in add {
                if self.put_clip(track, placed).is_ok() {
                    count += 1;
                }
            }
            count
        };
        if let Some(tracks) = before
            && removed > 0
            && accepted != add.len()
        {
            self.tracks = tracks;
        }
    }

    fn take_off(&mut self, remove: &[(usize, Placement)]) -> usize {
        let mut removed = 0;
        let mut ordered: Vec<_> = remove.iter().collect();
        ordered.sort_unstable_by_key(|(track, placed)| (*track, placed.at));
        for gone in ordered.chunk_by(|a, b| a.0 == b.0) {
            let track = gone[0].0;
            // Equality compares the music. A paste can put the same
            // music back at this beat with a different identity.
            let matches = |p: &Placement| {
                let first = gone.partition_point(|(_, old)| old.at < p.at);
                gone[first..]
                    .iter()
                    .take_while(|(_, old)| old.at == p.at)
                    .any(|(_, old)| old.id == p.id && old == p)
            };
            if self
                .tracks
                .get(track)
                .is_some_and(|t| t.placements.iter().any(matches))
            {
                let placements = &mut self.tracks[track].placements;
                let was = placements.len();
                placements.retain(|p| !matches(p));
                removed += was - placements.len();
            }
        }
        removed
    }

    pub(super) fn through(&self, track: usize, new: Placement) -> Result<Quarters, OutOfRange> {
        let clip = self.clips.get(new.clip as usize).ok_or(OutOfRange)?;
        if track >= self.tracks.len()
            || new.at < Quarters::ZERO
            || new.length <= Quarters::ZERO
            || new.offset < Quarters::ZERO
            || new.offset >= clip.length
            || !self.rolls_fit(&new)
        {
            return Err(OutOfRange);
        }
        new.at.plus(new.length)
    }

    /// An earlier start can cover several clips. Only the one it lands
    /// inside can have a piece left, and that piece must still fit.
    pub(super) fn check_left(&self, add: &[(usize, Placement)]) -> Result<(), OutOfRange> {
        let mut order = HashMap::new();
        for &(track, new) in add {
            let placed = order
                .entry(track)
                .or_insert_with(|| Placement::in_time(&self.tracks[track].placements));
            let before = placed.partition_point(|p| p.at < new.at);
            if let Some(&old) = placed[..before].last()
                && old.at.plus(old.length)? > new.at
            {
                left_of(old, new.at)?;
            }
        }
        Ok(())
    }

    /// Whatever survives a cut keeps playing from the same place in the clip.
    fn remains(
        &self,
        old: Placement,
        at: Quarters,
        end: Quarters,
        left: &mut Vec<Placement>,
    ) -> Result<(), OutOfRange> {
        let old_end = old.at.plus(old.length)?;
        if old_end <= at || old.at >= end {
            left.push(old);
            return Ok(());
        }
        if old.at < at {
            left.push(left_of(old, at)?);
        }
        if old_end > end {
            let length = old_end.minus(end)?;
            end.plus(length)?;
            let gone = end.minus(old.at)?;
            let clip = self.clips.get(old.clip as usize).ok_or(OutOfRange)?;
            // If there is a piece before the cut, that one keeps the id.
            let id = if old.at < at { Id::new() } else { old.id };
            left.push(Placement {
                at: end,
                length,
                ..self.shifted(old, gone, clip.length, id)?
            });
        }
        Ok(())
    }

    pub(in crate::edit) fn put_clip(
        &mut self,
        track: usize,
        mut new: Placement,
    ) -> Result<(), OutOfRange> {
        let end = self.through(track, new)?;
        let mut placed = self.tracks.iter().flat_map(|track| &track.placements);
        if placed.any(|placed| placed.id == new.id) {
            new.id = Id::new();
        }
        let mut left = Vec::with_capacity(self.tracks[track].placements.len() + 1);
        for &old in &self.tracks[track].placements {
            self.remains(old, new.at, end, &mut left)?;
        }
        left.push(new);
        left.sort_by_key(|placed| placed.at);
        self.tracks[track].placements = left;
        Ok(())
    }

    /// Index each affected track once. For each addition only the placement
    /// just before it and those beginning under it can be cut. Nothing is
    /// written back until we know the tracks can be indexed this way.
    /// Count accepted additions even if a later one covers them.
    fn place_many(&mut self, add: &[(usize, Placement)]) -> Option<usize> {
        let mut accepted = 0;
        let mut taken = HashSet::new();
        for old in self.tracks.iter().flat_map(|t| &t.placements) {
            if !taken.insert(old.id) {
                return None;
            }
        }
        let mut tracks = HashMap::new();
        let mut covered = Vec::new();
        let mut left = Vec::new();
        'addition: for &(track, mut new) in add {
            let Ok(end) = self.through(track, new) else {
                continue;
            };
            let line = match tracks.entry(track) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(line(&self.tracks[track].placements)?),
            };
            let mut from = new.at;
            if let Some((_, old)) = line.range(..new.at).next_back()
                && old.at.plus(old.length).ok()? > new.at
            {
                from = old.at;
            }

            // Even the last subtraction or offset can fail. Leave out that
            // entire addition without losing anything it would have covered.
            covered.clear();
            left.clear();
            for &old in line.range(from..end).map(|(_, old)| old) {
                if self.remains(old, new.at, end, &mut left).is_err() {
                    continue 'addition;
                }
                covered.push((old.at, old.id));
            }

            // A copy gets a fresh id even if it covers its own original.
            if taken.contains(&new.id) {
                new.id = Id::new();
            }
            for &(at, id) in &covered {
                line.remove(&at);
                taken.remove(&id);
            }
            for placed in left.iter().copied().chain([new]) {
                taken.insert(placed.id);
                line.insert(placed.at, placed);
            }
            accepted += 1;
        }
        for (track, line) in tracks {
            let current = &self.tracks[track].placements;
            if current.len() != line.len()
                || current
                    .iter()
                    .zip(line.values())
                    .any(|(a, b)| a.id != b.id || a != b)
            {
                self.tracks[track].placements = line.into_values().collect();
            }
        }
        Some(accepted)
    }
}

/// Only a line of non-overlapping placements has one entry per start.
fn line(placed: &[Placement]) -> Option<BTreeMap<Quarters, Placement>> {
    let line: BTreeMap<_, _> = placed.iter().map(|p| (p.at, *p)).collect();
    if line.len() != placed.len() {
        return None;
    }
    let mut end = Quarters::ZERO;
    for p in line.values() {
        if p.at < end || p.length <= Quarters::ZERO {
            return None;
        }
        end = p.at.plus(p.length).ok()?;
    }
    Some(line)
}
