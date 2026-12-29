//! One gesture edits the list of picks and every affected clip at once.
//! Source numbers are local to a clip. Group membership never is.

mod cuts;
mod transitions;

use std::collections::HashMap;

use crate::{
    BeatMap, Clip, Comp, Edit, Id, List, Project, Sound, TempoPoint, edit::expansion::Expansion,
};
use timing::{Quarters, TempoMap};

const SELECT: &str = "Select a clip with take lanes";
const JOIN: &str = "Choose a join between two phrases";
const LINK: &str = "Link recordings with the same clock, lanes and choices";
const COVER: &str = "Keep the phrase inside the recorded part of the pass";
const BUDGET: &str = "This change would copy too many phrases";
const STALE: &str = "The take lanes have changed. Select the phrase again";
const RANGE: &str = "Choose a shorter phrase";
const SAME: &str = "This phrase is already selected";

/// One change, in source clip beats. Fades count frames on the
/// output. A slip is in native file frames, positive for later sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeEdit {
    Pick {
        pass: u64,
        start: Quarters,
        end: Quarters,
    },
    Move {
        join: Quarters,
        to: Quarters,
    },
    Slip {
        at: Quarters,
        frames: i64,
    },
    Fade {
        join: Quarters,
        frames: u64,
    },
    Link {
        other: Id,
    },
    Unlink,
}

impl TakeEdit {
    const fn name(self) -> &'static str {
        match self {
            Self::Pick { .. } => "Pick phrase",
            Self::Move { .. } => "Move join",
            Self::Slip { .. } => "Slip phrase",
            Self::Fade { frames: 0, .. } => "Remove crossfade",
            Self::Fade { .. } => "Crossfade phrases",
            Self::Link { .. } => "Link microphones",
            Self::Unlink => "Unlink microphone",
        }
    }
}

/// Keep shared versions of the sources. The song can change between
/// the start of a listen and the decision to keep it.
#[derive(Clone, Debug, PartialEq)]
pub struct CompPlan {
    pub(super) name: &'static str,
    was: List<Comp>,
    before: List<Clip>,
    files: List<Sound>,
    maps: List<BeatMap>,
    speed: Quarters,
    tempos: Vec<TempoPoint>,
    after: List<Clip>,
    comps: List<Comp>,
}

impl CompPlan {
    pub(super) fn apply(&self, project: &mut Project) -> Result<(), &'static str> {
        if self.was != project.comps
            || !self.before.are_still(&project.clips)
            || self.files != project.sounds
            || self.maps != project.maps
            || self.speed != project.speed
            || self.tempos != project.tempos
        {
            return Err(STALE);
        }
        project.clips.clone_from(&self.after);
        project.comps.clone_from(&self.comps);
        Ok(())
    }
}

struct Clock<'a> {
    project: &'a Project,
    origin: Quarters,
    tempo: TempoMap,
}

impl Project {
    /// Prepare one choice for all linked voices. The origin is the
    /// beat of the song corresponding to zero in the source clip.
    ///
    /// # Errors
    /// A pass may not cover the interval, the join may not have
    /// enough room or the microphones may not share a clock.
    pub fn comp_edit(
        &self,
        clip: Id,
        origin: Quarters,
        rate: u32,
        change: TakeEdit,
    ) -> Result<Edit, &'static str> {
        let selected = self.comp_at(clip)?;
        self.check_comps()?;
        let mut next = self.clone();
        match change {
            TakeEdit::Link { other } => next.link(selected, other)?,
            TakeEdit::Unlink => next.unlink(selected, clip)?,
            _ => {
                let tempo = self.pulse(rate).map_err(|_| RANGE)?.tempo;
                let clock = Clock {
                    project: self,
                    origin,
                    tempo,
                };
                next.write_phrases(selected, &clock, change)?;
            }
        }
        next.check_comps()?;
        Ok(Edit::Comp(Box::new(CompPlan {
            name: change.name(),
            was: self.comps.clone(),
            before: self.clips.clone(),
            files: self.sounds.clone(),
            maps: self.maps.clone(),
            speed: self.speed,
            tempos: self.tempos.clone(),
            after: next.clips,
            comps: next.comps,
        })))
    }

    fn comp_at(&self, id: Id) -> Result<usize, &'static str> {
        self.comps
            .iter()
            .position(|c| c.member(id).is_some())
            .ok_or(SELECT)
    }

    fn link(&mut self, at: usize, id: Id) -> Result<(), &'static str> {
        let second = self.comp_at(id)?;
        let a = &self.comps[at];
        let b = &self.comps[second];
        if at == second || a.length != b.length || a.picks != b.picks || !b.unknown.is_empty() {
            return Err(LINK);
        }
        let other = b.members.clone();
        self.comps[at].members.extend(other);
        self.comps.remove(second);
        self.check_comps().map_err(|_| LINK)
    }

    fn unlink(&mut self, index: usize, id: Id) -> Result<(), &'static str> {
        let comp = &mut self.comps[index];
        if comp.members.len() < 2 {
            return Err("This microphone is already independent");
        }
        let at = comp
            .members
            .iter()
            .position(|m| m.clip == id)
            .ok_or(SELECT)?;
        let own = Comp {
            length: comp.length,
            picks: comp.picks.clone(),
            members: vec![comp.members.remove(at)],
            unknown: comp.unknown.clone(),
            ..Comp::default()
        };
        self.comps.push(own);
        Ok(())
    }

    fn write_phrases(
        &mut self,
        index: usize,
        clock: &Clock<'_>,
        change: TakeEdit,
    ) -> Result<(), &'static str> {
        let comp = &clock.project.comps[index];
        let order = comp.order(change)?;
        let clips: HashMap<_, _> = self
            .clips
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id, i))
            .collect();
        let mut budget = Expansion::default();
        budget
            .spend(order.len().saturating_mul(comp.members.len()))
            .map_err(|_| BUDGET)?;
        for member in &comp.members {
            let i = *clips.get(&member.clip).ok_or(SELECT)?;
            budget.clip(&self.clips[i]).map_err(|_| BUDGET)?;
            let target = &mut self.clips[i];
            clock.write(target, comp, member, &order, change, &mut budget)?;
            target.number_new().map_err(|_| BUDGET)?;
        }
        self.comps[index].picks = order.into_iter().map(|item| item.pick).collect();
        Ok(())
    }
}
