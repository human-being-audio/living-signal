//! A window on a converted file or a reading of the original samples.

/// The written gain of one sound, before its fades and any track devices.
/// Zero is unity. The quietest setting is silence.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ClipGain(i16);

impl ClipGain {
    pub const SILENT: Self = Self(-600);
    pub const UNITY: Self = Self(0);
    pub const LOUDEST: Self = Self(60);

    /// Tenths of a decibel, including both ends of the fader.
    #[must_use]
    pub const fn from_tenths(value: i16) -> Option<Self> {
        if value < Self::SILENT.0 || value > Self::LOUDEST.0 {
            return None;
        }
        Some(Self(value))
    }

    #[must_use]
    pub const fn tenths(self) -> i16 {
        self.0
    }

    #[must_use]
    pub fn decibels(self) -> f32 {
        f32::from(self.0) / 10.0
    }
}

/// The interval is `[first, end)` in output frames. Both fades count
/// frames in playback order. For a changed speed the underlying
/// reading already follows the requested direction.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct SoundWindow {
    /// Independent of the ramp, including on either side of a join.
    pub gain: ClipGain,
    pub original: Option<crate::OriginalFrames>,
    /// For a mapped reading, the original sample rate. The two
    /// bounds then locate the first pages. Its envelope needs the
    /// duration on the route actually played.
    pub map_rate: Option<u32>,
    pub first: i64,
    pub end: i64,
    pub reverse: bool,
    pub fade_in: i64,
    pub fade_out: i64,
}

impl SoundWindow {
    /// A mapped sound has a different duration at each tempo.
    /// Apply the usual priority of the fade in to this performance.
    #[must_use]
    pub fn timed(self, length: i64) -> Self {
        if self.map_rate.is_none() {
            return self;
        }
        let end = length.max(0);
        let fade_in = self.fade_in.min(end);
        Self {
            first: 0,
            end,
            fade_in,
            fade_out: self.fade_out.min(end.saturating_sub(fade_in)),
            map_rate: None,
            ..self
        }
    }

    /// Distance from the last frame of playback, zero on that frame.
    fn remaining(self, age: i64) -> Option<i64> {
        if self.map_rate.is_some() || self.first < 0 || age < 0 {
            return None;
        }
        let next = self.first.checked_add(age)?.checked_add(1)?;
        (next <= self.end).then(|| self.end.saturating_sub(next))
    }

    /// Index in the prepared reading, or silence outside the interval.
    /// With an original, pass this to the speed reader. Otherwise it
    /// indexes the converted file directly.
    #[must_use]
    pub fn frame_at(self, age: i64) -> Option<i64> {
        let remaining = self.remaining(age)?;
        self.first
            .checked_add(if self.reverse && self.original.is_none() {
                remaining
            } else {
                age
            })
    }

    /// When a part of the file is heard, from the first age to the one after the last. The
    /// part is in frames of the original if there is one, and otherwise of the converted
    /// file. Nothing of it is heard if both ages are the same.
    #[must_use]
    pub fn ages_of(self, part: [u64; 2]) -> Option<[i64; 2]> {
        if self.map_rate.is_some() {
            return None;
        }
        let length = self.end.checked_sub(self.first).filter(|&n| n >= 0)?;
        let ages = if let Some(original) = self.original {
            let [from, to] = original.ages_of(part, self.reverse)?;
            [
                from.saturating_sub(self.first),
                to.saturating_sub(self.first),
            ]
        } else {
            let place = |at| i64::try_from(at).unwrap_or(i64::MAX);
            let [from, to] = part.map(place);
            if self.reverse {
                [self.end.saturating_sub(to), self.end.saturating_sub(from)]
            } else {
                [
                    from.saturating_sub(self.first),
                    to.saturating_sub(self.first),
                ]
            }
        };
        Some(ages.map(|age| age.clamp(0, length)))
    }

    /// Incoming weight inside the overlap. The other side uses its complement.
    #[must_use]
    pub fn blend(age: i64, frames: i64) -> f32 {
        ramp(age.max(0), frames)
    }

    /// The written envelope alone. A crossfade uses this as its blend weight.
    /// Each ramp includes both endpoints. A one-frame ramp is silent.
    #[must_use]
    pub fn gain_at(self, age: i64) -> f32 {
        let Some(remaining) = self.remaining(age) else {
            return 0.0;
        };
        Self::blend(age, self.fade_in) * ramp(remaining, self.fade_out)
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "divide at double precision before rounding the gain to the sample format"
)]
fn ramp(distance: i64, frames: i64) -> f32 {
    if distance >= frames {
        1.0
    } else if distance == 0 {
        0.0
    } else {
        (distance as f64 / frames.saturating_sub(1) as f64) as f32
    }
}
