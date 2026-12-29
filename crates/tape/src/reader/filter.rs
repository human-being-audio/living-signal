//! A short, windowed sinc for the monitor. Its right half has to arrive before
//! we can play the centre. Leave the long filter for recordings.

use sound::Frame;
use std::f64::consts::PI;

const PLACES: u32 = 1024;

#[derive(Debug)]
pub(crate) struct Filter {
    pub(crate) reach: usize,
    weights: Box<[f64]>,
    passes_whole: bool,
}

/// Modified Bessel function of order zero for a Kaiser window.
fn window(x: f64) -> f64 {
    let mut total = 1.0;
    let mut term = 1.0;
    for n in 1..32 {
        let factor = x * 0.5 / f64::from(n);
        term *= factor * factor;
        total += term;
        if term < total * 1e-17 {
            break;
        }
    }
    total
}

fn weight(x: f64, width: f64, cutoff: f64) -> f64 {
    let fraction = x / width;
    if fraction.abs() >= 1.0 {
        return 0.0;
    }
    let angle = PI * x * cutoff;
    let sinc = if angle == 0.0 {
        1.0
    } else {
        libm::sin(angle) / angle
    };
    sinc * window(11.0 * (1.0 - fraction * fraction).sqrt())
}

impl Filter {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the ratio is bounded below"
    )]
    pub(crate) fn new(input: u32, output: u32) -> Self {
        // At 44.1 kHz there is less space above 20 kHz for the filter to fall
        // away. When reducing the rate, fit that fall below the new Nyquist.
        let lower = input.min(output);
        let width = if lower < 48_000 { 42.0 } else { 24.0 };
        let (width, cutoff) = if input > output {
            (2.0 * width, if lower < 48_000 { 0.955 } else { 0.92 })
        } else {
            (width, 1.0)
        };
        let scale = (f64::from(lower) / f64::from(input)).max(1.0 / 64.0);
        let reach = (width / scale).ceil() as u32;
        let mut weights = Vec::with_capacity((PLACES as usize + 1) * reach as usize * 2);
        for place in 0..=PLACES {
            let first = weights.len();
            let within = f64::from(place) / f64::from(PLACES);
            for tap in 0..2 * reach {
                let offset = f64::from(tap) + 1.0 - f64::from(reach) - within;
                weights.push(weight(offset * scale, width, cutoff));
            }
            let row = &mut weights[first..];
            let sum = row.iter().sum::<f64>();
            for value in row {
                *value /= sum;
            }
        }
        Self {
            reach: reach as usize,
            passes_whole: input <= output,
            weights: weights.into_boxed_slice(),
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a place within the copied samples, and a frame of sound"
    )]
    pub(crate) fn at(&self, frames: &[Frame], offset: f64) -> Frame {
        let within = offset.fract() * f64::from(PLACES);
        if self.passes_whole && within == 0.0 {
            return frames[offset as usize];
        }
        let taps = 2 * self.reach;
        let samples = &frames[offset as usize + 1 - self.reach..][..taps];
        let both = &self.weights[within as usize * taps..][..taps * 2];
        let (before, after) = both.split_at(taps);
        let mut out = [0.0; 2];
        for ((frame, a), b) in samples.iter().zip(before).zip(after) {
            let weight = a + (b - a) * within.fract();
            out[0] += f64::from(frame[0]) * weight;
            out[1] += f64::from(frame[1]) * weight;
        }
        out.map(|value| value as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::Filter;

    #[test]
    fn a_whole_place_does_not_hear_its_neighbours() {
        let mut samples = [[0.0; 2]; 64];
        samples[31] = [1.0; 2];
        let filter = Filter::new(48_000, 48_000);
        assert_eq!(filter.at(&samples, 32.0).map(f32::to_bits), [0; 2]);
    }
}
