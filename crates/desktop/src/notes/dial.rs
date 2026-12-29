//! A larger face for the same lane slider. The arc spans the selection
//! when the notes differ. Tuning runs in both directions from twelve.

use rune::{Color, El, LineCap, Shape, canvas, col, row, text};

use super::NoteLane;
use crate::theme::{Look, Theme};

const CENTER: f32 = 42.0;
const SIDE: f32 = CENTER * 2.0;

/// A turn from half past seven to half past four.
fn point(at: f32, r: f32) -> [f32; 2] {
    let a = (at * 270.0 - 225.0).to_radians();
    [CENTER + r * libm::cosf(a), CENTER + r * libm::sinf(a)]
}

fn arc(from: f32, to: f32) -> Vec<[f32; 2]> {
    (0..=64_u8)
        .map(|i| point(from + (to - from) * f32::from(i) / 64.0, 31.0))
        .collect()
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "one turn is between zero and one"
)]
fn position(lane: NoteLane, raw: i32) -> f32 {
    let zero = if lane == NoteLane::Tuning { 0.5 } else { 0.0 };
    (zero + lane.amount(raw) / lane.travel()).clamp(0.0, 1.0) as f32
}

fn face(lane: NoteLane, (low, high): (i32, i32), signal: Color, theme: &Theme) -> Shape {
    let zero = position(lane, 0);
    let left = position(lane, low);
    let right = position(lane, high);
    if theme.look != Look::Original {
        let (from, to) = if low == high {
            (zero.min(left), zero.max(left))
        } else {
            (left, right)
        };
        if theme.look == Look::Relay {
            return level((from, to), (left, right), signal, theme);
        }
        return knob((from, to), (left, right), signal, theme);
    }
    let mut shape = Shape::new()
        .rounded_rect([16.0, 16.0, 52.0, 52.0], 26.0, theme.well)
        .rounded_rect([18.0, 18.0, 48.0, 48.0], 24.0, theme.control)
        .stroke(arc(0.0, 1.0), 4.0, theme.on);
    for i in 0..=40_u8 {
        let at = f32::from(i) / 40.0;
        let major = i % 5 == 0;
        let color = if major { theme.quiet } else { theme.on };
        shape = shape.segment(
            point(at, 36.0),
            point(at, if major { 41.0 } else { 38.0 }),
            1.3,
            LineCap::Butt,
            color,
        );
    }
    let (from, to) = if low == high {
        (zero.min(left), zero.max(left))
    } else {
        (left, right)
    };
    if to > from {
        shape = shape.stroke(arc(from, to), 4.0, signal);
    }
    let tick = |shape: Shape, at| {
        shape.segment(
            point(at, 12.0),
            point(at, 22.0),
            2.5,
            LineCap::Round,
            theme.text,
        )
    };
    shape = tick(shape, left);
    if low != high {
        shape = tick(shape, right);
    }
    shape
}

fn level((start, end): (f32, f32), (left, right): (f32, f32), signal: Color, t: &Theme) -> Shape {
    let y = |at: f32| 76. - 68. * at;
    let mut face = Shape::new()
        .rect([22., 6., 40., 72.], t.well)
        .rect([25., 8., 34., 68.], t.control)
        .rect([25., y(end), 34., y(start) - y(end)], signal);
    for i in 0..=16_u8 {
        let top = y(f32::from(i) / 16.);
        let n = if i % 4 == 0 { 10. } else { 4. };
        face = face
            .rect([19. - n, top, n, 1.], t.quiet)
            .rect([65., top, n, 1.], t.quiet)
            .rect([25., top, 34., 1.], t.well);
    }
    let tick = |s: Shape, at| {
        s.rect([20., y(at) - 2., 44., 5.], t.well)
            .rect([21., y(at) - 1., 42., 3.], t.text)
    };
    face = tick(face, left);
    if right > left {
        face = tick(face, right);
    }
    face
}

fn knob((start, end): (f32, f32), (left, right): (f32, f32), signal: Color, t: &Theme) -> Shape {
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

pub(super) fn view(
    lane: NoteLane,
    span: (i32, i32),
    words: &str,
    signal: Color,
    theme: &Theme,
) -> El {
    let label = lane.name().to_uppercase();
    let font = match words.len() {
        0..=6 => theme.clock(),
        7..=11 => theme.heading(),
        _ => theme.label(),
    };
    let dial = canvas(face(lane, span, signal, theme)).size(SIDE, SIDE);
    if theme.look == Look::Orbit {
        return col()
            .w_full()
            .items_center()
            .gap(3.0)
            .child(dial)
            .child(
                text(words)
                    .font(font)
                    .color(theme.text)
                    .max_w(98.0)
                    .truncate(),
            )
            .a11y_hidden();
    }
    row()
        .items_center()
        .gap(12.0)
        .child(dial)
        .child(
            col()
                .w(110.0)
                .gap(4.0)
                .child(text(label).font(theme.legend()).color(theme.quiet))
                .child(text(words).font(font).color(theme.text)),
        )
        .a11y_hidden()
}

#[test]
fn zero_tuning_is_at_noon_and_the_scale_spans_two_semitones() {
    use touch::Tuning;
    assert_eq!(position(NoteLane::Velocity, 0), 0.0);
    assert_eq!(position(NoteLane::Velocity, 65_535), 1.0);
    assert_eq!(position(NoteLane::Tuning, 0), 0.5);
    assert_eq!(position(NoteLane::Tuning, -Tuning::SEMITONE.get()), 0.0);
    assert_eq!(position(NoteLane::Tuning, Tuning::SEMITONE.get()), 1.0);
    assert_eq!(position(NoteLane::Tuning, 12 * Tuning::SEMITONE.get()), 1.0);
}
