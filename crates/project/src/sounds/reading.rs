//! One description of how a sound is read. A cut has one, and so has the side of its
//! crossfade that fades out. The file has the same words.

use std::{iter, sync::Arc};

use model::{ClipGain, Speed};
use serde::{Deserialize, Serialize};
use timing::OutOfRange;

use super::{Cut, Exact, Id, Unknown, there, usual};
use crate::{Project, edit::expansion::Expansion};

/// Which part of which file is played, which way round, how fast and how loud. It says
/// nothing of when. That is the business of whatever plays it.
///
/// Places are beats with a map, otherwise frames of the file, and what is heard is in seconds. So nobody has to know
/// at which sample rate something was chosen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub sound: Id,
    /// With a map, both endpoints are beats in the recording.
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub map: Option<Id>,
    /// Quarters from the envelope's origin to the musical one.
    /// Only a recording with beat anchors can keep them apart.
    #[serde(default, with = "crate::beats", skip_serializing_if = "usual")]
    pub fade_offset: timing::Quarters,
    /// A captured return can change the age of one attack.
    #[serde(
        default,
        with = "crate::stretch::phase",
        skip_serializing_if = "Option::is_none"
    )]
    pub phase: Option<model::Phase>,
    #[serde(default)]
    pub from: Exact,
    /// Without it, everything from there on can be heard.
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub to: Option<Exact>,
    /// The last frame before `to` comes first.
    #[serde(default, skip_serializing_if = "usual")]
    pub backwards: bool,
    #[serde(default, with = "ratio", skip_serializing_if = "usual")]
    pub speed: Speed,
    /// Level before the envelope and the track's devices.
    #[serde(
        rename = "gain_tenths",
        default,
        with = "gain",
        skip_serializing_if = "usual"
    )]
    pub gain: ClipGain,
    /// How long each fade lasts, in seconds.
    #[serde(default, skip_serializing_if = "usual")]
    pub fade_in: Exact,
    #[serde(default, skip_serializing_if = "usual")]
    pub fade_out: Exact,
    /// How much of it is over when it begins, in seconds. A join in the middle of a sound at
    /// another speed needs this, because there is no whole frame of the file at that place.
    #[serde(default, skip_serializing_if = "usual")]
    pub advance: Exact,
    /// A fixed slice ends here, in seconds from the untrimmed reading.
    /// Keep the filter's original interval and the phase of its first sample.
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub limit: Option<Exact>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Reading {
    // Level and file identity belong to the individual microphone.
    // Compare fields directly so future fields never cost a copy here.
    pub(crate) fn aligned(&self, b: &Self) -> bool {
        self.map == b.map
            && self.phase == b.phase
            && self.fade_offset == b.fade_offset
            && self.from == b.from
            && self.to == b.to
            && self.backwards == b.backwards
            && self.speed == b.speed
            && self.fade_in == b.fade_in
            && self.fade_out == b.fade_out
            && self.advance == b.advance
            && self.limit == b.limit
    }

    /// A crossfade keeps its own unrecognised fields, even when
    /// everything that affects playback is the same.
    pub(crate) fn same_audio(&self, other: &Self) -> bool {
        self.sound == other.sound && self.gain == other.gain && self.aligned(other)
    }

    /// Everything in a sound from one of its frames on, as it was recorded.
    #[must_use]
    pub fn new(sound: Id, from: u64) -> Self {
        Self {
            sound,
            from: Exact::whole(from),
            ..Self::default()
        }
    }

    /// Whether it runs as it was recorded, whichever part that is.
    pub(crate) fn is_as_recorded(&self) -> bool {
        self.map.is_none()
            && self.limit.is_none()
            && !self.backwards
            && self.speed == Speed::NORMAL
            && [self.fade_in, self.fade_out, self.advance] == [Exact::ZERO; 3]
    }

    /// Whether nobody has chosen where it ends. Such a cut can go on for longer if the
    /// tempo slows.
    pub(crate) fn is_open(&self) -> bool {
        self.to.is_none() && self.is_as_recorded()
    }

    /// Convert the elapsed boundaries only when a different playback
    /// direction, speed or clock needs positions in the file itself.
    pub(crate) fn fixed_interval(&self, file: &super::Sound) -> Option<(Exact, Option<Exact>)> {
        let (p, q) = self.speed.ratio();
        let distance = |time: Exact| {
            let (n, d) = time.beat().ratio();
            Exact::new(
                u128::try_from(n)
                    .ok()?
                    .checked_mul(file.rate.into())?
                    .checked_mul(p.into())?,
                u128::try_from(d).ok()?.checked_mul(q.into())?,
            )
        };
        let passed = distance(self.advance)?;
        let eof = Exact::whole(file.frames);
        let mut first = self.from;
        let mut end = self.to.map(|end| end.min(eof));
        if let Some(limit) = self.limit {
            let until = distance(limit)?;
            if self.backwards {
                first = first.max(end.unwrap_or(eof).minus(until).unwrap_or_default());
            } else {
                end = Some(first.plus(until)?.min(end.unwrap_or(eof)));
            }
        }
        if self.backwards && passed != Exact::ZERO {
            end = Some(end.unwrap_or(eof).minus(passed)?);
        } else {
            first = first.plus(passed)?;
        }
        Some((first, end))
    }

    /// What a copy of it costs.
    pub(crate) fn charge(&self, budget: &mut Expansion) -> Result<(), OutOfRange> {
        if !self.is_open() {
            budget.spend(1)?;
        }
        budget.fields(&self.unknown)
    }

    /// What a take keeps of it. `None` if the frame where it begins and its gain say all.
    pub(crate) fn packed(&self) -> Option<Arc<str>> {
        let is_plain = self.is_open() && self.unknown.is_empty() && self.from.as_whole().is_some();
        if is_plain {
            None
        } else {
            serde_json::to_string(self).ok().map(Arc::from)
        }
    }

    pub(crate) fn unpack(text: &str, budget: &mut Expansion) -> Result<Self, &'static str> {
        let limit = crate::fields::LIMIT;
        budget.spend(text.len().div_ceil(64)).map_err(|_| limit)?;
        crate::json::check_names(text)?;
        let reading: Self =
            serde_json::from_str(text).map_err(|_| "A sound in this take cannot be read.")?;
        reading.charge(budget).map_err(|_| limit)?;
        Ok(reading)
    }
}

impl Cut {
    /// Its own reading, and the one that fades out as it begins. That one is needed even
    /// after the cut that it came from has gone.
    pub fn readings(&self) -> impl Iterator<Item = &Reading> {
        iter::once(&self.reading).chain(self.crossfade.iter().map(|other| &other.reading))
    }

    /// The files of its readings.
    pub fn files(&self) -> impl Iterator<Item = Id> {
        self.readings().map(|reading| reading.sound)
    }

    /// Each file with the speed at which it is read. Both readings can have the same file
    /// even when only one of them needs its original samples.
    pub fn file_speeds(&self) -> impl Iterator<Item = (Id, Speed)> {
        self.readings()
            .map(|reading| (reading.sound, reading.speed))
    }
}

impl Project {
    /// Every reading in every clip, on both sides of each crossfade.
    pub(crate) fn readings(&self) -> impl Iterator<Item = &Reading> {
        let cuts = self.clips.iter().flat_map(|clip| &clip.sounds);
        cuts.flat_map(Cut::readings)
    }
}

mod gain {
    use model::ClipGain;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "Serde passes a shared reference to the field writer"
    )]
    pub(super) fn serialize<S: Serializer>(gain: &ClipGain, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_i16(gain.tenths())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<ClipGain, D::Error> {
        ClipGain::from_tenths(i16::deserialize(from)?)
            .ok_or_else(|| D::Error::custom("Set gain between −60 and +6 dB"))
    }
}

mod ratio {
    use model::Speed;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    #[cfg_attr(
        target_pointer_width = "64",
        expect(
            clippy::trivially_copy_pass_by_ref,
            reason = "Serde passes the value to serialize by reference"
        )
    )]
    pub(super) fn serialize<S: Serializer>(speed: &Speed, to: S) -> Result<S::Ok, S::Error> {
        match speed.ratio() {
            (n, 1) => to.collect_str(&n),
            (n, d) => to.collect_str(&format_args!("{n}/{d}")),
        }
    }
    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Speed, D::Error> {
        let text = String::deserialize(from)?;
        let (n, d) = text.split_once('/').unwrap_or((&text, "1"));
        let read = || Speed::new(n.parse().ok()?, d.parse().ok()?);
        read().ok_or_else(|| D::Error::custom("Choose a speed from half to double"))
    }
}
