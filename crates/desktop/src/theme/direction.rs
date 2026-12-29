//! The drawings under review. The track palette, its meaning
//! and the increased-contrast treatment belong to all of them.

use super::{Theme, oklch_mapped};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Look {
    #[default]
    Original,
    Relay,
    Folio,
    Orbit,
}

/// Folio II keeps the same paper and editing tools. Its indexed console
/// is a separate choice so changing drawings never changes the song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Study {
    First(Look),
    FolioII,
}

impl Study {
    pub(crate) const DESKTOP: Self = Self::First(Look::Orbit);

    pub(crate) const ALL: [Self; 5] = [
        Self::First(Look::Original),
        Self::First(Look::Relay),
        Self::First(Look::Folio),
        Self::FolioII,
        Self::First(Look::Orbit),
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::First(Look::Original) => "Original",
            Self::First(Look::Relay) => "Relay",
            Self::First(Look::Folio) => "Folio",
            Self::FolioII => "Folio II",
            Self::First(Look::Orbit) => "Orbit",
        }
    }

    pub(crate) fn surface(self, dark: bool) -> Theme {
        match self {
            Self::First(look) => look.surface(dark),
            Self::FolioII => Theme {
                indexed: true,
                ..Look::Folio.surface(dark)
            },
        }
    }
}

impl Look {
    fn surface(self, dark: bool) -> Theme {
        let base = Theme::of(dark);
        // In each column: surround, console, display, key, hover, latch, rule.
        let (hue, tint, shades) = match (self, dark) {
            (Self::Original, _) => return base,
            (Self::Relay, true) => (248., 0.009, [0.15, 0.212, 0.119, 0.28, 0.34, 0.38, 0.36]),
            (Self::Relay, false) => (248., 0.009, [0.925, 0.965, 0.994, 0.88, 0.84, 0.79, 0.74]),
            (Self::Folio, true) => (72., 0.006, [0.202, 0.23, 0.184, 0.26, 0.31, 0.37, 0.355]),
            (Self::Folio, false) => (79., 0.009, [0.951, 0.975, 0.992, 0.91, 0.86, 0.81, 0.805]),
            (Self::Orbit, true) => (268., 0.012, [0.161, 0.235, 0.135, 0.28, 0.345, 0.385, 0.32]),
            (Self::Orbit, false) => (268., 0.01, [0.90, 0.955, 0.99, 0.87, 0.83, 0.79, 0.81]),
        };
        let [ground, panel, well, control, over_control, on, line] =
            shades.map(|l| oklch_mapped(l, tint, hue));
        Theme {
            look: self,
            ground,
            panel,
            well,
            control,
            over_control,
            on,
            line,
            ..base
        }
    }
}

impl Theme {
    pub(crate) fn dark(&self) -> bool {
        self.is_dark
    }

    pub(crate) fn high_contrast(self) -> bool {
        self.high_contrast
    }

    /// Continuous scales and square keys, ruled paper, or a bank of
    /// rounded switches. The original radii remain on the reference.
    pub(crate) fn edge(self, original: f32) -> f32 {
        match self.look {
            Look::Original => original,
            Look::Relay => 1.0,
            Look::Folio => 2.0,
            Look::Orbit => (original * 1.9).min(16.0),
        }
    }

    pub(crate) fn mixer_edge(self) -> f32 {
        if self.look == Look::Orbit {
            8.0
        } else {
            self.edge(0.0)
        }
    }

    pub(crate) fn stepper(self) -> rune::Color {
        if self.look == Look::Folio {
            self.panel
        } else {
            self.control
        }
    }

    pub(crate) fn readout(self) -> rune::Color {
        if self.look == Look::Folio {
            self.panel
        } else {
            self.well
        }
    }

    pub(crate) fn legend(self) -> super::TextStyle {
        match self.look {
            Look::Original => super::legend(),
            Look::Relay => typeface(10.0, 600., 0.6).mono(),
            Look::Folio => typeface(10.0, 650., 1.2),
            Look::Orbit => typeface(10., 600., 0.7),
        }
    }

    pub(crate) fn device_title(self) -> super::TextStyle {
        match self.look {
            Look::Original => super::label(),
            Look::Relay => self.label(),
            _ => self.title(),
        }
    }

    pub(crate) fn index(self) -> super::TextStyle {
        if self.indexed {
            typeface(10.5, 620., 0.1).mono()
        } else {
            self.legend()
        }
    }

    pub(crate) fn strip_title(self) -> super::TextStyle {
        if self.indexed {
            typeface(12.5, 640., -0.2)
        } else {
            self.title()
        }
    }

    pub(crate) fn title(self) -> super::TextStyle {
        match self.look {
            Look::Original => super::title(),
            Look::Relay => typeface(12., 620., -0.25).mono(),
            Look::Folio => typeface(14., 620., -0.3),
            Look::Orbit => typeface(13., 610., -0.1),
        }
    }

    pub(crate) fn clock(self) -> super::TextStyle {
        match self.look {
            Look::Original => super::clock(),
            Look::Relay => typeface(17., 630., -0.5).mono(),
            Look::Folio => typeface(24., 520., -0.9),
            Look::Orbit => typeface(20., 590., -0.55),
        }
    }

    pub(crate) fn number(self) -> super::TextStyle {
        match self.look {
            Look::Original => super::number(),
            Look::Relay => typeface(12., 590., -0.2).mono(),
            Look::Folio => typeface(13., 620., -0.2),
            Look::Orbit => typeface(12.5, 600., 0.),
        }
    }

    pub(crate) fn label(self) -> super::TextStyle {
        match self.look {
            Look::Original => super::label(),
            Look::Relay => typeface(11.5, 550., 0.),
            Look::Folio => typeface(12., 520., -0.1),
            Look::Orbit => typeface(12., 560., -0.15),
        }
    }

    pub(crate) fn keycap(self) -> super::TextStyle {
        match self.look {
            Look::Original => super::keycap(),
            Look::Relay => typeface(11., 580., -0.3).mono(),
            Look::Folio => typeface(11., 600., -0.15),
            Look::Orbit => typeface(11.5, 620., 0.),
        }
    }

    pub(crate) fn heading(self) -> super::TextStyle {
        match self.look {
            Look::Original => super::heading(),
            Look::Relay => typeface(15., 670., -0.3).mono(),
            Look::Folio => typeface(18., 620., -0.55),
            Look::Orbit => typeface(16., 640., -0.35),
        }
    }
}

fn typeface(size: f32, weight: f32, spacing: f32) -> super::TextStyle {
    super::TextStyle::new(size, weight)
        .tracking(spacing)
        .features(super::DIGITS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Color;

    fn contrast(one: Color, other: Color) -> f32 {
        let [x, y] = [one, other].map(|c| c.luminance() + 0.05);
        x.max(y) / x.min(y)
    }

    #[test]
    fn every_study_meets_the_same_reading_and_signal_thresholds() {
        for look in Study::ALL {
            for dark in [false, true] {
                let plain = look.surface(dark);
                for t in [plain, plain.stronger()] {
                    let high = t != plain;
                    let sources = [t.panel, t.well, t.ground, t.control];
                    let legibility = if high { 7. } else { 4.5 };
                    for base in sources.into_iter().chain([t.on, t.over_control]) {
                        let name = contrast(t.text, base);
                        let other = contrast(t.quiet, base);
                        assert!(name >= 7., "{look:?} {dark} name {name}");
                        assert!(other >= legibility, "{look:?} {dark} label {other}");
                    }
                    let colored_label = if t.look == Look::Original {
                        4.5
                    } else {
                        legibility
                    };
                    for base in sources {
                        let record = contrast(t.red, base);
                        assert!(record >= colored_label, "{look:?} {dark} record {record}");
                        if high {
                            let rule = contrast(t.line, base);
                            assert!(rule >= 3., "{look:?} {dark} rule {rule}");
                        }
                    }
                    for hue in 0..360 {
                        let paint = t.paint(hue);
                        for base in sources {
                            let ratio = contrast(paint.signal, base);
                            assert!(ratio >= 3., "{look:?} {dark} signal {hue} {ratio}");
                            assert!(contrast(paint.drawn, base) >= 3.);
                        }
                        assert!(contrast(paint.ink, paint.signal) >= colored_label);
                        assert!(contrast(paint.drawn, paint.idle) >= 3.);
                        assert!(contrast(t.text, paint.idle) >= 7.);
                        for velocity in [0., 0.5, 1.] {
                            let face = t.sounding_note(paint, velocity);
                            assert!(contrast(paint.ink, face) >= 7.);
                        }
                    }
                }
            }
        }
    }
}
