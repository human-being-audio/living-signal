//! Decide where two readings of a recording can overlap. Work once
//! on verified originals, with one score across every microphone.
//! The callback never performs a search or looks up an attack.

use crate::{Patience, Sound};
use std::{cmp::Reverse, collections::BinaryHeap};

const MOST: usize = 65_536;
const PROBES: usize = 64;
const TOO_MANY: &str = "Choose a shorter recording or fewer microphones for Keep pitch";
const FILES: &str = "Choose recordings of the same length and sample rate from one clock";
const CANCELLED: &str = "Cancelled Keep pitch";

/// Original frame index in listening order and the distance
/// between grains. Store both directions. Reversing a long tail
/// can make its end an attack.
#[derive(Debug, PartialEq, Eq)]
pub struct Periods {
    pub forward: Vec<[u32; 2]>,
    pub reverse: Vec<[u32; 2]>,
}

impl Periods {
    /// Most recordings in a single search.
    pub const MICS: usize = 32;

    /// Read only the part just after each onset. Call on a worker.
    /// The player explicitly identifies the recordings as aligned.
    ///
    /// # Errors
    /// An original is unreadable, the clocks or lengths differ,
    /// the bounded search would be too large, or it was cancelled.
    pub fn find(files: &[Sound], cancelled: impl Fn() -> bool) -> Result<Self, &'static str> {
        let first = files.first().ok_or(FILES)?;
        let (len, rate) = (first.length(), first.rate() as usize);
        if files.len() > Self::MICS {
            return Err(TOO_MANY);
        }
        if len == 0
            || rate == 0
            || u32::try_from(len - 1).is_err()
            || files.iter().any(|f| {
                f.length() != len
                    || f.rate() != first.rate()
                    || f.is_playback_only()
                    || !f.can_resample()
            })
        {
            return Err(FILES);
        }
        // An upper bound for both directions together, counting one
        // comparison of stereo frames per probe, lag and recording.
        let mut left = 1_u64 << 30;
        let mut pcm = vec![[0.0; 2]; 6144];
        let mut inputs = vec![Vec::new(); files.len()];
        let mut way = |reverse| {
            let marks = marks(files, reverse, &cancelled)?;
            let mut periods = Vec::with_capacity(marks.len());
            for (i, &start) in marks.iter().enumerate() {
                if cancelled() {
                    return Err(CANCELLED);
                }
                let stop = marks.get(i + 1).copied().unwrap_or(len);
                let window = Window::new(stop - start, rate);
                let cost = window.cost() * files.len() as u64;
                left = left.checked_sub(cost).ok_or(TOO_MANY)?;
                for (file, input) in files.iter().zip(&mut inputs) {
                    if cancelled() {
                        return Err(CANCELLED);
                    }
                    let from = start + window.skip;
                    let slice = &mut pcm[..window.size()];
                    file.read(
                        if reverse {
                            len - from - slice.len()
                        } else {
                            from
                        },
                        slice,
                        Patience::Endless,
                    );
                    if file.trouble().is_some() {
                        return Err("An original recording could not be read");
                    }
                    if reverse {
                        slice.reverse();
                    }
                    input.clear();
                    input.extend(slice.iter().map(|p| p.map(level)));
                }
                let lag = window.choose(&inputs, &cancelled)?;
                periods.push([
                    u32::try_from(start).map_err(|_| FILES)?,
                    u32::try_from(lag).map_err(|_| FILES)?,
                ]);
            }
            Ok(periods)
        };
        Ok(Self {
            forward: way(false)?,
            reverse: way(true)?,
        })
    }
}

/// Merge ordered lists, including quietly recorded attacks missing
/// from the other microphones. Keep the earliest edge within 4 ms.
fn marks(
    files: &[Sound],
    reverse: bool,
    cancel: &impl Fn() -> bool,
) -> Result<Vec<usize>, &'static str> {
    let mut heap = BinaryHeap::new();
    let point = |i: usize, n: usize| {
        let file = &files[i];
        let list = file.attacks(reverse);
        let at = if reverse {
            file.length()
                .checked_sub(*list.get(list.len().checked_sub(n + 1)?)? + 1)?
        } else {
            *list.get(n)?
        };
        Some(Reverse((at, i, n)))
    };
    for (i, file) in files.iter().enumerate() {
        if file.attacks(reverse).len() > MOST {
            return Err(TOO_MANY);
        }
        if let Some(hit) = point(i, 0) {
            heap.push(hit);
        }
    }
    let gap = files[0].rate().div_ceil(250) as usize;
    let mut starts = Vec::new();
    while let Some(Reverse((at, i, n))) = heap.pop() {
        if cancel() {
            return Err(CANCELLED);
        }
        if starts.last().is_none_or(|&old| at - old >= gap) {
            if starts.len() >= MOST {
                return Err(TOO_MANY);
            }
            starts.push(at);
        }
        if let Some(next) = point(i, n + 1) {
            heap.push(next);
        }
    }
    if starts.first() != Some(&0) {
        if starts.len() >= MOST {
            return Err(TOO_MANY);
        }
        starts.insert(0, 0);
    }
    Ok(starts)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "round and saturate to a signed 16-bit analysis sample"
)]
fn level(x: f32) -> i16 {
    (x * 8192.0).round() as i16
}

struct Window {
    skip: usize,
    low: usize,
    high: usize,
    span: usize,
    centre: usize,
}

impl Window {
    fn new(size: usize, rate: usize) -> Self {
        let skip = rate.div_ceil(250).min(size / 4).min(1024);
        let high = ((size - skip) / 2).min(rate.div_ceil(36)).min(4096);
        let low = rate.div_ceil(125).min(high);
        let span = (size - skip - high).min(rate.div_ceil(50)).min(2048);
        let centre = (rate / 1000) * 13 + (rate % 1000 * 13).div_ceil(1000);
        Self {
            skip,
            low,
            high,
            span,
            centre,
        }
    }

    const fn size(&self) -> usize {
        self.span + self.high
    }

    fn cost(&self) -> u64 {
        ((1 + self.high - self.low) * PROBES.min(self.span)) as u64
    }

    fn choose(
        &self,
        files: &[Vec<[i16; 2]>],
        cancel: &impl Fn() -> bool,
    ) -> Result<usize, &'static str> {
        let mut best = None;
        // One sample per bin. Stagger the probes within their bins so
        // a regular pulse train cannot hide between regular probes.
        let steps = PROBES.min(self.span);
        let probes: [_; PROBES] = std::array::from_fn(|i| {
            let bin = i * self.span / steps;
            let width = (i + 1) * self.span / steps - bin;
            bin + (i * 37 % PROBES) * width / PROBES
        });
        for lag in self.low..=self.high {
            if lag % 64 == 0 && cancel() {
                return Err(CANCELLED);
            }
            let mut score = Score::default();
            for file in files {
                for &j in &probes[..steps] {
                    score.add(file[j], file[j + lag]);
                }
            }
            let prefer = |&(prior, old): &(usize, Score)| {
                score.better(
                    old,
                    (lag.abs_diff(self.centre), lag) < (prior.abs_diff(self.centre), prior),
                )
            };
            if best.as_ref().is_none_or(prefer) {
                best = Some((lag, score));
            }
        }
        best.map(|(lag, _)| lag).ok_or(FILES)
    }
}

#[derive(Clone, Copy, Default)]
struct Score {
    error: u64,
    energy: u64,
}

impl Score {
    // Each channel contributes at most 2^32, over at most 32
    // recordings and 64 samples each. The ratio products fit u128.
    fn add(&mut self, a: [i16; 2], b: [i16; 2]) {
        for (x, y) in a.into_iter().zip(b) {
            let (x, y) = (i64::from(x), i64::from(y));
            self.error += (x - y).unsigned_abs().pow(2);
            self.energy += x.unsigned_abs().pow(2) + y.unsigned_abs().pow(2);
        }
    }

    fn better(self, old: Self, tie: bool) -> bool {
        let left = u128::from(self.error) * u128::from(old.energy.max(1));
        let right = u128::from(old.error) * u128::from(self.energy.max(1));
        left < right || left == right && tie
    }
}
