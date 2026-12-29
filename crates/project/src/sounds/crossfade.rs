//! A crossfade belongs to the incoming cut. It still contains both
//! readings when the preceding occurrence has been cropped away.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use timing::Quarters;

use super::{Exact, Reading, Sound, Unknown};
use crate::{beats, edit::expansion::Expansion};

/// The other half of the incoming fade in. The time between the two
/// beginnings is in beats.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crossfade {
    /// What fades out.
    pub reading: Reading,
    /// How much earlier than the incoming cut it began.
    #[serde(with = "beats")]
    pub before: Quarters,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Crossfade {
    pub(crate) fn resolve(
        &self,
        sound: &Sound,
        rate: u32,
        maps: &crate::anchors::Maps,
    ) -> Option<model::Crossfade> {
        if self.before < Quarters::ZERO
            || (self.reading.map.is_none() && self.reading.from >= Exact::whole(sound.frames))
        {
            return None;
        }
        let (from, window, follow) = self.reading.prepare(sound, rate, maps)?;
        Some(model::Crossfade {
            sound: sound.id.get(),
            from,
            window,
            follow,
            before: self.before,
        })
    }

    pub(crate) fn packed(&self) -> Option<Arc<str>> {
        serde_json::to_string(self).ok().map(Arc::from)
    }

    pub(crate) fn charge(&self, budget: &mut Expansion) -> Result<(), timing::OutOfRange> {
        budget.spend(1)?;
        budget.fields(&self.unknown)?;
        self.reading.charge(budget)
    }

    pub(crate) fn unpack(
        text: &str,
        before: Quarters,
        budget: &mut Expansion,
    ) -> Result<Box<Self>, &'static str> {
        let limit = crate::fields::LIMIT;
        budget.spend(text.len().div_ceil(64)).map_err(|_| limit)?;
        crate::json::check_names(text)?;
        let mut other: Box<Self> =
            serde_json::from_str(text).map_err(|_| "The crossfade in this take cannot be read.")?;
        other.charge(budget).map_err(|_| limit)?;
        // Capture can correct the origins independently at a loop return.
        other.before = before;
        Ok(other)
    }
}
