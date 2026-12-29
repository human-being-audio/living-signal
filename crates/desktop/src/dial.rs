//! The same arc and tick marks in the note editor and the device chain.
use crate::theme::{Look, Theme};
use rune::{Color, LineCap, Shape};

const CENTER: f32 = 42.0;
pub(crate) const SIDE: f32 = CENTER * 2.0;

/// A turn from half past seven to half past four.
pub(crate) fn point(at: f32, r: f32) -> [f32; 2] {
    let a = (at * 270.0 - 225.0).to_radians();
    [CENTER + r * libm::cosf(a), CENTER + r * libm::sinf(a)]
}

pub(crate) fn arc(from: f32, to: f32) -> Vec<[f32; 2]> {
    (0..=64_u8)
        .map(|i| point(from + (to - from) * f32::from(i) / 64.0, 31.0))
        .collect()
}

pub(crate) fn knob(
    (start, end): (f32, f32),
    (left, right): (f32, f32),
    signal: Color,
    t: &Theme,
) -> Shape {
    let round = t.look == Look::Orbit;
    let width = if round { 6. } else { 1.5 };
    let mut face = if round {
        Shape::new()
            .rounded_rect([6., 6., 72., 72.], 36., t.well)
            .rounded_rect([17., 17., 50., 50.], 25., t.control)
    } else {
        Shape::new()
    }
    .stroke(arc(0., 1.), width, t.on);
    for i in 0..=24_u8 {
        let step = f32::from(i) / 24.;
        let long = i % 6 == 0;
        let r = if round { 38. } else { 33. };
        face = face.segment(
            point(step, r),
            point(step, if long { 41. } else { r + 1. }),
            if long { 1.5 } else { 1. },
            LineCap::Round,
            if long { t.quiet } else { t.on },
        );
    }
    if end > start {
        face = face.stroke(arc(start, end), width, signal);
    }
    let tick = |s: Shape, at| {
        if round {
            let [x, y] = point(at, 19.);
            s.rounded_rect([x - 3., y - 3., 6., 6.], 3., t.text)
        } else {
            s.segment(point(at, 0.), point(at, 31.), 2., LineCap::Round, t.text)
                .rounded_rect([38., 38., 8., 8.], 4., t.text)
        }
    };
    face = tick(face, left);
    if right > left {
        face = tick(face, right);
    }
    face
}
