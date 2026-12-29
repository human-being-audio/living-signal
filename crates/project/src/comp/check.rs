//! Check all references before a group can direct edits on a clip.
//! Recheck after ordinary clip edits so a removed cut or changed
//! time on one microphone can never leave a lying set of picks.

use std::collections::{HashMap, HashSet};

use timing::Quarters;

use crate::{
    Clip, Comp, Cut, Exact, Id, Project, Reading, Sound, TakeLane, TakeLanes, anchors::Maps,
    edit::expansion::Expansion,
};

const INVALID: &str = "Check the passes and the timing of the clips in Take lanes";

#[derive(Default)]
pub(crate) struct Checked {
    taken: HashSet<Id>,
    budget: Expansion,
}

impl Checked {
    pub(crate) fn include<'c, 's>(
        &mut self,
        comp: &Comp,
        clip: &impl Fn(Id) -> Option<&'c Clip>,
        file: &impl Fn(Id) -> Option<&'s Sound>,
        clocks: &Maps,
    ) -> bool {
        let Some(first) = comp.members.first() else {
            return false;
        };
        let Some(reference) = clip(first.clip) else {
            return false;
        };
        let count = comp.members.len().saturating_mul(comp.picks.len());
        if self.budget.spend(count).is_err()
            || comp.picks.first().is_none_or(|p| p.at != Quarters::ZERO)
            || comp.picks.last().is_none_or(|p| p.at >= comp.length)
            || comp.picks.windows(2).any(|pair| pair[0].at >= pair[1].at)
        {
            return false;
        }
        let mut here = HashSet::new();
        for member in &comp.members {
            if self.budget.spend(member.lanes.len()).is_err()
                || self.taken.contains(&member.clip)
                || !here.insert(member.clip)
                || !member.valid(comp.length, file)
            {
                return false;
            }
            let Some(voice) = clip(member.clip) else {
                return false;
            };
            if !comp.matches(member, voice, clocks) {
                return false;
            }
            if member.clip != first.clip
                && (!member.synchronous(first, file)
                    || !voice
                        .sounds
                        .iter()
                        .zip(&reference.sounds)
                        .all(|(a, b)| together(a, b)))
            {
                return false;
            }
        }
        self.taken.extend(here);
        true
    }
}

impl TakeLane {
    fn holds(&self, reading: &Reading, clocks: &Maps) -> bool {
        if self.sound != reading.sound {
            return false;
        }
        // Lane cuts always have an explicit end. Monotonicity makes
        // the two exact boundaries sufficient even in reverse.
        let Some(end) = reading.to else { return false };
        let frame = |at: Exact| match reading.map {
            None => Some(at.beat()),
            Some(id) => clocks.get(&id)?.frame_at(at.beat()),
        };
        reading.from < end
            && frame(reading.from).is_some_and(|f| Exact::whole(self.from).beat() <= f)
            && frame(end).is_some_and(|f| f <= Exact::whole(self.to).beat())
    }
}

impl Comp {
    pub(crate) fn matches(&self, member: &TakeLanes, clip: &Clip, clocks: &Maps) -> bool {
        if clip.length < self.length || clip.sounds.len() != self.picks.len() {
            return false;
        }
        let mut previous: Option<&TakeLane> = None;
        for (i, pick) in self.picks.iter().enumerate() {
            let Some(lane) = member.pass(pick.pass) else {
                return false;
            };
            let end = self.picks.get(i + 1).map_or(self.length, |pick| pick.at);
            let cut = &clip.sounds[i];
            if cut.at != pick.at
                || pick.at < lane.at
                || lane.end < end
                || !lane.holds(&cut.reading, clocks)
                || cut.crossfade.as_ref().is_some_and(|join| {
                    previous.is_none_or(|old| !old.holds(&join.reading, clocks))
                })
            {
                return false;
            }
            previous = Some(lane);
        }
        true
    }
}

impl TakeLanes {
    fn valid<'s>(&self, length: Quarters, file: &impl Fn(Id) -> Option<&'s Sound>) -> bool {
        self.lanes.len() >= 2
            && self
                .lanes
                .windows(2)
                .all(|lanes| lanes[0].pass < lanes[1].pass)
            && self.lanes.iter().all(|lane| {
                lane.at >= Quarters::ZERO
                    && lane.at < lane.end
                    && lane.end <= length
                    && lane.from < lane.to
                    && file(lane.sound).is_some_and(|sound| {
                        sound.rate > 0 && sound.recorded.is_some() && lane.to <= sound.frames
                    })
            })
    }

    fn synchronous<'s>(&self, other: &Self, file: &impl Fn(Id) -> Option<&'s Sound>) -> bool {
        self.lanes.len() == other.lanes.len()
            && self.lanes.iter().zip(&other.lanes).all(|(a, b)| {
                let (Some(left), Some(right)) = (file(a.sound), file(b.sound)) else {
                    return false;
                };
                (a.pass, a.at, a.end, a.from) == (b.pass, b.at, b.end, b.from)
                    && left.rate == right.rate
                    && left.recorded == right.recorded
            })
    }
}

fn together(a: &Cut, b: &Cut) -> bool {
    a.offset == b.offset
        && a.length == b.length
        && a.reading.aligned(&b.reading)
        && match (&a.crossfade, &b.crossfade) {
            (None, None) => true,
            (Some(left), Some(right)) => {
                left.before == right.before && left.reading.aligned(&right.reading)
            }
            _ => false,
        }
}

impl Project {
    pub(crate) fn check_comps(&self) -> Result<(), &'static str> {
        if self.comps.is_empty() {
            return Ok(());
        }
        let clocks = crate::anchors::index(&self.maps);
        let file = self.sound_index();
        let clips: HashMap<_, _> = self.clips.iter().map(|c| (c.id, c)).collect();
        let mut checked = Checked::default();
        for comp in &self.comps {
            if !checked.include(comp, &|id| clips.get(&id).copied(), &file, &clocks) {
                return Err(INVALID);
            }
        }
        Ok(())
    }
}
