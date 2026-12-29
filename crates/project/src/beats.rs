//! Beats are written as exact fractions, like `"7/4"`. A decimal would move
//! notes.

use serde::{Deserialize, Deserializer, Serializer, de::Error};
use timing::Quarters;

pub(crate) fn serialize<S: Serializer>(beat: &Quarters, to: S) -> Result<S::Ok, S::Error> {
    match beat.ratio() {
        (whole, 1) => to.collect_str(&whole),
        (top, bottom) => to.collect_str(&format_args!("{top}/{bottom}")),
    }
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Quarters, D::Error> {
    let text = String::deserialize(from)?;
    read_beat(&text).ok_or_else(|| D::Error::custom(format_args!("{text:?} is not a beat")))
}

/// The same for one that doesn't have to be there.
pub(crate) mod if_any {
    use serde::{Deserializer, Serializer};
    use timing::Quarters;

    #[expect(clippy::ref_option, reason = "serde calls it like this")]
    pub(crate) fn serialize<S: Serializer>(
        beat: &Option<Quarters>,
        to: S,
    ) -> Result<S::Ok, S::Error> {
        match beat {
            Some(beat) => super::serialize(beat, to),
            None => to.serialize_none(),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<Option<Quarters>, D::Error> {
        super::deserialize(from).map(Some)
    }
}

/// A number of beats as a project writes it, like `"7/4"`.
#[must_use]
pub fn read_beat(text: &str) -> Option<Quarters> {
    let (top, bottom) = text.split_once('/').unwrap_or((text, "1"));
    Quarters::from_ratio(top.parse().ok()?, bottom.parse().ok()?)
}
