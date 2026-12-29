//! Three ways of reading the same pitch, attack and end point.
//! The hit area, resize edge and vertical scale belong to the editor.

use rune::{Color, El, Shape, canvas, el, row, text};

use crate::theme::{Look, Theme};

#[derive(Clone, Copy)]
pub(super) struct Key {
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) velocity: f32,
    pub(super) face: Color,
    pub(super) ink: Color,
    pub(super) signal: Color,
}

impl Key {
    pub(super) fn view(self, name: &str, theme: &Theme) -> El {
        let (drawing, margin) = match theme.look {
            Look::Relay => self.block(),
            Look::Folio => self.line(theme.indexed.then(|| pitch_width(name))),
            Look::Orbit | Look::Original => self.lens(),
        };
        let width = self.width;
        let height = self.height;
        let number = row().absolute(margin, 0.).h(height).items_center().child(
            text(name)
                .font(if height < 16. {
                    theme.legend()
                } else {
                    theme.keycap()
                })
                .color(self.ink),
        );
        el().absolute(0., 0.)
            .size(width, height)
            .child(canvas(drawing).size(width, height))
            .children((width >= margin + 7.0 + pitch_width(name)).then_some(number))
            .a11y_hidden()
    }

    fn block(self) -> (Shape, f32) {
        let Self {
            width: w,
            height: h,
            signal,
            face,
            velocity,
            ..
        } = self;
        let mut marks = Shape::new()
            .rect([0., 0., w, h], face)
            .rect([0., 0., w, 1.5], signal)
            .rect([0., 2., 5., h - 2.], signal.alpha(0.18));
        let up = (h - 3.) * velocity;
        marks = marks.rect([0., h - 1. - up, 5., up], signal);
        for i in 1..4_u8 {
            marks = marks.rect([0., h - 1. - (h - 3.) * f32::from(i) / 4., 5., 1.], face);
        }
        if w > 20. {
            for x in [w - 5., w - 3.] {
                marks = marks.rect([x, h / 2. - 4., 1., 8.], signal);
            }
        }
        (marks, 10.)
    }

    fn line(self, label: Option<f32>) -> (Shape, f32) {
        let Self {
            width: w,
            height: h,
            signal,
            face,
            velocity,
            ..
        } = self;
        let y = h / 2.;
        let mut marks = Shape::new()
            .rounded_rect([0., 1., w, h - 2.], 2., face)
            .rect([0., 1., 2., h - 2.], signal);
        let r = 1.5 + velocity * 3.;
        if w > 16. {
            marks = marks.rounded_rect([8. - r, y - r, 2. * r, 2. * r], r, signal);
        }
        // Allow a sharp or a minus sign its full width before the rule.
        if let Some(width) = label {
            let start = 19. + width;
            if w > start + 11. {
                marks = marks.rect([start, y - 0.5, w - start - 5., 1.], signal);
            }
            if w > 20. {
                marks = marks.rect([w - 6., y - 4., 1., 8.], signal);
            }
        } else if w > 50. {
            marks = marks.rect([37., y - 0.75, w - 39., 1.5], signal);
        }
        marks = marks.rect([w - 3., y - 4., 1.5, 8.], signal);
        (marks, 15.)
    }

    fn lens(self) -> (Shape, f32) {
        let Self {
            width: w,
            height: h,
            signal,
            face,
            velocity,
            ..
        } = self;
        let y = h / 2.;
        let pad = if h < 16. { 0. } else { 1. };
        let radius = (y - pad).min((w / 2.) - 1.);
        let mut marks = Shape::new()
            .rounded_rect([0., pad, w, h - 2. * pad], radius, signal)
            .rounded_rect([1., 1. + pad, w - 2., h - 2. * pad - 2.], radius - 1., face);
        let margin = if w >= 45. {
            // Diameter is the strength of the attack.
            let r = (1.5 + velocity * 4.).min(y - 2.);
            marks = marks.rounded_rect([10. - r, y - r, 2. * r, 2. * r], r, signal);
            18.
        } else {
            // The cap stays legible when a short hit has no room for its name.
            let rise = ((h - 6.) * velocity).max(1.);
            marks = marks.rounded_rect([3., y - rise / 2., 2., rise], 1., signal);
            7.
        };
        if w > 24. {
            marks = marks.rounded_rect([w - 6., y - 3.5, 2., 7.], 1., signal);
        }
        (marks, margin)
    }
}

fn pitch_width(name: &str) -> f32 {
    match name.len() {
        0..=2 => 15.,
        3 => 21.,
        _ => 26.,
    }
}

/// Outlined layers stay readable without looking like the source being
/// drawn. Leave space between pitches even when two tracks play a chord.
pub(super) fn behind(name: &str, w: f32, h: f32, ink: Color, selected: bool, t: &Theme) -> El {
    let edge = if selected { 2. } else { 1. };
    let r = if t.look == Look::Orbit {
        (h / 2. - 1.).min(w / 2. - 1.)
    } else {
        3.
    };
    let shape = Shape::new()
        .rounded_rect([0., 1., w, h - 2.], r, ink)
        .rounded_rect(
            [edge, 1. + edge, w - 2. * edge, h - 2. - 2. * edge],
            r - edge,
            t.ground,
        );
    let label = if selected { t.text } else { t.quiet };
    el().absolute(0., 0.)
        .size(w, h)
        .child(canvas(shape).size(w, h))
        .children((w >= 16. + pitch_width(name) && h >= 14.).then(|| {
            row()
                .absolute(8., 0.)
                .h(h)
                .items_center()
                .child(text(name).font(t.legend()).color(label))
        }))
        .a11y_hidden()
}
