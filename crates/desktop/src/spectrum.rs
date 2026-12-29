//! How a sound is spread over low and high: a track in its color, in front of the mix.

use std::{
    cell::{Cell, RefCell},
    f32::consts::TAU,
    fmt::Write,
};

use rune::{Color, El, LineCap, Pixels, Shape, canvas, el, text};
use studio::{MOMENT, Studio};

use crate::theme::{self, Theme};

/// One column for a band. They are equally far apart to an ear.
const BANDS: usize = 160;
const ROWS: usize = 80;

const LOWEST: f32 = 25.0;
const HIGHEST: f32 = 20_000.0;

/// What is at the bottom and at the top, in decibels.
const FLOOR: f32 = -78.0;
const TOP: f32 = 0.0;

/// Music has less and less towards the top. So much is added for each octave above
/// 1 kHz, and taken away below it, so that all of it can be seen.
const TILT: f32 = 3.0;

/// How fast a band falls, in decibels for each look.
const FALL: f32 = 1.6;

/// Takes a moment of sound apart into bands.
struct Prism {
    /// The first half of a turn, for as many steps as there are samples.
    turns: Vec<[f32; 2]>,
    window: Vec<f32>,
}

impl Prism {
    #[expect(clippy::cast_precision_loss, reason = "it is only a few thousand")]
    fn new() -> Self {
        let turn = |at: usize| TAU * at as f32 / MOMENT as f32;
        Self {
            turns: (0..MOMENT / 2)
                .map(|at| [libm::cosf(turn(at)), -libm::sinf(turn(at))])
                .collect(),
            // A Hann window, so that a tone between two places doesn't smear over all.
            window: (0..MOMENT)
                .map(|at| 0.5 - 0.5 * libm::cosf(turn(at)))
                .collect(),
        }
    }

    /// How much there is at every step of `rate / MOMENT`, where a tone at full scale is 1.
    #[expect(clippy::cast_precision_loss, reason = "it is only a few thousand")]
    fn apart(&self, moment: &[f32]) -> Vec<f32> {
        let bits = MOMENT.ilog2();
        let mut all = vec![[0.0_f32; 2]; MOMENT];
        for (at, (side, window)) in moment.iter().zip(&self.window).enumerate() {
            all[at.reverse_bits() >> (usize::BITS - bits)][0] = side * window;
        }
        let mut half = 1;
        while half < MOMENT {
            let step = MOMENT / (half * 2);
            for block in all.chunks_exact_mut(half * 2) {
                let (low, high) = block.split_at_mut(half);
                for (at, (one, other)) in low.iter_mut().zip(high).enumerate() {
                    let [c, s] = self.turns[at * step];
                    let turned = [other[0] * c - other[1] * s, other[0] * s + other[1] * c];
                    *other = [one[0] - turned[0], one[1] - turned[1]];
                    *one = [one[0] + turned[0], one[1] + turned[1]];
                }
            }
            half *= 2;
        }
        // The window lets half of it through, and the other half is in the upper mirror.
        let whole = MOMENT as f32 / 4.0;
        let size = |[real, imaginary]: &[f32; 2]| libm::hypotf(*real, *imaginary) / whole;
        all[..MOMENT / 2].iter().map(size).collect()
    }
}

/// The pitch at a place from the left, from 0 to 1.
fn pitch(along: f32) -> f32 {
    LOWEST * libm::powf(HIGHEST / LOWEST, along)
}

/// How loud each band is, in decibels, with the tilt.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a place in a spectrum"
)]
fn bands(prism: &Prism, moment: &[f32], rate: u32) -> [f32; BANDS] {
    let sizes = prism.apart(moment);
    let step = rate as f32 / MOMENT as f32;
    std::array::from_fn(|band| {
        let side = |band: usize| pitch(band as f32 / BANDS as f32) / step;
        let (from, to) = (side(band), side(band + 1));
        let (first, last) = (from.floor() as usize, to.ceil() as usize);
        // The lowest bands are closer together than the steps, so they are in between.
        let here = if to - from < 1.0 {
            let (one, along) = (from as usize, from.fract());
            let there = |at: usize| sizes.get(at).copied().unwrap_or(0.0);
            there(one) + (there(one + 1) - there(one)) * along
        } else {
            let here = sizes.get(first..last.min(sizes.len())).unwrap_or_default();
            here.iter().copied().fold(0.0, f32::max)
        };
        let octaves = libm::log2f(pitch(band as f32 / BANDS as f32) / 1_000.0);
        20.0 * libm::log10f(here.max(1e-6)) + TILT * octaves
    })
}

/// One sound, as it is shown.
struct Shown {
    bands: [f32; BANDS],
    picture: Pixels,
}

impl Shown {
    fn new() -> Self {
        Self {
            bands: [FLOOR; BANDS],
            picture: Pixels::new(),
        }
    }

    /// Louder at once, and quieter slowly enough to be seen.
    fn see(&mut self, bands: Option<&[f32; BANDS]>) {
        let bands = bands.unwrap_or(&[FLOOR; BANDS]);
        for (held, &band) in self.bands.iter_mut().zip(bands) {
            *held = band.max(*held - FALL).clamp(FLOOR, TOP);
        }
        self.draw();
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a place in a small picture"
    )]
    fn draw(&self) {
        let mut rgba = vec![crate::waves::CLEAR; BANDS * ROWS];
        for (band, level) in self.bands.iter().enumerate() {
            let high = (level - FLOOR) / (TOP - FLOOR) * ROWS as f32;
            let top = ROWS as f32 - high;
            for row in top.floor() as usize..ROWS {
                let covered = (row as f32 + 1.0 - top).clamp(0.0, 1.0);
                // The edge is what counts, and what is under it is only there to fill.
                let edge = if row as f32 - top < 2.5 { 1.0 } else { 0.42 };
                rgba[row * BANDS + band][3] = (covered * edge * 255.0) as u8;
            }
        }
        self.picture
            .set(BANDS as u32, ROWS as u32, rgba.into_flattened());
    }

    fn is_silent(&self) -> bool {
        self.bands.iter().all(|&band| band <= FLOOR)
    }
}

/// The spectra of the mix and of the track whose devices are shown.
pub(crate) struct Spectra {
    prism: Prism,
    mix: Shown,
    track: Shown,
    which: RefCell<Option<u64>>,
    /// There was room for it when the window was drawn the last time.
    pub(crate) is_shown: Cell<bool>,
}

impl Default for Spectra {
    fn default() -> Self {
        Self {
            prism: Prism::new(),
            mix: Shown::new(),
            track: Shown::new(),
            which: RefCell::default(),
            is_shown: Cell::new(false),
        }
    }
}

impl Spectra {
    /// Take in the last moment, while the devices of some strip are shown.
    pub(crate) fn look(&mut self, studio: &Studio, shown: Option<usize>) {
        // Without room for it there is nobody who could see it. It has all it needs again a
        // moment after there is.
        let shown = shown.filter(|_| self.is_shown.get());
        let traces = studio.traces();
        let project = studio.project();
        let track = shown.and_then(|shown| project.tracks.get(shown));
        let track = track.map(|track| track.id.get());
        if self.which.replace(track) != track {
            self.track = Shown::new();
        }
        traces.listen(shown.is_some(), track);
        if shown.is_none() {
            return;
        }
        let is_on = studio.is_sounding();
        if !is_on && self.mix.is_silent() && self.track.is_silent() {
            return;
        }
        let rate = studio.sample_rate();
        let bands = |ear: Option<&studio::Ear>| {
            let ear = ear.filter(|_| is_on)?;
            Some(bands(&self.prism, &ear.moment(), rate))
        };
        let (mix, own) = (bands(traces.mix_ear()), bands(traces.track_ear()));
        self.mix.see(mix.as_ref());
        self.track.see(own.as_ref().filter(|_| track.is_some()));
    }

    /// Both, one in front of the other.
    pub(crate) fn view(&self, (width, height): (f32, f32), color: Color, theme: &Theme) -> El {
        let place =
            |hertz: f32| libm::log2f(hertz / LOWEST) / libm::log2f(HIGHEST / LOWEST) * width;
        let mut lines = String::new();
        let marks = [(100.0, "100"), (1_000.0, "1k"), (10_000.0, "10k")];
        for (hertz, _) in marks {
            let x = place(hertz).round() + 0.5;
            // Writing to text can't fail.
            let _always = write!(lines, "M{x} 0 V{height} ");
        }
        let lines = Shape::new().stroke_svg(&lines, 1.0, LineCap::Butt, theme.line);
        let words = marks.map(|(hertz, words)| {
            text(words)
                .font(theme::tiny())
                .color(theme.quiet)
                .absolute(place(hertz) + 3.0, 1.0)
        });
        let layer = |shown: &Shown, color| {
            el().absolute(0.0, 0.0)
                .size(width, height)
                .pixels(&shown.picture)
                .pixels_tint(color)
        };
        el().size(width, height)
            .fill(theme.well)
            .clip_rounded(3.0)
            .a11y_hidden()
            .child(canvas(lines).absolute(0.0, 0.0).size(width, height))
            .child(layer(&self.mix, theme.quiet.alpha(0.55)))
            .child(layer(&self.track, color))
            .children(words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone of some pitch, as loud as can be.
    #[expect(clippy::cast_precision_loss, reason = "it is only a few thousand")]
    fn tone(hertz: f32) -> Vec<f32> {
        let turn = |at: usize| TAU * (hertz * at as f32 / 48_000.0).fract();
        (0..MOMENT).map(|at| libm::sinf(turn(at))).collect()
    }

    #[test]
    #[expect(clippy::cast_precision_loss, reason = "there are 160")]
    fn a_tone_is_as_loud_as_it_is_and_nowhere_else() {
        let prism = Prism::new();
        for hertz in [60.0, 440.0, 1_000.0, 9_000.0] {
            let bands = bands(&prism, &tone(hertz), 48_000);
            let flat: Vec<f32> = (0..BANDS)
                .map(|band| {
                    let octaves = libm::log2f(pitch(band as f32 / BANDS as f32) / 1_000.0);
                    bands[band] - TILT * octaves
                })
                .collect();
            let own = |band: &usize| {
                let octaves = libm::log2f(pitch(*band as f32 / BANDS as f32) / hertz);
                octaves.abs() < 0.08
            };
            let near = |band: &usize| {
                let away = pitch(*band as f32 / BANDS as f32) - hertz;
                // A step is 12 Hz. The window lets less than a thousandth through ten of
                // them away.
                away.abs() < (hertz * 0.12).max(120.0)
            };
            let loudest = (0..BANDS).filter(own).map(|band| flat[band]);
            let loudest = loudest.fold(f32::MIN, f32::max);
            assert!(loudest.abs() < 1.5, "{hertz}: {loudest}");
            let others = (0..BANDS).filter(|band| !near(band)).map(|band| flat[band]);
            let others = others.fold(f32::MIN, f32::max);
            assert!(others < -60.0, "{hertz}: {others}");
        }
    }
}
