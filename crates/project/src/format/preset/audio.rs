//! A rack cannot use a file path instead of carrying the selection.
//! Count every pair of samples before the first base64 allocation.

use std::borrow::Cow;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

use super::broken;
use crate::{Gap, Id, OpenError, RackSound, sampler::FRAMES};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Audio<'a> {
    id: Id,
    name: Cow<'a, str>,
    hash: Cow<'a, str>,
    rate: u32,
    frames: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lost: Vec<Mark>,
    #[serde(borrow)]
    pcm: Cow<'a, str>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mark {
    from: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    frames: Option<u64>,
}

impl<'a> From<&'a RackSound> for Audio<'a> {
    fn from(data: &'a RackSound) -> Self {
        let file = data.about();
        let pcm = &data.bytes()[sound::HEAD..];
        Self {
            id: file.id,
            name: Cow::Borrowed(&file.name),
            hash: Cow::Borrowed(&file.hash),
            rate: file.rate,
            frames: file.frames,
            lost: file
                .lost
                .iter()
                .map(|gap| Mark {
                    from: gap.from,
                    frames: gap.frames,
                })
                .collect(),
            pcm: Cow::Owned(STANDARD.encode(pcm)),
        }
    }
}

impl Audio<'_> {
    fn decode(self) -> Result<RackSound, OpenError> {
        let bytes = STANDARD
            .decode(self.pcm.as_bytes())
            .map_err(|_| broken("this sample is not base64"))?;
        if bytes.len() as u64 != self.frames * 8 {
            return Err(broken("a sample has the wrong length"));
        }
        let frames: Vec<_> = bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&[a, b, c, d, e, f, g, h]| {
                [
                    f32::from_le_bytes([a, b, c, d]),
                    f32::from_le_bytes([e, f, g, h]),
                ]
            })
            .collect();
        let lost = self
            .lost
            .into_iter()
            .map(|gap| Gap::new(gap.from, gap.frames))
            .collect();
        let sample =
            RackSound::new(self.id, &self.name, self.rate, &frames, lost).map_err(broken)?;
        if sample.about().hash != self.hash {
            return Err(broken("a sample has changed"));
        }
        Ok(sample)
    }
}

pub(super) fn read(samples: Vec<Audio<'_>>) -> Result<Vec<RackSound>, OpenError> {
    if samples.len() > 1024 {
        return Err(broken("a rack has too many samples"));
    }
    let mut left = FRAMES as u64;
    for audio in &samples {
        let n = audio.frames;
        if n == 0
            || n > sound::SHORT
            || n > left
            || (8 * n).div_ceil(3) * 4 != audio.pcm.len() as u64
        {
            return Err(broken("a sample has the wrong length"));
        }
        left -= n;
    }
    samples.into_iter().map(Audio::decode).collect()
}
