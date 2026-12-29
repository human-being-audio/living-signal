//! A line before either end was cut. The two beats are written
//! as fractions, like every other position in the song.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;
use timing::Quarters;

use crate::beats;

/// Closed value like an address or a pair of sample counts. No
/// program data such as the place of a lane belongs in it.
#[derive(Serialize, Deserialize)]
pub(crate) struct Written(
    #[serde(with = "beats")] Quarters,
    #[serde(with = "beats")] Quarters,
    f64,
    f64,
);

impl From<&model::SourceLine> for Written {
    fn from(line: &model::SourceLine) -> Self {
        Self(line.offset, line.length, line.from, line.to)
    }
}

impl From<Written> for model::SourceLine {
    fn from(Written(offset, length, from, to): Written) -> Self {
        Self {
            offset,
            length,
            from,
            to,
        }
    }
}

#[expect(clippy::ref_option, reason = "serde passes a reference to the field")]
pub(super) fn serialize<S: Serializer>(
    line: &Option<Arc<model::SourceLine>>,
    s: S,
) -> Result<S::Ok, S::Error> {
    line.as_deref().map(Written::from).serialize(s)
}

pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Arc<model::SourceLine>>, D::Error> {
    Option::<Written>::deserialize(d).map(|line| line.map(|v| Arc::new(v.into())))
}
