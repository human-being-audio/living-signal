//! Every color and text size. Views have none of their own.
//!
//! Color is signal. What belongs to the program is gray. The color of a track is where its
//! sound is: in full where it is heard right now, dimmed where it waits, and gone where it
//! is muted. The mix is all of them together, which is white. Red is recording or over,
//! and nothing else.

mod direction;

use project::HUES as OFFERED;
use rune::{Color, TextStyle, oklch_mapped};

pub(crate) use direction::{Look, Study};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub(crate) look: Look,
    pub(crate) indexed: bool,
    /// Between everything.
    pub ground: Color,
    /// What things are on: the transport, the strips, an editor.
    pub panel: Color,
    /// Behind a signal, so that it stands out the most.
    pub well: Color,
    /// Something that can be pressed.
    pub control: Color,
    /// The same, under the pointer.
    pub over_control: Color,
    /// Something of ours that is on, such as the view that is shown.
    pub on: Color,
    /// Where the song is, and the mix.
    pub progress: Color,
    pub line: Color,
    /// Names, and anything read from a distance.
    pub text: Color,
    /// Everything else that is written.
    pub quiet: Color,
    /// Recording, or over full scale. Nothing else.
    pub red: Color,
    is_dark: bool,
    high_contrast: bool,
}

/// What a track looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// Its sound, while it is heard.
    pub signal: Color,
    /// On top of that.
    pub ink: Color,
    /// A clip that waits, and the same under the pointer.
    pub idle: Color,
    pub over_idle: Color,
    /// What is drawn in such a clip.
    pub drawn: Color,
}

/// How light and how strong a hue is, in the dark and in the light. They are as far apart
/// in how light they are as their colors allow, which is what is left to those who see
/// fewer of them. What is in between is mixed.
const HUES: [(f32, [f32; 2], [f32; 2]); 11] = [
    (60.0, [0.78, 0.155], [0.56, 0.130]),
    (92.0, [0.88, 0.155], [0.555, 0.112]),
    (122.0, [0.86, 0.155], [0.585, 0.141]),
    (150.0, [0.74, 0.155], [0.51, 0.140]),
    (178.0, [0.82, 0.149], [0.56, 0.102]),
    (208.0, [0.72, 0.123], [0.49, 0.084]),
    (238.0, [0.78, 0.127], [0.55, 0.122]),
    (264.0, [0.66, 0.155], [0.46, 0.150]),
    (292.0, [0.72, 0.155], [0.52, 0.150]),
    (320.0, [0.63, 0.155], [0.43, 0.150]),
    (345.0, [0.76, 0.155], [0.55, 0.150]),
];

/// What people call the hue that is nearest to one, of those that are offered.
#[must_use]
pub fn name_of(hue: u16) -> &'static str {
    const NAMES: [&str; 11] = [
        "Green", "Pink", "Yellow", "Sky", "Purple", "Amber", "Cyan", "Lime", "Blue", "Teal",
        "Violet",
    ];
    let away = |&(offered, _): &(u16, &str)| {
        let around = offered.abs_diff(hue % 360);
        around.min(360 - around)
    };
    let named = OFFERED.into_iter().zip(NAMES);
    named.min_by_key(away).map_or("", |(_, name)| name)
}

/// How much light a color can give for white on it to be 4.6 times as light.
const MOST: f32 = 1.05 / 4.6 - 0.05;

impl Theme {
    #[must_use]
    pub fn of(is_dark: bool) -> Self {
        let gray = |lightness| oklch_mapped(lightness, 0.0, 0.0);
        if is_dark {
            Self {
                look: Look::Original,
                indexed: false,
                high_contrast: false,
                ground: gray(0.185),
                panel: gray(0.225),
                well: gray(0.145),
                control: gray(0.275),
                over_control: gray(0.33),
                on: gray(0.385),
                progress: gray(0.97),
                line: gray(0.32),
                text: gray(0.96),
                quiet: gray(0.77),
                red: oklch_mapped(0.68, 0.2, 25.0),
                is_dark,
            }
        } else {
            Self {
                look: Look::Original,
                indexed: false,
                high_contrast: false,
                ground: gray(0.91),
                panel: gray(0.945),
                well: gray(0.985),
                control: gray(0.875),
                over_control: gray(0.83),
                on: gray(0.79),
                progress: gray(0.2),
                line: gray(0.80),
                text: gray(0.2),
                quiet: gray(0.39),
                red: oklch_mapped(0.49, 0.195, 27.0),
                is_dark,
            }
        }
    }

    /// The same for those who ask their system for more contrast. Whatever is written is
    /// as strong as can be, and whatever can be pressed has an edge.
    #[must_use]
    pub fn stronger(self) -> Self {
        let gray = |lightness| oklch_mapped(lightness, 0.0, 0.0);
        let (text, quiet, line) = if self.is_dark {
            (gray(1.0), gray(0.90), gray(0.66))
        } else {
            (gray(0.0), gray(0.25), gray(0.52))
        };
        let red = match (self.look, self.is_dark) {
            (Look::Original, _) => self.red,
            (_, true) => oklch_mapped(0.81, 0.19, 25.0),
            (_, false) => oklch_mapped(0.35, 0.16, 27.0),
        };
        Self {
            high_contrast: true,
            line,
            text,
            red,
            quiet,
            ..self
        }
    }

    /// Neutral graphite and porcelain surfaces for the full-height
    /// editor and its transport. The hue and contrast of a track stay
    /// the same in the Launcher. Increased-contrast edges stay put too.
    pub(crate) fn instrument(self) -> Self {
        if self.look != Look::Original {
            return self;
        }
        let gray = |l| oklch_mapped(l, 0.008, 263.0);
        let [base, panel, well, control, hover, on] = if self.is_dark {
            [0.189, 0.23, 0.15, 0.275, 0.335, 0.385]
        } else {
            [0.91, 0.955, 0.985, 0.88, 0.83, 0.79]
        };
        Self {
            ground: gray(base),
            panel: gray(panel),
            well: gray(well),
            control: gray(control),
            over_control: gray(hover),
            on: gray(on),
            ..self
        }
    }

    /// The inverted keys are still legible below the pointer, in
    /// particular the dark key on the light ground.
    pub(crate) fn over_key(&self) -> Color {
        self.text.mix(self.quiet, 0.56)
    }

    /// White keys, lettering and the top of the black keys. Keep the
    /// naturals below the brightness of the text on a dark stage.
    pub(crate) fn piano(&self) -> (Color, Color, Color) {
        if self.is_dark {
            (self.quiet.mix(self.control, 0.24), self.well, self.control)
        } else {
            (self.well, self.text, self.quiet)
        }
    }

    /// Even the small note names should clear 7:1. Keep the hue and
    /// move the ground only as far as this takes, in linear light.
    pub(crate) fn note_ground(&self, paint: Paint) -> Color {
        let ink = paint.ink.luminance() + 0.05;
        let signal = paint.signal.luminance() + 0.05;
        if signal.max(ink) >= 7.0 * signal.min(ink) {
            return paint.signal;
        }
        let target = if self.is_dark { ink * 7.01 } else { ink / 7.01 };
        let amount = (target - signal) / (self.text.luminance() + 0.05 - signal);
        paint.signal.mix(self.text, amount.clamp(0.0, 1.0))
    }

    /// A harder attack brings more of the signal up to the surface.
    /// Muted tracks keep their neutral face, whatever the attack.
    pub(crate) fn sounding_note(&self, paint: Paint, velocity: f32) -> Color {
        if paint.ink == self.text {
            return paint.signal;
        }
        let mut light = paint;
        if self.is_dark {
            let [l, a, b, alpha] = light.signal.to_oklab();
            light.signal = Color::from_oklab_mapped([
                (l + 0.04 + 0.09 * velocity).min(0.94),
                a * 1.13,
                b * 1.13,
                alpha,
            ]);
        } else {
            light.signal = light.signal.mix(self.text, 0.15 * velocity);
        }
        self.note_ground(light)
    }

    /// What a track of some hue looks like while it can be heard.
    #[must_use]
    pub fn paint(&self, hue: u16) -> Paint {
        let hue = f32::from(hue);
        let next = HUES.iter().position(|&(at, ..)| at > hue).unwrap_or(0);
        let (before, next) = (HUES[(next + HUES.len() - 1) % HUES.len()], HUES[next]);
        let around = |angle: f32| angle.rem_euclid(360.0);
        let along = around(hue - before.0) / around(next.0 - before.0);
        let (one, other) = if self.is_dark {
            (before.1, next.1)
        } else {
            (before.2, next.2)
        };
        let mix = |part: usize| one[part] + (other[part] - one[part]) * along;
        let color = |lightness, strength| oklch_mapped(lightness, strength, hue);
        // Whoever writes on it in white can be read, also on what is mixed.
        let mut lightness = mix(0);
        if !self.is_dark {
            while color(lightness, mix(1)).luminance() > MOST {
                lightness -= 0.005;
            }
        }
        let signal = color(lightness, mix(1));
        let mut paint = if self.is_dark {
            Paint {
                signal,
                ink: oklch_mapped(0.16, 0.0, 0.0),
                idle: color(0.325, 0.06),
                over_idle: color(0.38, 0.07),
                drawn: signal,
            }
        } else {
            Paint {
                signal,
                ink: oklch_mapped(1.0, 0.0, 0.0),
                idle: color(0.88, 0.045),
                over_idle: color(0.835, 0.055),
                drawn: color(lightness - 0.08, mix(1)),
            }
        };
        if self.high_contrast && self.look != Look::Original {
            paint.signal = self.note_ground(paint);
        }
        paint
    }

    /// The same for one that nobody hears.
    #[must_use]
    pub const fn hushed(&self) -> Paint {
        Paint {
            signal: self.on,
            ink: self.text,
            idle: self.control,
            over_idle: self.over_control,
            drawn: self.quiet,
        }
    }
}

/// Digits are all as wide as each other, so that numbers don't jitter.
const DIGITS: &str = "'tnum' 1";

#[must_use]
pub fn label() -> TextStyle {
    TextStyle::new(12.0, 500.0).features(DIGITS)
}

/// The name of a track, or whatever else is over a whole column or a panel.
#[must_use]
pub fn title() -> TextStyle {
    TextStyle::new(13.0, 600.0).features(DIGITS)
}

#[must_use]
pub fn small() -> TextStyle {
    TextStyle::new(11.0, 400.0).features(DIGITS)
}

/// Numbers on a scale.
#[must_use]
pub fn tiny() -> TextStyle {
    TextStyle::new(9.5, 500.0).features(DIGITS)
}

/// A pitch on a key or on a note.
pub(crate) fn keycap() -> TextStyle {
    TextStyle::new(11.5, 550.0).features(DIGITS)
}

#[must_use]
pub fn clock() -> TextStyle {
    TextStyle::new(19.0, 550.0)
        .mono()
        .tracking(-0.6)
        .features(DIGITS)
}

/// Figures in a stepper or on the ruler.
pub(crate) fn number() -> TextStyle {
    TextStyle::new(12.0, 550.0)
        .mono()
        .tracking(-0.25)
        .features(DIGITS)
}

pub(crate) fn legend() -> TextStyle {
    TextStyle::new(10.0, 600.0).tracking(1.0).features(DIGITS)
}

pub(crate) fn heading() -> TextStyle {
    TextStyle::new(16.0, 600.0).tracking(-0.3).features(DIGITS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2's contrast ratio.
    fn contrast(one: Color, other: Color) -> f32 {
        let [one, other] = [one, other].map(|color| color.luminance() + 0.05);
        one.max(other) / one.min(other)
    }

    #[test]
    fn the_keys_and_note_names_are_legible_on_every_track() {
        for dark in [false, true] {
            let plain = Theme::of(dark);
            for theme in [plain, plain.stronger()] {
                let (white, black, _) = theme.piano();
                for (ink, ground) in [
                    (black, white),
                    (theme.well, theme.text),
                    (theme.well, theme.quiet),
                ] {
                    assert!(contrast(ink, ground) >= 7.0);
                }
                let check = |paint: Paint| {
                    let sounding = theme.note_ground(paint);
                    assert!(contrast(paint.ink, sounding) >= 7.0);
                    assert!(contrast(theme.text, paint.idle) >= 7.0);
                };
                check(theme.hushed());
                for hue in 0..360 {
                    check(theme.paint(hue));
                }
            }
        }
    }

    #[test]
    fn the_instrument_keeps_labels_and_signals_clear() {
        for dark in [false, true] {
            let base = Theme::of(dark);
            for (theme, quiet) in [
                (base.instrument(), 4.5),
                (base.stronger().instrument(), 7.0),
            ] {
                let (bed, legend, cap) = theme.piano();
                assert!(contrast(legend, bed) >= 7.0);
                assert!(contrast(cap, bed) >= 3.0, "sharp key on {bed:?}");
                for under in [
                    theme.panel,
                    theme.well,
                    theme.ground,
                    theme.control,
                    theme.on,
                ] {
                    assert!(contrast(theme.text, under) >= 7.0);
                    assert!(contrast(theme.quiet, under) >= quiet, "{dark}, {under:?}");
                }
                for key in [theme.text, theme.over_key(), theme.quiet] {
                    assert!(contrast(theme.well, key) >= 7.0, "{dark}, {key:?}");
                }
                let muted = theme.hushed();
                for velocity in [0.0, 0.5, 1.0] {
                    assert_eq!(theme.sounding_note(muted, velocity), muted.signal);
                }
                for hue in 0..360 {
                    let paint = theme.paint(hue);
                    for velocity in [0.0, 0.25, 0.5, 0.75, 1.0] {
                        let face = theme.sounding_note(paint, velocity);
                        assert!(
                            contrast(paint.ink, face) >= 7.0,
                            "{dark}, {hue}, {velocity}"
                        );
                    }
                    for under in [theme.well, theme.panel, theme.ground, theme.control] {
                        assert!(contrast(paint.drawn, under) >= 3.0, "{dark}, {hue}");
                        assert!(contrast(paint.signal, under) >= 3.0, "{dark}, {hue}");
                    }
                }
            }
        }
    }

    #[test]
    fn who_asks_for_more_contrast_gets_it() {
        for dark in [true, false] {
            let theme = Theme::of(dark).stronger();
            for ground in [theme.ground, theme.panel, theme.well, theme.control] {
                let quiet = contrast(theme.quiet, ground);
                assert!(quiet >= 7.0, "the rest, dark {dark}: {quiet}");
                let line = contrast(theme.line, ground);
                assert!(line >= 3.0, "a line, dark {dark}: {line}");
            }
        }
    }

    #[test]
    fn everything_written_can_be_read_in_both_themes() {
        for dark in [true, false] {
            let theme = Theme::of(dark);
            let under = [
                theme.ground,
                theme.panel,
                theme.well,
                theme.control,
                theme.over_control,
                theme.on,
            ];
            for ground in under {
                let [text, quiet] = [theme.text, theme.quiet].map(|ink| contrast(ink, ground));
                assert!(text >= 7.0, "names, dark {dark}: {text}");
                assert!(quiet >= 4.5, "the rest, dark {dark}: {quiet}");
            }
            for ground in [theme.ground, theme.panel, theme.well, theme.control] {
                let red = contrast(theme.red, ground);
                assert!(red >= 4.5, "red, dark {dark}: {red}");
            }
            // Shapes need less than text does.
            assert!(contrast(theme.progress, theme.on) >= 3.0);
        }
    }

    /// Whatever hue somebody chooses, also one that we don't offer.
    #[test]
    fn everything_on_a_color_can_be_read_whatever_color_it_is() {
        for dark in [true, false] {
            let theme = Theme::of(dark);
            for hue in 0..360 {
                let paint = theme.paint(hue);
                let what = format!("hue {hue}, dark {dark}");
                for idle in [paint.idle, paint.over_idle] {
                    assert!(
                        contrast(theme.text, idle) >= 7.0,
                        "a clip that waits, {what}"
                    );
                }
                let ink = contrast(paint.ink, paint.signal);
                assert!(ink >= 4.5, "a clip that plays, {what}: {ink}");
                // A signal is a shape, wherever it is.
                for ground in [theme.well, theme.panel, theme.ground, theme.control] {
                    let signal = contrast(paint.signal, ground);
                    assert!(signal >= 3.0, "a signal, {what}: {signal}");
                }
                let drawn = contrast(paint.drawn, paint.idle);
                assert!(drawn >= 3.0, "what is in a clip, {what}: {drawn}");
            }
            let hushed = theme.hushed();
            assert!(contrast(hushed.ink, hushed.signal) >= 7.0);
            assert!(contrast(theme.text, hushed.idle) >= 7.0);
            assert!(contrast(hushed.drawn, hushed.idle) >= 3.0);
        }
    }

    /// How a color looks to somebody who lacks one of the three kinds of cones, after
    /// Machado, Oliveira and Fernandes, 2009. The first is everybody else.
    const EYES: [[[f32; 3]; 3]; 4] = [
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        [
            [0.152_286, 1.052_583, -0.204_868],
            [0.114_503, 0.786_281, 0.099_216],
            [-0.003_882, -0.048_116, 1.051_998],
        ],
        [
            [0.367_322, 0.860_646, -0.227_968],
            [0.280_085, 0.672_501, 0.047_413],
            [-0.011_820, 0.042_940, 0.968_881],
        ],
        [
            [1.255_528, -0.076_749, -0.178_779],
            [-0.078_411, 0.930_809, 0.147_602],
            [0.004_733, 0.691_367, 0.303_900],
        ],
    ];

    /// How far apart two colors are to some eyes, in hundredths of Oklab.
    fn apart(eyes: &[[f32; 3]; 3], one: Color, other: Color) -> f32 {
        let lab = |color: Color| {
            let linear = [color.r, color.g, color.b];
            let sum = |row: [f32; 3], of: [f32; 3]| -> f32 {
                row.iter().zip(of).map(|(part, of)| part * of).sum()
            };
            let seen = eyes.map(|row| sum(row, linear).clamp(0.0, 1.0));
            let cone = |row| libm::cbrtf(sum(row, seen));
            let l = cone([0.412_221_46, 0.536_332_55, 0.051_445_995]);
            let m = cone([0.211_903_5, 0.680_699_5, 0.107_396_96]);
            let s = cone([0.088_302_46, 0.281_718_85, 0.629_978_7]);
            [
                0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
                1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
                0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
            ]
        };
        let (one, other) = (lab(one), lab(other));
        let sum: f32 = one.iter().zip(other).map(|(a, b)| (a - b) * (a - b)).sum();
        100.0 * sum.sqrt()
    }

    /// 8 is what it takes to tell two marks apart that touch, and 15 is plainly another
    /// color. Every track has its name as well, so color is never all there is.
    #[test]
    fn neighbors_can_be_told_apart_by_everybody() {
        for dark in [true, false] {
            let theme = Theme::of(dark);
            let signal = |hue| theme.paint(hue).signal;
            for (at, &hue) in OFFERED.iter().enumerate() {
                let next = OFFERED[(at + 1) % OFFERED.len()];
                for (kind, eyes) in EYES.iter().enumerate() {
                    let far = apart(eyes, signal(hue), signal(next));
                    let least = if kind == 0 { 15.0 } else { 8.0 };
                    let who = format!("{hue} and {next}, eyes {kind}, dark {dark}: {far}");
                    assert!(far >= least, "{who}");
                }
                // None of them looks like recording.
                let far = apart(&EYES[0], signal(hue), theme.red);
                assert!(far >= 12.0, "{hue} and red, dark {dark}: {far}");
            }
        }
    }

    /// A hue between two others is between them, all the way around.
    #[test]
    fn hues_go_all_the_way_around() {
        let theme = Theme::of(true);
        for hue in 0..360 {
            let next = theme.paint((hue + 1) % 360).signal;
            let far = apart(&EYES[0], theme.paint(hue).signal, next);
            assert!(far < 2.0, "{hue}: {far}");
        }
    }
}
