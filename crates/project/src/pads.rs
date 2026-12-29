//! The sound clips of a bank, on the same tracks as their phrase.
//! Silent tracks cost one entry per bank, never one per pad.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use model::{Action, ClipId, Scene};
use serde::{Deserialize, Serialize};
use timing::Quarters;

use crate::{Does, Id, Part, Project, document::Unknown};

/// One set of hits. Play only one at a time through its tracks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PadBank {
    pub id: Id,
    pub name: String,
    pub pads: Vec<Pad>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Part for PadBank {
    type Made = ();
}

/// One hit and its duration, including any rest at the end.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pad {
    pub id: Id,
    #[serde(with = "crate::beats")]
    pub length: Quarters,
    pub sounds: Vec<PadSound>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

/// The clip that plays on a track.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PadSound {
    pub track: Id,
    pub clip: Id,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl PadBank {
    pub const MOST: usize = 128;

    pub(crate) fn valid(&self, tracks: &HashMap<Id, u32>, clips: &HashMap<Id, u32>) -> bool {
        let valid = |pad: &Pad| {
            let mut seen = HashSet::new();
            model::Clip::long_enough(pad.length)
                && pad.sounds.iter().all(|sound| {
                    seen.insert(sound.track)
                        && tracks.contains_key(&sound.track)
                        && clips.contains_key(&sound.clip)
                })
        };
        self.pads.len() <= Self::MOST
            && self.pads.iter().any(|pad| !pad.sounds.is_empty())
            && self.pads.iter().all(valid)
    }

    pub(crate) fn ids_mut(&mut self) -> impl Iterator<Item = &mut Id> {
        std::iter::once(&mut self.id).chain(self.pads.iter_mut().map(|pad| &mut pad.id))
    }
}

/// The short list of tracks to change for each hit in a prepared song.
/// Only the requested hit is expanded into the full width of the mixer.
#[derive(Clone, Debug, Default)]
pub struct Pads {
    tracks: usize,
    hits: HashMap<Id, Hit>,
}

#[derive(Clone, Debug)]
struct Hit {
    length: Quarters,
    group: Arc<[usize]>,
    sounds: Vec<(usize, ClipId)>,
}

impl Pads {
    /// The action at the start, and how long before its stop.
    #[must_use]
    pub fn hit(&self, id: Id) -> Option<(Scene, Quarters)> {
        let hit = self.hits.get(&id)?;
        let mut row = vec![Action::Leave; self.tracks];
        for &track in &*hit.group {
            row[track] = Action::Stop;
        }
        for &(track, clip) in &hit.sounds {
            row[track] = Action::Launch(clip);
        }
        Some((Scene(row), hit.length))
    }

    /// The clips to prepare, including pads that haven't been hit yet.
    pub fn clips(&self) -> impl Iterator<Item = ClipId> + '_ {
        self.pairs().map(|(_, clip)| clip)
    }

    pub(crate) fn pairs(&self) -> impl Iterator<Item = (usize, ClipId)> + '_ {
        self.hits
            .values()
            .flat_map(|hit| hit.sounds.iter().copied())
    }
}

impl Project {
    /// Prepare for a performance. A broken bank is never partly active.
    #[must_use]
    pub fn pads(&self) -> Pads {
        let mut ready = Pads {
            tracks: self.tracks.len(),
            ..Pads::default()
        };
        if self.banks.is_empty() {
            return ready;
        }
        let tracks: HashMap<_, _> = self.tracks.iter().map(|t| t.id).zip(0_u32..).collect();
        let clips: HashMap<_, _> = self.clips.iter().map(|c| c.id).zip(0_u32..).collect();
        for bank in &self.banks {
            if !bank.valid(&tracks, &clips) {
                continue;
            }
            let group = bank.pads.iter().flat_map(|pad| &pad.sounds);
            let mut group: Vec<_> = group.map(|s| tracks[&s.track] as usize).collect();
            group.sort_unstable();
            group.dedup();
            let group: Arc<[_]> = group.into();
            for pad in &bank.pads {
                let sounds = pad
                    .sounds
                    .iter()
                    .map(|s| (tracks[&s.track] as usize, ClipId::new(clips[&s.clip])));
                ready.hits.insert(
                    pad.id,
                    Hit {
                        length: pad.length,
                        group: Arc::clone(&group),
                        sounds: sounds.collect(),
                    },
                );
            }
        }
        ready
    }

    /// Look up a pad in the order the musician sees.
    #[must_use]
    pub fn pad_position(&self, id: Id) -> Option<(usize, usize)> {
        self.banks.iter().enumerate().find_map(|(index, bank)| {
            bank.pads
                .iter()
                .position(|p| p.id == id)
                .map(|i| (index, i))
        })
    }

    pub(crate) fn remove_bank(&mut self, id: Id) {
        if let Some(at) = self.banks.iter().position(|bank| bank.id == id) {
            let gone = self.banks.remove(at);
            let gone: HashSet<_> = gone.pads.iter().map(|pad| pad.id).collect();
            self.remap(|does| match does {
                Does::Hit(pad) if gone.contains(&pad) => None,
                _ => Some(does),
            });
        }
    }

    pub(crate) fn remove_pad_track(&mut self, id: Id) {
        for index in (0..self.banks.len()).rev() {
            let bank = &self.banks[index];
            if !bank
                .pads
                .iter()
                .flat_map(|p| &p.sounds)
                .any(|s| s.track == id)
            {
                continue;
            }
            let bank = &mut self.banks[index];
            for pad in &mut bank.pads {
                pad.sounds.retain(|s| s.track != id);
            }
            if bank.pads.iter().all(|p| p.sounds.is_empty()) {
                let empty = bank.id;
                self.remove_bank(empty);
            }
        }
    }
}
