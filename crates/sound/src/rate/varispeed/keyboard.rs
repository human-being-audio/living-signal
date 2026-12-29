//! Immutable selection and lower octaves for pitched playback.
//! Preparation can read from disk. A strike and every frame after
//! it use only the finished tables and memory already held.

use std::{fmt, ops::Range};

use super::{Band, Bank, Frame, Patience, Refused, Sound};
use crate::{Body, SHORT};

const ONE: u64 = 1 << 32;
const LEVELS: usize = 32;
const HEADROOM: f32 = f32::MAX / 1024.;

/// A single pitched reading, fixed at note-on.
#[derive(Clone, Copy, Debug)]
pub struct Voice {
    step: u64,
    frames: u64,
    octave: usize,
    filter: Option<usize>,
}

impl Voice {
    /// First output frame after this voice, measured from the strike.
    #[must_use]
    pub const fn frames(self) -> u64 {
        self.frames
    }

    /// Where the next sample comes from in the original selection,
    /// counting from the first played frame, before octave filtering.
    #[must_use]
    pub fn source_frame(self, age: u64) -> Option<u64> {
        (age < self.frames).then(|| (age * self.step) >> 32)
    }

    /// The untuned root key's clock without reading or preparing any audio.
    /// The length counts whole frames at the original rate.
    #[must_use]
    pub fn at_root(length: u64, original: u32, rate: u32, speed: (u32, u32)) -> Option<Self> {
        if original == 0 || !(1..=SHORT).contains(&length) {
            return None;
        }
        Self::clock(length, original, rate, speed, 0.)
    }

    fn clock(
        length: u64,
        original: u32,
        rate: u32,
        speed: (u32, u32),
        semitones: f64,
    ) -> Option<Self> {
        let (p, q) = (u64::from(speed.0), u64::from(speed.1));
        if p == 0
            || p > q * 2
            || q > p * 2
            || !(-203.0..=203.0).contains(&semitones)
            || u64::from(original) > u64::from(rate) * 16_384
            || u64::from(rate) > u64::from(original) * 4_096
        {
            return None;
        }
        let ratio = f64::from(original) / f64::from(rate);
        let speed = f64::from(speed.0) / f64::from(speed.1);
        // Keep low pitch bits that would be lost to the integer part
        // of the exponent on very high keys.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "only the whole octaves, at most sixteen either way"
        )]
        let octaves = (semitones / 12.) as i32;
        let within = (semitones - 12. * f64::from(octaves)) / 12.;
        let advance = libm::ldexp(ratio * speed * libm::exp2(within), octaves);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "positive rounded step below two to the 64 by the bounds above"
        )]
        let step = (advance * 4_294_967_296.).round() as u64;
        let octave = (step >> 32).max(1).ilog2() as usize;
        let stride = ONE << octave;
        let width = step.div_ceil(stride / 32).saturating_sub(32);
        let filter = (step != stride).then_some(usize::try_from(width).ok()?);
        let frames = (length << 32).div_ceil(step);
        Some(Voice {
            step,
            frames,
            octave,
            filter,
        })
    }
}

/// A selection in listening order. Each higher key has a bounded
/// filter, even when it passes thousands of source samples per frame.
pub struct Keyboard {
    rate: u32,
    levels: Vec<Vec<Frame>>,
    filters: Vec<&'static Bank>,
}

impl fmt::Debug for Keyboard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keyboard")
            .field("rate", &self.rate)
            .field("frames", &self.levels[0].len())
            .finish_non_exhaustive()
    }
}

fn room(n: usize) -> Result<Vec<Frame>, Refused> {
    let mut pcm = Vec::new();
    pcm.try_reserve_exact(n).map_err(|_| Refused::Budget)?;
    Ok(pcm)
}

impl Keyboard {
    /// Copy exactly the portion of an original to carry in a rack.
    /// This may visit the disk. Pitch, gain and direction stay with the instrument.
    ///
    /// # Errors
    /// An invalid interval, missing frames, or insufficient memory.
    pub fn original_frames(file: &Sound, range: Range<usize>) -> Result<Vec<Frame>, Refused> {
        if file.rate() == 0 {
            return Err(Refused::Rate);
        }
        if file.is_playback_only() {
            return Err(Refused::Pcm);
        }
        if range.is_empty() || range.end > file.length() || range.len() as u64 > SHORT {
            return Err(Refused::Bounds);
        }
        let mut pcm = room(range.len())?;
        match &file.0 {
            Body::Whole(body) => pcm.extend_from_slice(&body.frames[range]),
            Body::Long(long) => {
                pcm.resize(range.len(), [0.; 2]);
                if long
                    .read_checked(range.start, &mut pcm, Patience::Endless)
                    .is_some()
                {
                    return Err(Refused::Pcm);
                }
            }
        }
        Ok(pcm)
    }
}

/// Index zero also handles steps below one. A whole step of
/// exactly one is handled by copying, outside the filter.
fn filters() -> Result<Vec<&'static Bank>, Refused> {
    let mut all = Vec::with_capacity(33);
    for width in 32..=64 {
        let n = if width == 32 { 31 } else { width };
        let band = Band::for_step(n, 32)?.ok_or(Refused::Weights)?;
        all.push(band.prepare()?);
    }
    Ok(all)
}

impl Keyboard {
    /// Prepare the original integer interval. Only the selected
    /// frames can influence playback, including in reverse.
    ///
    /// # Errors
    /// Missing frames, too large a selection, insufficient
    /// headroom or failure to prepare the filters.
    pub fn prepare(file: &Sound, range: Range<usize>, backwards: bool) -> Result<Self, Refused> {
        let mut first = Self::original_frames(file, range)?;
        if backwards {
            first.reverse();
        }
        let filters = filters()?;
        let twice = filters[32];
        let mut levels = Vec::with_capacity(LEVELS);
        levels.push(first);
        for i in 0..LEVELS {
            let here = &levels[i];
            if !here.iter().flatten().all(|v| v.abs() <= HEADROOM) {
                return Err(Refused::Pcm);
            }
            if i + 1 < LEVELS {
                let mut next = room(here.len().div_ceil(2))?;
                next.extend(
                    (0..here.len())
                        .step_by(2)
                        .map(|at| twice.sample(here, false, at, 0, 1)),
                );
                levels.push(next);
            }
        }
        Ok(Self {
            rate: file.rate(),
            levels,
            filters,
        })
    }

    /// The selected source samples in listening order, before any gain.
    #[must_use]
    pub fn samples(&self) -> &[Frame] {
        &self.levels[0]
    }

    /// Rate of the original recording.
    #[must_use]
    pub const fn rate(&self) -> u32 {
        self.rate
    }

    /// Prepare a strike without acquiring memory or visiting the disk.
    /// The key can be 127 semitones away, its own tuning 64 and
    /// the instrument another 12. Rate ratios have the converter's
    /// bounds. At their extremes the step still fits 32.32.
    #[must_use]
    pub fn strike(&self, rate: u32, speed: (u32, u32), semitones: f64) -> Option<Voice> {
        Voice::clock(
            self.levels[0].len() as u64,
            self.rate,
            rate,
            speed,
            semitones,
        )
    }

    /// Age is in output frames. Read any age in constant space.
    #[must_use]
    pub fn frame(&self, voice: Voice, age: u64) -> Option<Frame> {
        if age >= voice.frames {
            return None;
        }
        // Even the last position lies below 2²⁰ source frames.
        let at = (age * voice.step) >> voice.octave;
        let whole = (at >> 32) as usize;
        let pcm = &self.levels[voice.octave];
        let original = *pcm.get(whole)?;
        Some(match voice.filter {
            None => original,
            Some(index) => self.filters[index].sample(pcm, false, whole, at & (ONE - 1), ONE),
        })
    }
}

#[cfg(test)]
mod tests;
