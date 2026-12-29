//! Turn only the new tape intervals in the compact passes into lanes.
//! The rest of the Arrangement may be many hours long.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use timing::{OutOfRange, Quarters, TempoMap};

use super::{Expansion, Pass, Placed};
use crate::{Clip, Comp, Exact, Id, Pick, Project, Recorded, TakeLane, TakeLanes};

const LARGE: &str = "There are too many phrases. Capture a numbered pass";
const DIFFERENT: &str = "The passes no longer fit this recording. Capture a numbered pass";

#[derive(Debug)]
struct Piece {
    pass: u64,
    tape: Id,
    at: Quarters,
    end: Quarters,
    from: i64,
    to: i64,
}

#[derive(Debug)]
struct Group {
    track: Id,
    at: Quarters,
    length: Quarters,
    pass: u64,
    parts: Vec<Piece>,
}

/// The passages that can be placed under the usual Capture, before
/// private WAVs replace the tapes. A pass without a matching clip
/// must stay available for individual Capture.
#[derive(Debug, Default)]
pub struct LanePlan {
    groups: Vec<Group>,
    separate: bool,
}

impl LanePlan {
    /// Collect the intervals on this take's clock. The track nudge
    /// has already been taken off on each turn of the loop.
    ///
    /// # Errors
    /// The saved changes need more work than a single edit, or the
    /// recorded bounds cannot be represented on this clock.
    pub fn prepare(
        passes: &[Pass],
        chosen: u64,
        tapes: &BTreeSet<Id>,
        clock: &TempoMap,
    ) -> Result<Self, &'static str> {
        let mut budget = Expansion::default();
        let mut tracks = BTreeMap::<Id, Vec<Piece>>::new();
        let mut plan = Self::default();
        let mut seen = HashSet::new();
        for pass in passes {
            if !seen.insert(pass.number) {
                return Err(DIFFERENT);
            }
            let clips: HashMap<_, _> = pass.clips.iter().map(|clip| (clip.id, clip)).collect();
            for (&track, line) in &pass.after.tracks {
                for p in &line.new {
                    let Some(clip) = clips.get(&p.clip) else {
                        continue;
                    };
                    budget.spend(1 + clip.sounds.len()).map_err(|_| LARGE)?;
                    if !clip.sounds.iter().any(|c| tapes.contains(&c.reading.sound)) {
                        continue;
                    }
                    let Some(piece) =
                        Piece::of(pass.number, p, clip, clock).map_err(|_| DIFFERENT)?
                    else {
                        plan.separate = true;
                        continue;
                    };
                    tracks.entry(track).or_default().push(piece);
                }
            }
        }
        for (track, pieces) in tracks {
            plan.collect(track, &pieces, chosen, clock, &mut budget)
                .map_err(|_| LARGE)?;
        }
        Ok(plan)
    }

    fn collect(
        &mut self,
        track: Id,
        pieces: &[Piece],
        chosen: u64,
        clock: &TempoMap,
        budget: &mut Expansion,
    ) -> Result<(), OutOfRange> {
        let mut used = HashSet::new();
        for selected in pieces.iter().filter(|p| p.pass == chosen) {
            budget.spend(pieces.len())?;
            let mut parts = vec![];
            let mut seen = HashSet::new();
            for (i, p) in pieces.iter().enumerate() {
                if let Some(part) = p.beside(selected, clock)? {
                    if !seen.insert(part.pass) {
                        // Several punches on the same turn need their
                        // own placements. Never pick one arbitrarily.
                        self.separate = true;
                        parts.clear();
                        break;
                    }
                    parts.push(part);
                    used.insert(i);
                }
            }
            if parts.len() > 1 {
                parts.sort_unstable_by_key(|p| p.pass);
                self.groups.push(Group {
                    track,
                    at: selected.at,
                    length: selected.end.minus(selected.at)?,
                    pass: chosen,
                    parts,
                });
            }
        }
        self.separate |= used.len() != pieces.len();
        Ok(())
    }

    /// Needs of unused lanes as well as the initial choice.
    pub fn intervals(&self) -> impl Iterator<Item = (Id, Id, (i64, i64))> + '_ {
        self.groups.iter().flat_map(|group| {
            group
                .parts
                .iter()
                .map(|p| (group.track, p.tape, (p.from, p.to)))
        })
    }

    /// Some recordings still need their own place in the song.
    #[must_use]
    pub const fn separate(&self) -> bool {
        self.separate
    }

    /// Add the alternatives to the clips made by this Capture. Either
    /// all the microphone files can be matched or the song stays put.
    ///
    /// # Errors
    /// A file or placement is absent, or a group would be ambiguous.
    pub fn install(
        &self,
        project: &mut Project,
        recorded: &HashMap<u64, Recorded>,
    ) -> Result<(), &'static str> {
        if self.groups.is_empty() {
            return Ok(());
        }
        let mut next = project.clone();
        let mut known: HashSet<_> = next.sounds.iter().map(|s| s.id).collect();
        let mut at = BTreeMap::new();
        for track in &project.tracks {
            for p in &track.placements {
                at.insert((track.id, p.at), p);
            }
        }
        for group in &self.groups {
            let p = at.get(&(group.track, group.at)).ok_or(DIFFERENT)?;
            let clip = project.clips.get(p.clip as usize).ok_or(DIFFERENT)?;
            if p.offset != Quarters::ZERO || p.length < group.length {
                return Err(DIFFERENT);
            }
            let mut member = TakeLanes {
                clip: clip.id,
                ..TakeLanes::default()
            };
            for part in &group.parts {
                let file = recorded.get(&part.tape.get()).ok_or(DIFFERENT)?;
                let lane = part.lane(file).ok_or(DIFFERENT)?;
                if part.pass == group.pass
                    && clip.sounds.first().is_none_or(|c| {
                        c.reading.from != Exact::whole(lane.from) || c.reading.sound != lane.sound
                    })
                {
                    return Err(DIFFERENT);
                }
                if known.insert(file.sound.id) {
                    next.sounds.push(file.sound.clone());
                }
                member.lanes.push(lane);
            }
            // A slower song must never spill into the following pass
            // of the same WAV.
            let selected = member.pass(group.pass).ok_or(DIFFERENT)?;
            next.clips[p.clip as usize].sounds[0].reading.to = Some(Exact::whole(selected.to));
            next.comps.push(Comp {
                length: group.length,
                picks: vec![Pick::new(Quarters::ZERO, group.pass)],
                members: vec![member],
                ..Comp::default()
            });
        }
        next.check_comps()?;
        *project = next;
        Ok(())
    }
}

impl Piece {
    fn of(
        pass: u64,
        p: &Placed,
        clip: &Clip,
        clock: &TempoMap,
    ) -> Result<Option<Self>, OutOfRange> {
        let [cut] = clip.sounds.as_slice() else {
            return Ok(None);
        };
        if p.offset != Quarters::ZERO
            || p.length > clip.length
            || cut.at != Quarters::ZERO
            || cut.offset != Quarters::ZERO
            || cut.crossfade.is_some()
            || cut.reading.map.is_some()
        {
            return Ok(None);
        }
        let from = i64::try_from(cut.reading.from.as_whole().ok_or(OutOfRange)?)
            .map_err(|_| OutOfRange)?;
        let length = cut.length.map_or(p.length, |length| length.min(p.length));
        let end = p.at.plus(length)?;
        let to = along(clock, p.at, from, end)?;
        if to <= from {
            return Ok(None);
        }
        Ok(Some(Self {
            pass,
            tape: cut.reading.sound,
            at: p.at,
            end,
            from,
            to,
        }))
    }

    fn beside(&self, selected: &Self, clock: &TempoMap) -> Result<Option<Self>, OutOfRange> {
        let start = selected.at.max(self.at);
        let end = selected.end.min(self.end);
        if start >= end {
            return Ok(None);
        }
        let from = along(clock, self.at, self.from, start)?;
        let to = along(clock, self.at, self.from, end)?;
        if to <= from {
            return Ok(None);
        }
        Ok(Some(Self {
            pass: self.pass,
            tape: self.tape,
            at: start.minus(selected.at)?,
            end: end.minus(selected.at)?,
            from,
            to,
        }))
    }

    fn lane(&self, file: &Recorded) -> Option<TakeLane> {
        let position = |n: i64| u64::try_from(n.checked_sub(file.first)?).ok();
        let from = position(self.from)?;
        let to = position(self.to)?;
        (to <= file.sound.frames && from < to).then_some(TakeLane {
            pass: self.pass,
            sound: file.sound.id,
            at: self.at,
            end: self.end,
            from,
            to,
            ..TakeLane::default()
        })
    }
}

fn along(
    clock: &TempoMap,
    origin: Quarters,
    frame: i64,
    beat: Quarters,
) -> Result<i64, OutOfRange> {
    let from = clock.frame_at(origin)?.get();
    let to = clock.frame_at(beat)?.get();
    let delta = to.checked_sub(from).ok_or(OutOfRange)?;
    frame.checked_add(delta).ok_or(OutOfRange)
}
