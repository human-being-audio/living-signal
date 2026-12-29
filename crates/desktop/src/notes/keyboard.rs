//! A key has one row on the roll. Between two white keys the black
//! one spans their join and stops short of the edge of the keyboard.

use rune::{Cursor, El, Shape, canvas, el, text};
use studio::key_name;
use timing::{Meter, Quarters};

use super::{COUNT, KEYS, Open, Window, beats, row_of, steps_in};
use crate::theme::{Look, Paint, Theme};

const fn sharp(key: u8) -> bool {
    matches!(key % 12, 1 | 3 | 6 | 8 | 10)
}

pub(super) fn keys(window: &Window, open: &Open, theme: &Theme) -> El {
    let Some(writing) = &open.writing else {
        return super::piano(theme);
    };
    let row = open.row_height();
    let height = f32::from(COUNT) * row;
    let (bed, dark, cap) = theme.piano();
    let pitch = open
        .selected
        .first()
        .map_or(writing.pitch, |hit| hit.note.key);
    let paint = window.paint_of(open.clip, theme);
    if theme.look != Look::Original {
        return register(pitch, row, paint, theme);
    }
    let mut face = Shape::new();
    for key in 0..COUNT {
        let y = row_of(f32::from(key), row);
        if sharp(key) {
            face = face
                .rect([0.0, y + row * 0.5, KEYS, 1.0], dark)
                .rounded_rect_corners([0.0, y + 2.0, 29.0, row - 4.0], [0.0, 3.0, 3.0, 0.0], dark)
                .rounded_rect_corners([0.0, y + 4.0, 25.0, row - 8.0], [0.0, 1.5, 1.5, 0.0], cap);
        } else if matches!(key % 12, 0 | 5) {
            let octave = key % 12 == 0;
            face = face.rect(
                [0.0, y + row - 1.0, KEYS, 1.0],
                if octave { dark } else { dark.alpha(0.7) },
            );
        }
    }
    let y = row_of(f32::from(pitch), row);
    face = face
        .rect([0.0, y, KEYS, row], theme.note_ground(paint))
        .rect([KEYS - 4.0, y + 3.0, 2.0, row - 6.0], paint.ink);
    let mut board = el()
        .w(KEYS)
        .h(height)
        .sticky_left(0.0)
        .fill(bed)
        .child(canvas(face).size(KEYS, height).a11y_hidden());
    for key in (0..COUNT).filter(|key| !sharp(*key) || *key == pitch) {
        let marked = key % 12 == 0 || key == pitch;
        board = board.child(
            el().absolute(0.0, row_of(key.into(), row))
                .size(KEYS, row)
                .items_center()
                .justify_center()
                .child(
                    text(key_name(key))
                        .font(if marked {
                            theme.number()
                        } else {
                            theme.keycap()
                        })
                        .color(if key == pitch { paint.ink } else { dark }),
                )
                .a11y_hidden(),
        );
    }
    board
}

fn register(pitch: u8, row: f32, paint: Paint, t: &Theme) -> El {
    let (bed, dark, cap) = t.piano();
    let height = f32::from(COUNT) * row;
    let mut board = el().w(KEYS).h(height).sticky_left(0.0).fill(t.panel);
    let mut face = Shape::new();
    for key in 0..COUNT {
        let y = row_of(f32::from(key), row);
        let octave = key.is_multiple_of(12);
        let whole = [0., y, KEYS, row];
        face = match t.look {
            Look::Relay | Look::Original => {
                let surface = if sharp(key) { t.well } else { t.control };
                let length = if octave { 8. } else { 4. };
                face.rect(whole, surface)
                    .rect([0., y + row - 1., KEYS, 1.], t.ground)
                    .rect([KEYS - length, y + row / 2., length, 1.], t.quiet)
            }
            Look::Folio if sharp(key) => face
                .rect([0., y + row / 2., KEYS, 1.], t.line)
                .rect([0., y + 3., 22., row - 6.], t.text),
            Look::Folio => {
                if octave || key % 12 == 5 {
                    face.rect([0., y + row - 1., KEYS, 1.], t.line)
                } else {
                    face
                }
            }
            Look::Orbit if sharp(key) => face
                .rect(whole, bed)
                .rect([0., y + row / 2., KEYS, 1.], dark)
                .rounded_rect_corners([0., y + 1., 30., row - 2.], [0., 5., 5., 0.], dark)
                .rounded_rect_corners([0., y + 3., 26., row - 6.], [0., 3., 3., 0.], cap),
            Look::Orbit => {
                face = face.rect(whole, bed);
                if octave || key % 12 == 5 {
                    face = face.rect([0., y + row - 1., KEYS, 1.], dark);
                }
                face
            }
        };
    }
    let y = row_of(f32::from(pitch), row);
    face = face
        .rect([0., y, KEYS, row], t.note_ground(paint))
        .rect([KEYS - 4., y + 3., 2., row - 6.], paint.ink);
    board = board.child(canvas(face).size(KEYS, height).a11y_hidden());
    for key in (0..COUNT).filter(|&k| k == pitch || !sharp(k) || t.look == Look::Relay) {
        let ink = if key == pitch {
            paint.ink
        } else if t.look == Look::Orbit {
            dark
        } else if sharp(key) {
            t.quiet
        } else {
            t.text
        };
        let font = if key == pitch || key.is_multiple_of(12) {
            t.number()
        } else {
            t.keycap()
        };
        board = board.child(
            el().absolute(0., row_of(key.into(), row))
                .size(KEYS, row)
                .items_center()
                .justify_center()
                .child(text(key_name(key)).font(font).color(ink))
                .a11y_hidden(),
        );
    }
    board
}

/// The cursor row stays visible all the way to the keyboard, even
/// when the next empty step and the name of its key are far apart.
pub(super) fn highlight(window: &Window, open: &Open, width: f32, theme: &Theme) -> Option<El> {
    let writing = open.writing.as_ref()?;
    let pitch = open
        .selected
        .first()
        .map_or(writing.pitch, |hit| hit.note.key);
    let row = open.row_height();
    let paint = window.paint_of(open.clip, theme);
    Some(
        el().absolute(0.0, row_of(f32::from(pitch), row))
            .size(width, row)
            .fill(paint.signal.alpha(0.085))
            .a11y_hidden(),
    )
}

/// Separate adjacent beats before drawing the finer divisions. The
/// lightest verticals follow the beat even under a triplet grid.
pub(super) fn grid(width: f32, open: &Open, meter: Meter, step: Quarters, theme: &Theme) -> Shape {
    let beat = open.beat;
    let row = open.row_height();
    let height = f32::from(COUNT) * row;
    let mut shape = Shape::new().rect([0.0, 0.0, width, height], theme.ground);
    let spacing = beats(meter.beat()) * beat;
    if spacing >= 8.0 && width / spacing <= 16_384.0 && theme.look != Look::Folio {
        for i in (1..=16_384_u16).step_by(2) {
            let left = f32::from(i) * spacing;
            if left >= width {
                break;
            }
            shape = shape.rect(
                [left, 0.0, (width - left).min(spacing), height],
                theme.control.alpha(0.32),
            );
        }
    }
    for key in 0..COUNT {
        let y = row_of(f32::from(key), row);
        if theme.look == Look::Folio {
            let ink = if key.is_multiple_of(12) {
                theme.line
            } else {
                theme.quiet.alpha(0.14)
            };
            shape = shape.rect([0., y + row - 1., width, 1.], ink);
            if sharp(key) {
                shape = shape.rect([0., y, width, row - 1.], theme.control.alpha(0.46));
            }
        } else if sharp(key) {
            let amount = if theme.look == Look::Orbit {
                0.45
            } else {
                0.68
            };
            shape = shape.rect([0.0, y, width, row], theme.well.alpha(amount));
        } else if matches!(key % 12, 0 | 5) {
            let color = if key % 12 == 0 {
                theme.over_control
            } else {
                theme.quiet.alpha(0.10)
            };
            shape = shape.rect([0.0, y + row - 1.0, width, 1.0], color);
        }
    }
    shape =
        crate::edit_grid::divisions(shape, (width, height), beat, step, theme.quiet.alpha(0.15));
    super::beats_and_bars(
        shape,
        (width, height),
        meter,
        beat,
        [theme.quiet.alpha(0.36), theme.quiet],
    )
}

/// The preview belongs to the pointer alone. It never moves the note
/// cursor, changes a selection or sends anything to an instrument.
pub(super) fn guide(paper: El, open: &Open) -> El {
    if open.writing.is_none() {
        return paper;
    }
    paper
        .cursor(Cursor::Crosshair)
        .on_pointer_move_local(|window: &mut Window, p, tx| {
            if !p.pressing {
                let step = window.note_step();
                if let Some(open) = &window.open
                    && let Some(writing) = &open.writing
                {
                    if tx.mods().shift {
                        writing.hover.set([0.0, -open.row_height() * 2.0]);
                        tx.live_only();
                        return;
                    }
                    let x = window.edit_grid.before(p.x, open.beat, step, tx.mods().alt);
                    let key = steps_in(p.y, open.row_height(), Quarters::whole(1));
                    let y = u8::try_from(key).unwrap_or_default().min(COUNT - 1);
                    let cell = [beats(x) * open.beat, f32::from(y) * open.row_height()];
                    let [left, top] = writing.hover.get();
                    if (left - cell[0]).abs() > f32::EPSILON || (top - cell[1]).abs() > f32::EPSILON
                    {
                        let pitch = COUNT - 1 - y;
                        let cursor =
                            pitch == writing.pitch && x == open.cursor && open.selected.is_empty();
                        writing.at_pointer.set(if cursor {
                            String::new()
                        } else {
                            key_name(pitch)
                        });
                        writing.hover.set(cell);
                    }
                }
            }
            tx.live_only();
        })
        .on_hover_change(|window: &mut Window, entered, tx| {
            if !entered
                && let Some(open) = &window.open
                && let Some(writing) = &open.writing
            {
                writing.hover.set([0.0, -open.row_height() * 2.0]);
            }
            tx.live_only();
        })
}

pub(super) fn preview(window: &Window, open: &Open, theme: &Theme) -> Option<El> {
    let writing = open.writing.as_ref()?;
    if open.held.is_some() {
        return None;
    }
    let width = (beats(open.next.length.max(window.note_step())) * open.beat).max(3.0);
    Some(
        el().absolute(0.0, 0.0)
            .size(width, open.row_height())
            .live_offset(&writing.hover)
            .clip_rounded(theme.edge(4.0))
            .fill(theme.control)
            .border(1.0, theme.quiet)
            .justify_center()
            .children((width >= 42.0).then(|| {
                text("C#-2")
                    .w(width - 10.0)
                    .absolute(7.0, (open.row_height() - 16.0) / 2.0)
                    .max_lines(1)
                    .font(theme.keycap())
                    .color(theme.text)
                    .live_text(&writing.at_pointer)
            }))
            .a11y_hidden(),
    )
}
