//! The choices shared by all recordings on one beat map. A saved
//! guide suffices for a stem even if another microphone is missing.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;
use timing::Period;

use crate::document::Unknown;

/// Each pair gives a distance from the start in listening order,
/// then a repeat distance. Both count original frames.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stretch {
    pub kind: String,
    pub version: u32,
    pub frames: u64,
    pub cents: i16,
    pub forward: Vec<[u32; 2]>,
    pub reverse: Vec<[u32; 2]>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Stretch {
    #[must_use]
    pub fn periods(frames: u64, forward: Vec<[u32; 2]>, reverse: Vec<[u32; 2]>) -> Self {
        Self {
            kind: "periods".into(),
            version: 1,
            frames,
            cents: 0,
            forward,
            reverse,
            unknown: Unknown::default(),
        }
    }

    pub(crate) fn prepare(&self, map: timing::BeatMap) -> Option<timing::BeatMap> {
        if self.kind != "periods" || self.version != 1 {
            return None;
        }
        let read = |pairs: &[[u32; 2]]| {
            (pairs.len() <= timing::BeatMap::MOST).then(|| {
                pairs
                    .iter()
                    .map(|&[at, lag]| Period { at, lag })
                    .collect::<Vec<_>>()
            })
        };
        map.with_periods(
            self.frames,
            self.cents,
            &read(&self.forward)?,
            &read(&self.reverse)?,
        )
    }
}

#[expect(
    clippy::ref_option,
    reason = "Serde passes a reference to the optional field"
)]
pub(crate) fn serialize<S: Serializer>(
    stretch: &Option<Arc<Stretch>>,
    to: S,
) -> Result<S::Ok, S::Error> {
    stretch.as_deref().serialize(to)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
    from: D,
) -> Result<Option<Arc<Stretch>>, D::Error> {
    Stretch::deserialize(from).map(Arc::new).map(Some)
}

/// A correction belongs to a single attack in the reading.
pub(crate) mod phase {
    use super::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Saved(u32, #[serde(with = "crate::beats")] timing::Quarters);

    #[expect(
        clippy::ref_option,
        reason = "Serde passes a reference to the optional field"
    )]
    pub(crate) fn serialize<S: Serializer>(
        phase: &Option<model::Phase>,
        to: S,
    ) -> Result<S::Ok, S::Error> {
        phase.map(|p| Saved(p.frame, p.shift)).serialize(to)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<Option<model::Phase>, D::Error> {
        let Saved(frame, shift) = Saved::deserialize(from)?;
        Ok(Some(model::Phase { frame, shift }))
    }
}
