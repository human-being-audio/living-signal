//! Share the filter without sharing or approximating the playhead.
//! A phase table holds three polynomial coefficients per tap. Reflecting
//! around half a frame halves the work to prepare and keep those tables.

use std::{f64::consts::TAU, sync::OnceLock};

use super::{Frame, Refused};
use crate::rate::bessel;

const UNIT: u32 = 32;
const MAX: u32 = 256 * UNIT;
const REACH: u32 = 65;
const RESOLUTION: u32 = 80;
const BETA: f64 = 14.0;
const CUTOFF: f64 = 0.465;
const NODE: f64 = 0.433_012_701_892_219_3; // sqrt(3) / 4

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Band(u32);

impl Band {
    /// Round the source step UP to the next of 32 bands per octave.
    /// The band is never more than 33/32 of max(1, step).
    pub(super) fn for_step(n: u64, d: u64) -> Result<Option<Self>, Refused> {
        if n == d {
            return Ok(None);
        }
        let width = (n.max(d) * u64::from(UNIT)).div_ceil(d);
        if width > u64::from(MAX) {
            return Err(Refused::Cost);
        }
        let width = u32::try_from(width).map_err(|_| Refused::Cost)?;
        let taps = width.div_ceil(UNIT).next_power_of_two() / 2;
        Ok(Some(Self(width.next_multiple_of(taps.max(1)))))
    }

    pub(super) fn reach(self) -> u32 {
        // Keep one guard for the row centered on phase zero.
        (REACH * self.0).div_ceil(UNIT) + 1
    }

    fn grid(self) -> u32 {
        (RESOLUTION * UNIT).div_ceil(self.0).next_multiple_of(2)
    }

    fn count(self) -> usize {
        (self.reach() * 2 * (self.grid() / 2 + 1) * 3) as usize
    }

    fn index(self) -> usize {
        let octave = self.0.ilog2() - UNIT.ilog2();
        (UNIT * octave + (self.0 >> octave) - UNIT) as usize
    }

    /// Only the control thread comes here. The process shares one
    /// immutable table for each width. Neither audio nor a saved song
    /// can depend on the order in which the widths were requested.
    pub(super) fn prepare(self) -> Result<&'static Bank, Refused> {
        static TABLES: [OnceLock<Bank>; 257] = [const { OnceLock::new() }; 257];
        let table = &TABLES[self.index()];
        if let Some(bank) = table.get() {
            return Ok(bank);
        }
        // Two builders can race. Keep the first result. A failed
        // allocation never poisons the cell for a later attempt.
        drop(table.set(Bank::new(self)?));
        Ok(table.get().expect("a successful set or an existing table"))
    }
}

pub(super) struct Bank {
    pub(super) reach: usize,
    grid: u64,
    rows: Vec<f32>,
}

fn weight(distance: f64) -> f64 {
    let r = distance / f64::from(REACH);
    if r.abs() >= 1.0 {
        return 0.0;
    }
    let window = bessel(BETA * (1.0 - r * r).sqrt()) - 1.0;
    let angle = TAU * CUTOFF * distance;
    let sinc = if angle == 0.0 {
        1.0
    } else {
        libm::sin(angle) / angle
    };
    sinc * window
}

fn row(coefficients: &mut [f64], band: Band, phase: f64) {
    let scale = f64::from(UNIT) / f64::from(band.0);
    let first = 1.0 - f64::from(band.reach()) - phase;
    for (i, weight_at) in (0_u32..).zip(coefficients.iter_mut()) {
        *weight_at = weight((first + f64::from(i)) * scale);
    }
    let sum: f64 = coefficients.iter().sum();
    for c in coefficients {
        *c /= sum;
    }
}

impl Bank {
    /// In each cell fit a quadratic through three Chebyshev nodes.
    /// Do all normalization and differencing at double precision.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "store single-precision coefficients"
    )]
    fn new(band: Band) -> Result<Self, Refused> {
        let grid = band.grid();
        let reach = band.reach() as usize;
        let taps = 2 * reach;
        let mut rows = Vec::new();
        rows.try_reserve_exact(band.count())
            .map_err(|_| Refused::Budget)?;
        let mut scratch = Vec::new();
        let work = taps * 3;
        scratch
            .try_reserve_exact(work)
            .map_err(|_| Refused::Budget)?;
        scratch.resize(work, 0.0);
        let (mid, rest) = scratch.split_at_mut(taps);
        for i in 0..=grid / 2 {
            let origin = f64::from(i);
            let width = f64::from(grid);
            row(mid, band, origin / width);
            let start = rows.len();
            rows.extend(mid.iter().map(|&v| v as f32));
            {
                let (left, right) = rest.split_at_mut(taps);
                row(left, band, (origin - NODE) / width);
                row(right, band, (origin + NODE) / width);
                rows.extend((0..taps).map(|k| ((right[k] - left[k]) * 0.5) as f32));
                rows.extend((0..taps).map(|k| (left[k].midpoint(right[k]) - mid[k]) as f32));
            }
            // |x| <= 2/sqrt(3). Bound even the absolute sum of terms
            // using 2 for both |x| and |x|^2, leaving a factor of four.
            let norm: f64 = rows[start..]
                .iter()
                .enumerate()
                .map(|(i, v)| f64::from(v.abs()) * if i < taps { 1.0 } else { 2.0 })
                .sum();
            if !norm.is_finite() || norm > 4.0 {
                return Err(Refused::Weights);
            }
        }
        Ok(Self {
            reach,
            grid: u64::from(grid),
            rows,
        })
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "integer phase products fit 51 bits, round only the local polynomial coordinate"
    )]
    pub(super) fn sample(
        &self,
        pcm: &[Frame],
        reverse: bool,
        whole: usize,
        rem: u64,
        denominator: u64,
    ) -> Frame {
        let taps = self.reach * 2;
        let reflected = rem * 2 > denominator;
        let scaled = if reflected { denominator - rem } else { rem } * self.grid;
        let nearest = (scaled + denominator / 2) / denominator;
        let base = usize::try_from(nearest).expect("within the grid") * taps * 3;
        let x =
            ((scaled as f64 - (nearest * denominator) as f64) / (denominator as f64 * NODE)) as f32;
        let past = whole + 1;
        let start = past.saturating_sub(self.reach);
        let before = self.reach.saturating_sub(past);
        let len = (taps - before).min(pcm.len() - start);
        let first = if reverse {
            pcm.len() - start - len
        } else {
            start
        };
        let skip = if reflected {
            taps - len - before
        } else {
            before
        };
        let pcm = &pcm[first..first + len];
        let i = base + skip;
        let center = &self.rows[i..i + len];
        let slope = &self.rows[i + taps..i + taps + len];
        let curve = &self.rows[i + 2 * taps..i + 2 * taps + len];
        match (reverse ^ reflected, scaled == nearest * denominator) {
            (true, true) => convolve::<true, true>(pcm, center, slope, curve, x),
            (true, false) => convolve::<true, false>(pcm, center, slope, curve, x),
            (false, true) => convolve::<false, true>(pcm, center, slope, curve, x),
            (false, false) => convolve::<false, false>(pcm, center, slope, curve, x),
        }
    }
}

/// A wide decimator has thousands of taps. Bound each f32 reduction
/// to one short strip, then combine the strips at double precision.
#[expect(clippy::cast_possible_truncation, reason = "round the last sum to PCM")]
fn convolve<const REVERSE: bool, const EXACT: bool>(
    frames: &[Frame],
    center: &[f32],
    slope: &[f32],
    curve: &[f32],
    x: f32,
) -> Frame {
    const WIDTH: usize = 384;
    if center.len() <= WIDTH {
        return dot::<REVERSE, EXACT>(frames, center, slope, curve, x);
    }
    let mut both = [0.0_f64; 2];
    for start in (0..center.len()).step_by(WIDTH) {
        let end = (start + WIDTH).min(center.len());
        let samples = if REVERSE {
            &frames[frames.len() - end..frames.len() - start]
        } else {
            &frames[start..end]
        };
        let pair = dot::<REVERSE, EXACT>(
            samples,
            &center[start..end],
            &slope[start..end],
            &curve[start..end],
            x,
        );
        both[0] += f64::from(pair[0]);
        both[1] += f64::from(pair[1]);
    }
    both.map(|v| v as f32)
}

/// The order of summation is fixed for a given source position.
/// Reverse the PCM walk, leaving the coefficients in the same order.
#[inline(never)]
fn dot<const REVERSE: bool, const AT_NODE: bool>(
    pcm: &[Frame],
    center: &[f32],
    slope: &[f32],
    curve: &[f32],
    x: f32,
) -> Frame {
    const N: usize = 8;
    let (remainder, frames) = if REVERSE {
        pcm.as_rchunks::<N>()
    } else {
        let (frames, remainder) = pcm.as_chunks::<N>();
        (remainder, frames)
    };
    let (center, last_a) = center.as_chunks::<N>();
    let (slope, last_b) = slope.as_chunks::<N>();
    let (curve, last_c) = curve.as_chunks::<N>();
    let mut sums = [[0.0_f32; 2]; N];
    for (i, ((center, slope), curve)) in center.iter().zip(slope).zip(curve).enumerate() {
        let group = &frames[if REVERSE { frames.len() - 1 - i } else { i }];
        for k in 0..N {
            let w = if AT_NODE {
                center[k]
            } else {
                center[k] + x * (slope[k] + x * curve[k])
            };
            let frame = group[if REVERSE { N - 1 - k } else { k }];
            sums[k][0] += frame[0] * w;
            sums[k][1] += frame[1] * w;
        }
    }
    let mut both = [0.0_f32; 2];
    for lane in sums {
        both[0] += lane[0];
        both[1] += lane[1];
    }
    for (k, ((center, slope), curve)) in last_a.iter().zip(last_b).zip(last_c).enumerate() {
        let w = if AT_NODE {
            *center
        } else {
            center + x * (slope + x * curve)
        };
        let frame = remainder[if REVERSE { remainder.len() - 1 - k } else { k }];
        both[0] += frame[0] * w;
        both[1] += frame[1] * w;
    }
    both
}

#[cfg(test)]
mod tests {
    use super::Band;

    #[test]
    fn every_width_has_a_unique_slot_and_the_whole_set_fits() {
        // Exact multiples of 1/32 for widths 1 to 2. Double that
        // interval each time the lower end doubles.
        let mut bytes = 0;
        for slot in 0..=256 {
            let width = (32_u64 + slot % 32) << (slot / 32);
            let band = Band::for_step(width, 32)
                .unwrap()
                .unwrap_or_else(|| Band::for_step(1, 2).unwrap().unwrap());
            assert_eq!(band.index() as u64, slot);
            bytes += band.count() * size_of::<f32>();
            if slot > 0 {
                let just_before = Band::for_step(width * 65_537 - 1, 32 * 65_537)
                    .unwrap()
                    .unwrap();
                assert_eq!(just_before, band);
            }
        }
        assert_eq!(bytes, 47_906_712);
    }
}
