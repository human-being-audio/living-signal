//! Beat maps are shared parts of the song. Only their checked,
//! immutable shape goes with a cut into a performance.

use std::{collections::HashMap, sync::Arc};

use model::{Follow, SoundWindow, Speed};
use serde::{Deserialize, Serialize};
use timing::Quarters;

use crate::{Exact, Id, List, Part, Project, Reading, Sound, beats, document::Unknown};

/// A boundary in the recording's own frames.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    #[serde(with = "beats")]
    pub beat: Quarters,
    pub frame: u64,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Anchor {
    #[must_use]
    pub fn new(beat: Quarters, frame: u64) -> Self {
        Self {
            beat,
            frame,
            unknown: Unknown::default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BeatMap {
    pub id: Id,
    pub rate: u32,
    pub points: Vec<Anchor>,
    #[serde(
        default,
        with = "crate::stretch",
        skip_serializing_if = "Option::is_none"
    )]
    pub stretch: Option<Arc<crate::Stretch>>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Part for BeatMap {
    type Made = Option<timing::BeatMap>;
}

impl BeatMap {
    /// Compile once per shared version, away from the audio thread.
    #[must_use]
    pub fn clock(&self) -> Option<timing::BeatMap> {
        if self.points.len() > timing::BeatMap::MOST {
            return None;
        }
        let points = self.points.iter().map(|a| timing::Anchor {
            beat: a.beat,
            frame: a.frame,
        });
        let map = timing::BeatMap::new(self.rate, points.collect())?;
        match &self.stretch {
            Some(stretch) => stretch.prepare(map),
            None => Some(map),
        }
    }
}

pub(crate) type Maps = HashMap<Id, timing::BeatMap>;

pub(crate) fn index(all: &List<BeatMap>) -> Maps {
    let mut maps = Maps::new();
    for (map, clock) in all.iter().zip(all.made(BeatMap::clock)) {
        if let Some(clock) = clock {
            maps.entry(map.id).or_insert_with(|| clock.clone());
        }
    }
    maps
}

impl Project {
    #[must_use]
    pub fn beat_map(&self, id: Id) -> Option<&BeatMap> {
        self.maps.iter().find(|map| map.id == id)
    }
}

type Prepared = (i64, Option<SoundWindow>, Option<Arc<Follow>>);

impl crate::Cut {
    /// The written offset is musical. Devices count the age of
    /// the envelope, which Capture may have put on a different beat.
    pub(crate) fn age_offset(&self) -> Option<Quarters> {
        let age = self.offset.plus(self.reading.fade_offset).ok()?;
        if self.offset < Quarters::ZERO || age < Quarters::ZERO {
            return None;
        }
        if let Some(old) = &self.crossfade {
            let old_age = age.plus(old.before).ok()?;
            if old_age < old.reading.fade_offset {
                return None;
            }
        }
        Some(age)
    }
}

impl Reading {
    pub(crate) fn prepare(&self, file: &Sound, rate: u32, maps: &Maps) -> Option<Prepared> {
        let Some(id) = self.map else {
            if self.fade_offset != Quarters::ZERO || self.phase.is_some() {
                return None;
            }
            let (from, window) = self.resolve(file, rate)?;
            return Some((from, window, None));
        };
        let map = maps.get(&id)?;
        if map.pitch().is_some_and(|(_, n)| n != file.frames)
            || self
                .phase
                .is_some_and(|phase| !map.has_attack(phase.frame, self.backwards))
        {
            return None;
        }
        if self.speed != Speed::NORMAL
            || self.advance != Exact::ZERO
            || self.limit.is_some()
            || rate == 0
            || map.rate() != file.rate
            || file.frames > timing::BeatMap::LAST_FRAME
            || map.points().last()?.frame > file.frames
        {
            return None;
        }
        let eof = Exact::whole(file.frames).beat();
        let from = self.from.beat();
        let to = match self.to {
            Some(end) => end.beat(),
            None => map.beat_at(eof)?,
        };
        let first = map.frame_at(from)?;
        let end = map.frame_at(to)?;
        if from >= to || to > timing::BeatMap::LAST_BEAT || first < Quarters::ZERO || end > eof {
            return None;
        }
        // These bounds are hints for paging only. Positions at
        // playback come from the curve, including fractional endpoints.
        let floor = |(n, d): (i128, i128)| i64::try_from(n / d).ok();
        let ceil = |(n, d): (i128, i128)| i64::try_from(n / d + i128::from(n % d != 0)).ok();
        let time = |t: Exact| t.frame(rate, 1).unwrap_or(i64::MAX);
        let window = SoundWindow {
            first: floor(first.ratio())?,
            end: ceil(end.ratio())?,
            map_rate: Some(map.rate()),
            original: None,
            reverse: self.backwards,
            gain: self.gain,
            fade_in: time(self.fade_in),
            fade_out: time(self.fade_out),
        };
        let follow = Follow {
            id: id.get(),
            map: map.clone(),
            fade_offset: self.fade_offset,
            phase: self.phase,
            from,
            to,
        };
        Some((0, Some(window), Some(Arc::new(follow))))
    }
}
