//! Read pan at a glance, even when the label rounds to the centre.
//! These marks sit inside the existing slider and follow its exact range.

use rune::{El, LineCap, Shape, canvas, el};

use crate::theme::{Look, Theme};

use super::{HEIGHT, Knob, Which, Window};

pub(super) fn filling(
    window: &Window,
    which: Which,
    knob: Knob,
    value: f32,
    width: f32,
    clear: bool,
    theme: &Theme,
) -> El {
    let inside = width - 2.0;
    // Volume fills up from the left, and pan reaches out from the middle.
    let at = knob.share(value) * inside;
    let (from, to) = match knob {
        Knob::Volume | Knob::Send(_) | Knob::Control(_) => (0.0, at),
        Knob::Pan => (at.min(inside / 2.0), at.max(inside / 2.0)),
        Knob::Tempo => (0.0, 0.0),
    };
    if knob == Knob::Pan && theme.look != Look::Original && clear && width >= 60. {
        pan(inside, knob.share(value), theme)
    } else {
        el().absolute(from, 0.0)
            .size((to - from).max(1.0), HEIGHT - 2.0)
            .fill(match knob {
                // It is the sound of this track that goes there.
                Knob::Send(_) => window.paint(which, theme).over_idle,
                _ => theme.on,
            })
    }
}

fn pan(width: f32, amount: f32, t: &Theme) -> El {
    let middle = (width * 0.5).floor();
    let position = (amount * width).clamp(3., width - 3.);
    let shape = match t.look {
        Look::Orbit => circle(width - 13., amount, t),
        _ if t.indexed || t.look == Look::Relay => {
            let mut led = Shape::new()
                .rect([3., 17., width - 6., 3.], t.well)
                .rect([middle - 1., 16., 2., 5.], t.quiet)
                .rect(
                    [position.min(middle), 17., (middle - position).abs(), 3.],
                    t.quiet,
                );
            for j in 1..12_u8 {
                let x = (3. + (width - 6.) * f32::from(j) / 12.).round();
                led = led.rect([x, 17., 1., 3.], t.control);
            }
            led.rect([position - 1., 16., 2., 5.], t.text)
        }
        _ => Shape::new()
            .rect([3., 19., width - 6., 1.], t.line)
            .rect([middle, 17., 1., 4.], t.quiet)
            .rounded_rect([position - 2., 17., 4., 4.], 2., t.text),
    };
    canvas(shape)
        .absolute(0., 0.)
        .size(width, 22.)
        .a11y_hidden()
}

fn circle(center: f32, amount: f32, t: &Theme) -> Shape {
    let point = |at: f32, r: f32| {
        let theta = (at - 0.5) * 1.5 * std::f32::consts::PI;
        [center + libm::sinf(theta) * r, 11. - libm::cosf(theta) * r]
    };
    let mut dial = Shape::new().rounded_rect([center - 8., 3., 16., 16.], 8., t.well);
    for tick in 0..=4_u8 {
        let at = f32::from(tick) / 4.;
        dial = dial.segment(point(at, 7.), point(at, 8.5), 1., LineCap::Round, t.quiet);
    }
    dial.segment(
        [center, 11.],
        point(amount, 5.5),
        2.,
        LineCap::Round,
        t.text,
    )
}
