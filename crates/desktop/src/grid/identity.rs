//! Track order, the keys' destination, and the shade of a waiting clip.

use rune::{El, Shape, canvas, el, text};

use crate::theme::{Look, Paint, Theme};

use super::BAND;

pub(super) fn band(w: f32, paint: Paint, t: &Theme) -> El {
    let bar = el().size(w, BAND);
    let signal = paint.signal;
    match t.look {
        Look::Folio if t.indexed => bar
            .child(el().absolute(7., 0.).size(16., BAND).fill(signal))
            .child(el().absolute(23., 1.).size(w - 30., 1.).fill(signal)),
        Look::Relay => bar
            .child(el().size(24., BAND).fill(signal))
            .child(el().absolute(26., 1.).size(w - 26., 1.).fill(t.line)),
        Look::Folio => bar.child(el().absolute(8., 1.).size(w - 16., 1.5).fill(signal)),
        Look::Orbit => bar.child(
            el().absolute(6., 0.)
                .size(w - 12., 3.)
                .radius(1.5)
                .fill(signal),
        ),
        Look::Original => bar.fill(signal),
    }
}

pub(super) fn header(index: usize, keys: bool, t: &Theme) -> Option<El> {
    if t.look == Look::Original {
        return None;
    }
    let number = if t.look == Look::Orbit {
        let r = 4.;
        let mut dot = Shape::new().rounded_rect([0., 1., 8., 8.], r, t.quiet);
        if !keys {
            dot = dot.rounded_rect([1., 2., 6., 6.], 3., t.panel);
        }
        canvas(dot).size(14., 10.)
    } else {
        text(format!("{:02}", index + 1))
            .w(21.)
            .font(t.index())
            .color(if keys { t.text } else { t.quiet })
    };
    Some(number.a11y_hidden())
}

pub(super) fn idle(slot: El, t: &Theme, paint: Paint, h: f32) -> El {
    let slot = slot.hover_fill(paint.over_idle);
    match t.look {
        // Keep the bottom edge exclusively for progress on a playing clip.
        Look::Folio if t.indexed => slot
            .fill(t.panel.mix(paint.idle, 0.42))
            .child(el().absolute(0., 3.).size(2., h - 8.).fill(paint.drawn)),
        Look::Relay => slot
            .fill(t.panel.mix(paint.idle, 0.52))
            .child(el().absolute(0., 0.).size(2., h - 2.).fill(paint.drawn)),
        Look::Folio => slot.fill(t.panel.mix(paint.idle, 0.34)).child(
            el().absolute(0., h - 3.)
                .h(1.)
                .w_full()
                .fill(paint.drawn.alpha(0.45)),
        ),
        Look::Orbit | Look::Original => slot.fill(paint.idle),
    }
}
