//! From one sample rate to another, in one go. Every frame that comes out is a weighted sum
//! of those around the same moment, and the weights are those of a low-pass filter that
//! ends where the lower of both rates does. It is worked out with the same arithmetic
//! everywhere, so a song has the same sound everywhere.

use std::{f64::consts::PI, ops::Range};

use crate::{Frame, SoundError};

/// How many frames of the lower rate are heard on either side.
const REACH: u32 = 96;

/// Telephones have twice as much.
const LOWEST: u32 = 4_000;

/// How the window falls off. This has everything it should take away 120 dB down.
const BETA: f64 = 12.3;

/// Where what goes through ends, as a share of the lower rate. The filter needs the rest to
/// get down to nothing.
const EDGE: f64 = 0.5 - 0.0205;

/// The most different positions between two frames that there can be. Any two rates that are
/// in use have far fewer.
const PHASES: u32 = 4_096;

const fn common(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// The Bessel function that the window is made of.
fn bessel(x: f64) -> f64 {
    let (mut sum, mut term, mut count) = (1.0, 1.0, 1.0);
    while term > sum * 1e-17 {
        term *= (x / 2.0 / count) * (x / 2.0 / count);
        sum += term;
        count += 1.0;
    }
    sum
}

/// How much a frame counts that is so far away, in frames of the lower rate.
fn weight(away: f64) -> f64 {
    let share = away / f64::from(REACH);
    if share.abs() >= 1.0 {
        return 0.0;
    }
    let window = bessel(BETA * (1.0 - share * share).sqrt());
    let turn = 2.0 * PI * EDGE * away;
    let wave = if turn.abs() < 1e-9 {
        1.0
    } else {
        libm::sin(turn) / turn
    };
    wave * window
}

pub(crate) fn convert(frames: Vec<Frame>, from: u32, to: u32) -> Result<Vec<Frame>, SoundError> {
    Ok(converted(&frames, from, to)?.unwrap_or(frames))
}

/// No new buffer when the file and playback rates agree.
pub(super) fn converted(
    frames: &[Frame],
    from: u32,
    to: u32,
) -> Result<Option<Vec<Frame>>, SoundError> {
    let Some(converter) = Converter::new(from, to)? else {
        return Ok(None);
    };
    let length = converter.length(frames.len() as u64);
    let length = usize::try_from(length).map_err(|_| SoundError::Rate(from, to))?;
    let mut out = vec![[0.0; 2]; length];
    converter.convert((frames, 0), 0, &mut out);
    Ok(Some(out))
}

/// The weights for one pair of rates. Each frame that comes out depends on nothing but its
/// place, so a part of a sound is the same alone as in the whole.
pub(crate) struct Converter {
    /// So many frames come out for so many that go in.
    out: u32,
    into: u32,
    /// How many frames count on either side.
    reach: usize,
    weights: Box<[f64]>,
}

impl Converter {
    /// `None` if there is nothing to do.
    pub(crate) fn new(from: u32, to: u32) -> Result<Option<Self>, SoundError> {
        let refused = SoundError::Rate(from, to);
        if from == 0 || to == 0 {
            return Err(refused);
        }
        if from == to {
            return Ok(None);
        }
        // A small file at next to no rate would be a huge sound.
        if from < LOWEST {
            return Err(refused);
        }
        let shared = common(from, to);
        if to / shared > PHASES || from / shared > PHASES * 4 {
            return Err(refused);
        }
        let (out, into) = (to / shared, from / shared);
        let slower = f64::from(from.min(to)) / f64::from(from);
        let reach = (f64::from(REACH) / slower).ceil();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is a small whole number"
        )]
        let reach = reach as usize;
        let taps = reach * 2;
        let mut weights = Vec::with_capacity(taps * out as usize);
        for phase in 0..out {
            let start = weights.len();
            let within = f64::from(phase) / f64::from(out);
            let ahead = (0_u32..).take(taps).map(f64::from);
            #[expect(clippy::cast_precision_loss, reason = "it is a small whole number")]
            let first = 1.0 - reach as f64;
            weights.extend(ahead.map(|ahead| weight((first + ahead - within) * slower)));
            // What doesn't change at all comes out as it went in.
            let sum: f64 = weights[start..].iter().sum();
            weights[start..]
                .iter_mut()
                .for_each(|weight| *weight /= sum);
        }
        Ok(Some(Self {
            out,
            into,
            reach,
            weights: weights.into(),
        }))
    }

    /// How many frames come out for so many that go in.
    pub(crate) fn length(&self, frames: u64) -> u64 {
        frames
            .saturating_mul(self.out.into())
            .div_ceil(self.into.into())
    }

    /// Which frames of a sound of this length count for some that come out.
    pub(crate) fn needs(&self, out: Range<u64>, length: u64) -> Range<u64> {
        let place = |frame: u64| frame * u64::from(self.into) / u64::from(self.out);
        let reach = self.reach as u64;
        let from = (place(out.start) + 1).saturating_sub(reach);
        let to = (place(out.end.saturating_sub(1)) + 1 + reach).min(length);
        from.min(to)..to
    }

    /// The frames from `first` on. `heard` has at least what those need, and the place of
    /// its own first frame. Where it ends, the sound is taken to end.
    pub(crate) fn convert(&self, heard: (&[Frame], u64), first: u64, out: &mut [Frame]) {
        let (frames, begins) = heard;
        let (count, into, taps) = (self.out as usize, self.into as usize, self.reach * 2);
        let place = first * u64::from(self.into);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a phase, and a place in a slice"
        )]
        let (mut at, mut phase) = (
            (place / u64::from(self.out) - begins) as usize,
            (place % u64::from(self.out)) as usize,
        );
        for out in out {
            let weights = &self.weights[phase * taps..][..taps];
            *out = sum(
                frames,
                (at + 1).checked_sub(self.reach),
                self.reach - 1 - at.min(self.reach - 1),
                weights,
            );
            phase += into;
            at += phase / count;
            phase %= count;
        }
    }
}

/// The weighted sum from a frame on. If that is before the first, so many are left out.
#[expect(
    clippy::cast_possible_truncation,
    reason = "it was that exact to begin with"
)]
fn sum(frames: &[Frame], first: Option<usize>, before: usize, weights: &[f64]) -> Frame {
    let (first, weights) = first.map_or((0, &weights[before..]), |first| (first, weights));
    let heard = frames.get(first..).unwrap_or_default();
    let mut both = [0.0_f64; 2];
    for (weight, frame) in weights.iter().zip(heard) {
        both[0] += weight * f64::from(frame[0]);
        both[1] += weight * f64::from(frame[1]);
    }
    both.map(|side| side as f32)
}

/// How many places between two frames there are weights for. What is between those is so
/// close to straight that it is 140 dB down.
const PLACES: u32 = 4_096;

/// Sound at any place between two frames, for a clock that has no rate anyone could name.
#[derive(Clone, Debug)]
pub struct Filter {
    /// For each place the weights of the frames around it, and one place more.
    weights: Vec<f64>,
    /// How many frames count on either side.
    reach: usize,
}

impl Filter {
    /// `slower` is the rate that comes out as a share of the one that goes in, or 1 if that
    /// is more.
    #[must_use]
    pub fn new(slower: f64) -> Self {
        let slower = slower.clamp(1.0 / 64.0, 1.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is a small whole number"
        )]
        let reach = (f64::from(REACH) / slower).ceil() as u32;
        let taps = reach * 2;
        let mut weights = Vec::with_capacity((PLACES + 1) as usize * taps as usize);
        for place in 0..=PLACES {
            let start = weights.len();
            let within = f64::from(place) / f64::from(PLACES);
            let away = |tap: u32| f64::from(tap) + 1.0 - f64::from(reach) - within;
            weights.extend((0..taps).map(|tap| weight(away(tap) * slower)));
            let sum: f64 = weights[start..].iter().sum();
            weights[start..]
                .iter_mut()
                .for_each(|weight| *weight /= sum);
        }
        Self {
            weights,
            reach: reach as usize,
        }
    }

    /// How many frames before and after a place are heard in it.
    #[must_use]
    pub const fn reach(&self) -> usize {
        self.reach
    }

    /// The sound there, counted in frames from the first one. Around it is silence.
    #[must_use]
    pub fn at(&self, sound: &[Frame], place: f64) -> Frame {
        let whole = place.floor();
        let within = (place - whole) * f64::from(PLACES);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is less than there are places, or so far away that it doesn't matter"
        )]
        let (row, first) = (within as usize, whole as i64);
        let share = within - within.floor();
        let taps = self.reach * 2;
        let near = &self.weights[row * taps..][..taps];
        let next = &self.weights[(row + 1) * taps..][..taps];
        let reach = i64::try_from(self.reach).unwrap_or(i64::MAX);
        let first = first.saturating_add(1).saturating_sub(reach);
        let before = usize::try_from(first.saturating_neg())
            .unwrap_or(0)
            .min(taps);
        let first = usize::try_from(first).unwrap_or(0);
        let heard = sound.get(first..).unwrap_or_default();
        let mut both = [0.0_f64; 2];
        let weights = near[before..].iter().zip(&next[before..]);
        for ((near, next), frame) in weights.zip(heard) {
            let weight = near + (next - near) * share;
            both[0] += weight * f64::from(frame[0]);
            both[1] += weight * f64::from(frame[1]);
        }
        #[expect(
            clippy::cast_possible_truncation,
            reason = "it was that exact to begin with"
        )]
        let both = both.map(|side| side as f32);
        both
    }
}

pub mod varispeed;
