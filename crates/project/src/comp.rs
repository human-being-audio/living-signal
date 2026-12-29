//! A comp shares which pass is heard. Each member clip still owns
//! its numbered cuts and the file intervals it can choose from.

pub(crate) mod check;

use serde::{Deserialize, Serialize};
use timing::Quarters;

use crate::{Id, Part, Project, Sound, beats, document::Unknown};

/// A phrase boundary, in clip beats. Pass numbers start at zero.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pick {
    #[serde(with = "beats")]
    pub at: Quarters,
    pub pass: u64,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Pick {
    #[must_use]
    pub fn new(at: Quarters, pass: u64) -> Self {
        Self {
            at,
            pass,
            unknown: Unknown::new(),
        }
    }
}

/// The interval available on one pass. Both ends on the right are
/// exclusive. Tape frames have already been translated to file frames.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TakeLane {
    pub pass: u64,
    pub sound: Id,
    #[serde(with = "beats")]
    pub at: Quarters,
    #[serde(with = "beats")]
    pub end: Quarters,
    pub from: u64,
    pub to: u64,
    #[serde(flatten)]
    pub unknown: Unknown,
}

/// All the passes for one source clip, in order of recording.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TakeLanes {
    pub clip: Id,
    pub lanes: Vec<TakeLane>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl TakeLanes {
    #[must_use]
    pub fn pass(&self, number: u64) -> Option<&TakeLane> {
        let at = self
            .lanes
            .binary_search_by_key(&number, |lane| lane.pass)
            .ok()?;
        self.lanes.get(at)
    }
}

/// One source clip or several microphones edited together.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Comp {
    pub id: Id,
    #[serde(with = "beats")]
    pub length: Quarters,
    pub picks: Vec<Pick>,
    pub members: Vec<TakeLanes>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Part for Comp {
    type Made = ();
}

impl Comp {
    /// The phrase containing this instant, up to the last frame.
    #[must_use]
    pub fn phrase(&self, beat: Quarters) -> Option<(&Pick, Quarters)> {
        if beat >= self.length {
            return None;
        }
        let past = self.picks.partition_point(|pick| pick.at <= beat);
        let at = self.picks.get(past.checked_sub(1)?)?;
        let end = self.picks.get(past).map_or(self.length, |pick| pick.at);
        Some((at, end))
    }

    #[must_use]
    pub fn member(&self, clip: Id) -> Option<&TakeLanes> {
        self.members.iter().find(|member| member.clip == clip)
    }
}

impl Project {
    /// Look up by permanent identity, including from a Launcher slot.
    #[must_use]
    pub fn take_lanes(&self, clip: Id) -> Option<(&Comp, &TakeLanes)> {
        self.comps
            .iter()
            .find_map(|comp| comp.member(clip).map(|voice| (comp, voice)))
    }

    /// Gather even the recordings which no pick currently plays. Save As
    /// copies those files without opening extra live readers.
    pub fn saved_sounds(&self) -> impl Iterator<Item = &Sound> {
        let takes = self.comps.iter().flat_map(|c| &c.members);
        let lanes = takes.flat_map(|m| &m.lanes).map(|lane| lane.sound);
        let mut files: std::collections::HashSet<_> = lanes.collect();
        files.extend(self.heard_sounds().map(|s| s.id));
        self.sounds.iter().filter(move |s| files.contains(&s.id))
    }
}
