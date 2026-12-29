//! A take group makes the same choice at the same cut on each microphone.
//! The two recordings can have different file identities.

use std::collections::BTreeSet;

use super::{Anchor, BeatMap, Clip, HashMap, HashSet, List, MISSING, Project, Side, Snapshot};
use crate::{Exact, Reading};

impl Project {
    pub(super) fn shared_sides(
        &self,
        target: Side,
        reading: &Reading,
    ) -> Result<(Vec<Side>, Vec<Side>), &'static str> {
        let clip = target.clip;
        let mut members = HashSet::new();
        if let Some((group, _)) = self.take_lanes(self.clips[clip].id) {
            members.extend(group.members.iter().map(|m| m.clip));
            members.remove(&self.clips[clip].id);
        }
        let neighbour = target.neighbour(&self.clips)?;
        let mut shared = Vec::new();
        let mut single = Vec::new();
        for side in super::sides(&self.clips) {
            let other = side.read(&self.clips).ok_or(MISSING)?;
            if other.map != reading.map {
                continue;
            }
            // Compare the corresponding side on the selected microphone.
            // It may use a separate file for every pass.
            let member = side.clip == clip || members.contains(&self.clips[side.clip].id);
            let here = Side { clip, ..side };
            let same = member && here.read(&self.clips).ok_or(MISSING)?.sound == reading.sound;
            if reading.map.is_some() || same {
                shared.push(side);
                if member && (here == target || neighbour == Some(here)) {
                    single.push(side);
                }
            }
        }
        Ok((shared, single))
    }

    pub(super) fn common_frames(
        &self,
        clip: usize,
        frames: u64,
        shared: &[Side],
    ) -> Result<u64, &'static str> {
        let mut others = shared.iter().filter(|s| s.clip != clip).peekable();
        if others.peek().is_none() {
            return Ok(frames);
        }
        let file = self.sound_index();
        others.try_fold(frames, |end, side| {
            let sound = side.read(&self.clips).ok_or(MISSING)?.sound;
            Ok(end.min(file(sound).ok_or(MISSING)?.frames))
        })
    }

    /// Keep a straight line. Suggest extra handles only where a pass
    /// boundary can be represented without moving a single sample.
    pub(super) fn pin_passes(&self, target: Side, map: &mut BeatMap) -> Result<(), &'static str> {
        let Some((group, member)) = self.take_lanes(self.clips[target.clip].id) else {
            return Ok(());
        };
        let sound = target.read(&self.clips).ok_or(MISSING)?.sound;
        let clock = map.clock().ok_or(super::RANGE)?;
        let last = map.points.last().ok_or(super::RANGE)?.frame;
        let mut edges = BTreeSet::new();
        for (i, lane) in member
            .lanes
            .iter()
            .enumerate()
            .filter(|(_, l)| l.sound == sound)
        {
            let end = group.members.iter().try_fold(lane.to, |end, m| {
                Ok(end.min(m.lanes.get(i).ok_or(MISSING)?.to))
            })?;
            for frame in [lane.from, end] {
                if frame > 0 && frame < last && edges.len() < timing::BeatMap::MOST - 2 {
                    edges.insert(frame);
                }
            }
        }
        for frame in edges {
            if let Some(beat) = clock.beat_at(Exact::whole(frame).beat())
                && beat.ratio().1 <= 65_536
            {
                map.points.push(Anchor::new(beat, frame));
            }
        }
        map.points.sort_unstable_by_key(|a| a.frame);
        Ok(())
    }
}

impl Snapshot {
    /// Give the player a chance to correct the draft before closing it.
    pub(super) fn check_passes(
        &self,
        clips: &List<Clip>,
        maps: &List<BeatMap>,
    ) -> Result<(), &'static str> {
        if self.comps.is_empty() {
            return Ok(());
        }
        let clocks = crate::anchors::index(maps);
        let find: HashMap<_, _> = clips.iter().map(|c| (c.id, c)).collect();
        for comp in &self.comps {
            for member in &comp.members {
                let clip = find.get(&member.clip).ok_or(MISSING)?;
                if !comp.matches(member, clip, &clocks) {
                    return Err("Keep each phrase inside its recorded pass");
                }
            }
        }
        Ok(())
    }
}
