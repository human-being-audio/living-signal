//! Separate the gain the player set from the peak the track reached.
//! The markings, pointer and drag share the meter's original travel.

use super::{EDGE, Knob, MARKS, Theme, labels};
use crate::theme::Look;
use rune::{El, Shape, canvas, el, text};

#[derive(Clone, Copy)]
pub(super) struct Scale {
    pub(super) side: f32,
    pub(super) left: f32,
    pointer: f32,
    label: f32,
    tick: f32,
    value: f32,
    width: f32,
}

impl Scale {
    pub(super) fn new(width: f32, theme: &Theme) -> Self {
        match theme.look {
            Look::Folio if theme.indexed => Self {
                side: 8.,
                left: width - 25.,
                pointer: 21.,
                label: width - 59.,
                tick: width - 34.,
                value: 37.,
                width,
            },
            Look::Relay => Self {
                side: 10.,
                left: 9.,
                pointer: width - 25.,
                label: 41.,
                tick: 32.,
                value: 33.,
                width,
            },
            Look::Folio => Self {
                side: 4.,
                left: width - 20.,
                pointer: 24.,
                label: width - 56.,
                tick: width - 30.,
                value: 38.,
                width,
            },
            _ => Self {
                side: 7.,
                left: 12.,
                pointer: width - 24.,
                label: 40.,
                tick: 31.,
                value: 31.,
                width,
            },
        }
    }

    fn rail(self, travel: f32, t: &Theme) -> El {
        let units = Knob::Volume;
        let place = |db| (1. - units.share(db)) * travel;
        let x = self.pointer;
        let mut line = match t.look {
            Look::Folio if t.indexed => Shape::new()
                .rect([x - 2., 0., 4., travel], t.well)
                .rect([x - 0.5, 0., 1., travel], t.quiet),
            Look::Folio => Shape::new().rect([x - 1., 0., 2., travel], t.on),
            Look::Relay => Shape::new()
                .rect([x - 4., 0., 8., travel], t.well)
                .rect([x, 0., 1., travel], t.line),
            _ => Shape::new()
                .rounded_rect([x - 3., 0., 6., travel], 3., t.well)
                .rounded_rect([x - 1., 1., 2., travel - 2.], 1., t.line),
        };
        for mark in MARKS {
            let y = place(f32::from(mark)).round();
            let color = if mark == 0 { t.quiet } else { t.line };
            line = line.rect([self.tick, y, 6., 1.], color);
        }
        if t.indexed {
            let zero = place(0.).round();
            line = line.rect([x + 15., zero, self.tick - x - 30., 1.], t.line);
        }
        // Keep the small marks independent from the moving stereo peaks.
        if travel >= 70. {
            for n in (-18..=2_i8).map(|n| n * 3) {
                let y = place(f32::from(n)).round();
                let length = if n % 12 == 0 { 8. } else { 3. };
                let ink = if n == 0 { t.quiet } else { t.line };
                line = line
                    .rect([x - 7. - length, y, length, 1.], ink)
                    .rect([x + 7., y, length, 1.], ink);
            }
        }
        canvas(line)
            .absolute(0., EDGE)
            .size(self.width, travel)
            .a11y_hidden()
    }

    fn cap(self, y: f32, t: &Theme) -> El {
        let w = self.pointer;
        let key = match t.look {
            // The cut through the handle lines up with the scale at unity.
            Look::Folio if t.indexed => Shape::new()
                .rounded_rect([0., 0., 30., 14.], 2., t.panel)
                .rounded_rect([1., 1., 28., 12.], 1.5, t.text)
                .rect([1., 6., 28., 2.], t.panel)
                .rect([10., 3., 10., 1.], t.panel)
                .rect([10., 10., 10., 1.], t.panel),
            Look::Folio => Shape::new()
                .rect([1., 4., 28., 6.], t.panel)
                .rect([2., 6., 26., 2.], t.text)
                .rounded_rect([11., 3., 8., 8.], 4., t.text),
            Look::Relay => Shape::new()
                .rect([0., 0., 30., 14.], t.well)
                .rect([1., 1., 28., 12.], t.text)
                .rect([4., 3., 22., 1.], t.quiet)
                .rect([1., 6., 28., 2.], t.well)
                .rect([4., 10., 22., 1.], t.quiet),
            _ => Shape::new()
                .rounded_rect([2., 0., 26., 14.], 7., t.well)
                .rounded_rect([3., 1., 24., 12.], 6., t.text)
                .rounded_rect([8., 6., 14., 2.], 1., t.well),
        };
        canvas(key)
            .absolute(w - 15., y.round() - 7.)
            .size(30., 14.)
            .a11y_hidden()
    }

    pub(super) fn face(self, meter: El, travel: f32, gain: f32, words: &str, t: &Theme) -> El {
        let place = |db| EDGE + (1. - Knob::Volume.share(db)) * travel;
        let scale = labels(travel).filter_map(|n| {
            let top = place(n.into()) - 7.;
            (top + 13. <= travel - 3.).then(|| {
                let words = text(n.to_string());
                if t.indexed {
                    let ink = if n == 0 { t.text } else { t.quiet };
                    rune::row()
                        .w(self.tick - self.label - 4.)
                        .justify_end()
                        .child(words.font(t.index()).color(ink))
                } else {
                    words.font(crate::theme::tiny()).color(t.quiet)
                }
                .absolute(self.label, top.round())
            })
        });
        let right = if t.look == Look::Folio {
            self.left
        } else {
            self.pointer - 12.
        };
        let number = text(words)
            .font(if t.indexed {
                t.keycap()
            } else {
                crate::theme::small()
            })
            .color(t.text)
            .max_w(right - self.value)
            .truncate()
            .absolute(self.value, travel - 3.);
        el().absolute(0., 0.)
            .size(self.width, travel + 2. * EDGE)
            .a11y_hidden()
            .child(el().absolute(self.left, EDGE).child(meter))
            .child(self.rail(travel, t))
            .children(scale)
            .child(number)
            .child(self.cap(place(gain), t))
    }
}
