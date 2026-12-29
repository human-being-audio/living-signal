//! The few shapes that say what a slot is doing. They differ in outline and not
//! only in color.

use std::fmt::Write;

use rune::{Color, El, LineCap, Shape, canvas};

const SIZE: f32 = 9.0;

fn drawn(shape: Shape) -> El {
    canvas(shape).size(SIZE, SIZE).a11y_hidden()
}

/// Playing, or ready to.
pub(crate) fn play(color: Color) -> El {
    drawn(Shape::new().fill_svg("M1 0.5 L8.5 4.5 L1 8.5 Z", color))
}

/// Asked for, and not heard yet.
pub(crate) fn queued(color: Color) -> El {
    drawn(Shape::new().stroke_svg("M1.5 1 L8 4.5 L1.5 8 Z", 1.2, LineCap::Round, color))
}

pub(crate) fn stop(color: Color) -> El {
    drawn(Shape::new().fill_svg("M1 1 L8 1 L8 8 L1 8 Z", color))
}

/// About to stop.
pub(crate) fn stopping(color: Color) -> El {
    drawn(Shape::new().stroke_svg(
        "M1.5 1.5 L7.5 1.5 L7.5 7.5 L1.5 7.5 Z",
        1.2,
        LineCap::Round,
        color,
    ))
}

/// A broken line from one place to another that is beside it or under it. A very long one has
/// longer pieces, so that there are never too many to draw.
pub(crate) fn dashes(path: &mut String, (x, y): (f32, f32), to: (f32, f32)) {
    /// How long each piece of it is, and each gap.
    const PIECE: f32 = 4.0;
    let (across, down) = (to.0 - x, to.1 - y);
    let length = across.abs().max(down.abs());
    let piece = PIECE.max(length / 1_000.0);
    let at = |along: f32| {
        let part = |way: f32| way.signum() * along.min(way.abs());
        (x + part(across), y + part(down))
    };
    let mut from = 0.0;
    while from < length {
        let ((x, y), (to_x, to_y)) = (at(from), at((from + piece).min(length)));
        // Writing to text can't fail.
        let _always = write!(path, "M{x} {y} L{to_x} {to_y} ");
        from += piece * 2.0;
    }
}

/// Everything between these.
pub(crate) fn area(path: &mut String, [left, right]: [f32; 2], [top, bottom]: [f32; 2]) {
    let _always = write!(path, "M{left} {top} H{right} V{bottom} H{left} Z ");
}

/// The outline of something that isn't there, as large as this.
pub(crate) fn broken((width, height): (f32, f32), thick: f32, color: Color) -> El {
    let mut pieces = String::new();
    let half = thick / 2.0;
    dashes(&mut pieces, (0.0, half), (width, half));
    dashes(&mut pieces, (width - half, 0.0), (width - half, height));
    dashes(&mut pieces, (width, height - half), (0.0, height - half));
    dashes(&mut pieces, (half, height), (half, 0.0));
    canvas(Shape::new().stroke_svg(&pieces, thick, LineCap::Butt, color))
        .absolute(0.0, 0.0)
        .size(width, height)
        .a11y_hidden()
}

const ROUND: &str = "M4.5 1.5 A3 3 0 1 1 4.49 1.5 Z";

/// Something that listens.
pub(crate) fn input(color: Color) -> El {
    const HEAD: &str =
        "M4.5 0.7 A1.6 1.6 0 0 1 6.1 2.3 V3.9 A1.6 1.6 0 0 1 2.9 3.9 V2.3 A1.6 1.6 0 0 1 4.5 0.7 Z";
    const STAND: &str = "M1.4 4 A3.1 3.1 0 0 0 7.6 4 M4.5 7.1 V8.6";
    let shape = Shape::new().fill_svg(HEAD, color);
    drawn(shape.stroke_svg(STAND, 1.0, LineCap::Round, color))
}

/// A metronome, with its arm on the way over.
pub(crate) fn metronome(color: Color) -> El {
    let body = "M7 4.2 L7.9 8.3 H1.1 L2.9 0.7 H5.4";
    let shape = Shape::new().stroke_svg(body, 1.0, LineCap::Round, color);
    drawn(shape.stroke_svg("M4.5 6.2 L8.2 0.9", 1.0, LineCap::Round, color))
}

/// Headphones beside the microphone or recording dot.
pub(crate) fn monitor(color: Color) -> El {
    let band = "M1 6 V4.5 A3.5 3.5 0 0 1 8 4.5 V6";
    let cups = "M0.5 4.5 H3 V8.5 H1.5 Q0.5 8.5 0.5 7.5 Z M6 4.5 H8.5 V7.5 Q8.5 8.5 7.5 8.5 H6 Z";
    let shape = Shape::new().stroke_svg(band, 1.1, LineCap::Round, color);
    drawn(shape.fill_svg(cups, color))
}

/// A rising line with a square point at each end.
pub(crate) fn automation(color: Color) -> El {
    let ends = "M0 5.5 H3 V8.5 H0 Z M6 0.5 H9 V3.5 H6 Z";
    let line = Shape::new().stroke_svg("M1.5 7 L7.5 2", 1.25, LineCap::Butt, color);
    drawn(line.fill_svg(ends, color))
}

/// A control that is up.
pub(crate) fn on(color: Color) -> El {
    drawn(Shape::new().fill_svg(ROUND, color))
}

/// A control that is down.
pub(crate) fn off(color: Color) -> El {
    drawn(Shape::new().stroke_svg(ROUND, 1.2, LineCap::Round, color))
}

pub(crate) fn close(color: Color) -> El {
    let cross = "M1.5 1.5 L7.5 7.5 M7.5 1.5 L1.5 7.5";
    drawn(Shape::new().stroke_svg(cross, 1.2, LineCap::Round, color))
}

pub(crate) fn add(color: Color) -> El {
    drawn(Shape::new().stroke_svg("M4.5 1 L4.5 8 M1 4.5 L8 4.5", 1.2, LineCap::Round, color))
}

pub(crate) fn earlier(color: Color) -> El {
    drawn(Shape::new().stroke_svg("M6 1.5 L3 4.5 L6 7.5", 1.2, LineCap::Round, color))
}

pub(crate) fn later(color: Color) -> El {
    drawn(Shape::new().stroke_svg("M3 1.5 L6 4.5 L3 7.5", 1.2, LineCap::Round, color))
}

/// Something with more under it, which is shown or not.
pub(crate) fn unfolded(color: Color) -> El {
    drawn(Shape::new().stroke_svg("M1.5 3 L4.5 6 L7.5 3", 1.2, LineCap::Round, color))
}

pub(crate) fn folded(color: Color) -> El {
    drawn(Shape::new().stroke_svg("M3 1.5 L6 4.5 L3 7.5", 1.2, LineCap::Round, color))
}

/// A tempo that changes evenly up to the next point, or stays until it is there.
pub(crate) fn ramp(color: Color) -> El {
    drawn(Shape::new().stroke_svg("M0.5 8 L8.5 1", 1.2, LineCap::Round, color))
}

pub(crate) fn hold(color: Color) -> El {
    let step = "M0.5 7.5 L6 7.5 L6 1.5 L8.5 1.5";
    drawn(Shape::new().stroke_svg(step, 1.2, LineCap::Round, color))
}

/// An arrow that turns back, or on again.
pub(crate) fn undo(color: Color) -> El {
    let arrow = "M3 1 L1 3 L3 5 M1 3 L6 3 A2.5 2.5 0 0 1 6 8 L3.5 8";
    drawn(Shape::new().stroke_svg(arrow, 1.2, LineCap::Round, color))
}

pub(crate) fn redo(color: Color) -> El {
    let arrow = "M6 1 L8 3 L6 5 M8 3 L3 3 A2.5 2.5 0 0 0 3 8 L5.5 8";
    drawn(Shape::new().stroke_svg(arrow, 1.2, LineCap::Round, color))
}

/// Hand a track back to the Arrangement: an arrow onto a line.
pub(crate) fn back(color: Color) -> El {
    let arrow = "M8.5 4.5 L3 4.5 M5.5 2 L3 4.5 L5.5 7 M1 1 L1 8";
    drawn(Shape::new().stroke_svg(arrow, 1.2, LineCap::Round, color))
}

/// The lane remains editable, but reaches no setting.
pub(crate) fn unlinked(color: Color) -> El {
    let path = "M4.8 2 H4 C0 2 0 8 4 8 H4.3 M9.6 2 H10 C14 2 14 8 10 8 H9.2 M5.5 10 L8.5 0";
    canvas(Shape::new().stroke_svg(path, 1.4, LineCap::Round, color))
        .size(18.0, 11.0)
        .a11y_hidden()
}

/// Two links beside the number of places that use a clip.
pub(crate) fn link(color: Color) -> El {
    let path = "M5.5 2 H4 C0 2 0 8 4 8 H5.5 M8.5 2 H10 C14 2 14 8 10 8 H8.5 M4.5 5 H9.5";
    canvas(Shape::new().stroke_svg(path, 1.3, LineCap::Round, color))
        .size(14.0, 10.0)
        .a11y_hidden()
}
