//! Sixteen-point symbols for the strip and the editor. Keep the
//! silhouettes in step with the smaller marks on Launcher cells.

use rune::{Color, El, LineCap, Shape, canvas};

fn draw(shape: Shape) -> El {
    canvas(shape).size(16.0, 16.0).a11y_hidden()
}

fn line(path: &str, ink: Color) -> El {
    draw(Shape::new().stroke_svg(path, 1.5, LineCap::Round, ink))
}

pub(crate) fn play(ink: Color) -> El {
    draw(Shape::new().fill_svg(
        "M3 2.3 Q3 0.9 4.3 1.6 L14.1 7.25 Q15.35 8 14.1 8.75 L4.3 14.4 Q3 15.1 3 13.7Z",
        ink,
    ))
}

pub(crate) fn stop(ink: Color) -> El {
    draw(Shape::new().rounded_rect([2.0, 2.0, 12.0, 12.0], 1.6, ink))
}

pub(crate) fn repeat(ink: Color) -> El {
    line(
        "M1.5 8V7Q1.5 4 4.5 4H13L10.5 1.5 M13 4L10.5 6.5 M14.5 8V9Q14.5 12 11.5 12H3L5.5 9.5 M3 12L5.5 14.5",
        ink,
    )
}

pub(crate) fn metronome(ink: Color) -> El {
    line(
        "M11.8 8.3L13 14H1.5L4.6 2H9L9.5 4 M7 11L14 2 M11.2 3.6L13.6 5.5",
        ink,
    )
}

pub(crate) fn undo(ink: Color) -> El {
    line(
        "M5.5 2L2 5.5L5.5 9 M2.5 5.5H10Q14 5.5 14 9.5Q14 13.5 10 13.5H6",
        ink,
    )
}

pub(crate) fn redo(ink: Color) -> El {
    line(
        "M10.5 2L14 5.5L10.5 9 M13.5 5.5H6Q2 5.5 2 9.5Q2 13.5 6 13.5H10",
        ink,
    )
}

pub(crate) fn launcher(ink: Color) -> El {
    let mut mark = Shape::new();
    for x in [1.5, 9.0] {
        for y in [1.5, 9.0] {
            mark = mark.rounded_rect([x, y, 5.5, 5.5], 1.25, ink);
        }
    }
    draw(mark)
}

pub(crate) fn arrangement(ink: Color) -> El {
    draw(
        Shape::new()
            .rounded_rect([1.0, 2.0, 9.0, 3.0], 0.9, ink)
            .rounded_rect([6.0, 6.5, 9.0, 3.0], 0.9, ink)
            .rounded_rect([1.0, 11.0, 6.0, 3.0], 0.9, ink)
            .rounded_rect([8.5, 11.0, 6.5, 3.0], 0.9, ink),
    )
}

pub(crate) fn capture(ink: Color) -> El {
    line(
        "M4 2H1.5V14H4 M12 2H14.5V14H12 M5 7V10 M8 4.5V11.5 M11 6V9",
        ink,
    )
}

pub(crate) fn edit(ink: Color) -> El {
    line(
        "M2 10.5L10.7 1.8Q11.5 1 12.3 1.8L14.2 3.7Q15 4.5 14.2 5.3L5.5 14L1.5 14.5Z M9 3.5L12.5 7",
        ink,
    )
}

pub(crate) fn map(ink: Color) -> El {
    line(
        "M1.5 4.5H4 M8 4.5H14.5 M4 3V6H8V3Z M1.5 11.5H8 M12 11.5H14.5 M8 10V13H12V10Z",
        ink,
    )
}

pub(crate) fn devices(ink: Color) -> El {
    line(
        "M1.5 3H7V13H1.5Z M10 3H14.5V13H10Z M4 6H4.5 M12 6H12.5",
        ink,
    )
}

pub(crate) fn sound(ink: Color) -> El {
    line("M2 7V9 M5 4V12 M8 1.5V14.5 M11 6V10 M14 4.5V11.5", ink)
}

pub(crate) fn fit(ink: Color) -> El {
    line(
        "M1.5 3V13 M14.5 3V13 M4 8H12 M6.2 5.7L4 8L6.2 10.3 M9.8 5.7L12 8L9.8 10.3",
        ink,
    )
}

pub(crate) fn roll_size(expanded: bool, ink: Color) -> El {
    if expanded {
        line(
            "M2 5.5H5.5V2 M10.5 2V5.5H14 M2 10.5H5.5V14 M10.5 14V10.5H14",
            ink,
        )
    } else {
        line(
            "M2 5.5V2H5.5 M10.5 2H14V5.5 M2 10.5V14H5.5 M10.5 14H14V10.5",
            ink,
        )
    }
}

pub(crate) fn close(ink: Color) -> El {
    line("M3.5 3.5L12.5 12.5 M3.5 12.5L12.5 3.5", ink)
}

pub(crate) fn add(ink: Color) -> El {
    line("M3 8H13 M8 3V13", ink)
}

pub(crate) fn minus(ink: Color) -> El {
    line("M3 8H13", ink)
}

pub(crate) fn step(later: bool, ink: Color) -> El {
    line(
        if later {
            "M6 4L10 8L6 12"
        } else {
            "M10 4L6 8L10 12"
        },
        ink,
    )
}

/// The four keys on the first instrument, stepped in time.
pub(crate) fn keys(ink: Color) -> El {
    let shape = Shape::new().fill_svg(
        "M0 11L6 5V19L0 25Z M8 5L14 0V14L8 20Z M16 14L22 8V22L16 28Z M24 9L30 3V17L24 23Z",
        ink,
    );
    canvas(shape).size(30.0, 28.0).a11y_hidden()
}

pub(crate) fn velocity(ink: Color) -> El {
    line("M2 13V10 M6 13V7 M10 13V3 M14 13V8", ink)
}

pub(crate) fn release(ink: Color) -> El {
    line("M1.5 4H6 Q8 12 14.5 12 M6 8V9 M6 12V13", ink)
}

pub(crate) fn tuning(ink: Color) -> El {
    line(
        "M1.5 8H4 M12 8H14.5 M8 2V14 M1.5 4.5L5 8L1.5 11.5 M14.5 4.5L11 8L14.5 11.5",
        ink,
    )
}

pub(crate) fn chance(ink: Color) -> El {
    let mut die = Shape::new().stroke_svg(
        "M4 2H12Q14 2 14 4V12Q14 14 12 14H4Q2 14 2 12V4Q2 2 4 2Z",
        1.5,
        LineCap::Round,
        ink,
    );
    for at in [4.0, 7.0, 10.0] {
        die = die.rounded_rect([at, at, 2.0, 2.0], 1.0, ink);
    }
    draw(die)
}
