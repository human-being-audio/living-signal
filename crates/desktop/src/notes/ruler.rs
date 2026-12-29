//! Where to paste notes, in clip time. Neither Start nor the playhead moves.

use std::fmt::Write;

use rune::{Cursor, El, LineCap, Phase, Shape, StrokeStyle, Tx, canvas, el, row, text};
use studio::exact_point;
use timing::{MeterMap, Quarters};

use super::{KEYS, Open, actions, beats};
use crate::{
    Window, bars,
    theme::{self, Theme},
};

pub(crate) const HEIGHT: f32 = 24.0;
const MARK: &str = "note-cursor";

/// Only scroll sideways. The usual scroll into view would bring the
/// sticky header back to the top, leaving the pitches we were editing.
fn reveal(x: f32, tx: &mut Tx) {
    tx.read_scroll_offset("notes", move |window: &mut Window, scroll, tx| {
        let Some(scroll) = scroll else { return };
        let [left, top] = scroll.offset;
        let room = (scroll.viewport[0] - KEYS).max(0.0);
        let pad = 8.0_f32.min(room / 2.0);
        let to = if x < left + pad {
            x - pad
        } else if x > left + room - pad {
            x - room + pad
        } else {
            return;
        };
        let to = to.clamp(0.0, scroll.max[0]);
        if let Some(open) = &mut window.open {
            open.prepare_scroll(to);
        }
        tx.scroll_to_instant("notes", to, top);
    });
}

fn move_to(window: &mut Window, at: Quarters, end: Quarters, tx: &mut Tx) {
    if let Some(open) = &mut window.open {
        open.cursor = at.clamp(Quarters::ZERO, end);
        reveal(beats(open.cursor) * open.beat, tx);
    }
}

/// A small rail per grid step. The cursor is a down-pointing notch,
/// the running position is a solid line through both editing lanes.
fn rail(window: &Window, open: &Open, width: f32, theme: &Theme) -> El {
    let step = beats(window.note_step()) * open.beat;
    let beat = beats(window.clip_meter().beat()) * open.beat;
    let mut rail = Shape::new();
    if step >= 8.0 && width / step <= 4096.0 {
        for i in 0..4096_u16 {
            let x = f32::from(i) * step;
            if x + 4.0 >= width {
                break;
            }
            let end = (x + step).min(width);
            let strong = ((x / beat).round() * beat - x).abs() < 0.01;
            let ink = if strong { theme.quiet } else { theme.on };
            let h = if strong { 8. } else { 4. };
            rail = match theme.look {
                theme::Look::Relay => rail
                    .rect([x, HEIGHT - h, 1., h], ink)
                    .rect([x + 3., HEIGHT - 3., end - x - 4., 2.], ink),
                theme::Look::Folio if theme.indexed && strong => rail
                    .rect([x, HEIGHT - h, 1., h], ink)
                    .rect([x, HEIGHT - 2., 6., 2.], ink),
                theme::Look::Folio => rail.rect([x, HEIGHT - h, 1., h], ink),
                theme::Look::Orbit => rail.rounded_rect([x, HEIGHT - 5., 3., 3.], 1.5, ink),
                theme::Look::Original => {
                    rail.rounded_rect([x + 2., HEIGHT - 4., end - x - 4., 2.], 0.75, ink)
                }
            };
        }
    }
    let x = beats(open.cursor) * open.beat;
    let mark = rail.fill(
        [
            [x - 4.5, HEIGHT - 7.0],
            [x + 4.5, HEIGHT - 7.0],
            [x, HEIGHT],
        ],
        theme.text,
    );
    canvas(mark)
        .absolute(0.0, 0.0)
        .size(width, HEIGHT)
        .a11y_hidden()
}

fn ticks(window: &Window, open: &Open, width: f32, theme: &Theme) -> El {
    if open.writing.is_some() {
        return rail(window, open, width, theme);
    }
    let meter = window.clip_meter();
    let mut marks = String::new();
    // Light marks for the grid. Beats are taller, bars tallest.
    for (every, y) in [
        (window.note_step(), 21),
        (meter.beat(), 18),
        (meter.bar(), 11),
    ] {
        let gap = beats(every) * open.beat;
        if gap < 5.0 || width / gap > 16_384.0 {
            continue;
        }
        for i in 1..=16_384_u16 {
            let x = f32::from(i) * gap;
            if x >= width {
                break;
            }
            let _always = write!(marks, "M{x} {y} V{HEIGHT} ");
        }
    }
    let x = beats(open.cursor) * open.beat;
    let pointer = [[x - 5.0, 16.0], [x + 5.0, 16.0], [x, HEIGHT]];
    let shape = Shape::new()
        .stroke_svg(&marks, 1.0, LineCap::Butt, theme.quiet)
        .fill(pointer, theme.text);
    canvas(shape)
        .absolute(0.0, 0.0)
        .size(width, HEIGHT)
        .a11y_hidden()
}

pub(crate) fn ruler(window: &Window, open: &Open, width: f32, theme: &Theme) -> El {
    let meters = MeterMap::from(window.clip_meter());
    let beat = open.beat;
    let step = window.note_step();
    let end = open
        .layers(window.studio.project())
        .map(|one| one.length)
        .max()
        .unwrap_or_default();
    let mut strip = el()
        .key(MARK)
        .role("slider")
        .label("Note cursor")
        .description_static(
            "Clip time. Paste starts here. Arrows move by the grid. Home and End go to the edges.",
        )
        .a11y_value(exact_point(open.cursor, &meters))
        .range_value(f64::from(beats(open.cursor)), 0.0, f64::from(beats(end)))
        .range_step(f64::from(beats(step)))
        .focus_ring(1.5, -1.0, theme.text)
        .cursor(Cursor::Pointer)
        .size(width, HEIGHT)
        .on_drag(move |window: &mut Window, drag, tx| {
            if drag.phase == Phase::Up {
                return;
            }
            if drag.phase == Phase::Down {
                tx.focus(MARK, false);
            }
            let at = window
                .edit_grid
                .delta(drag.x, beat, step, drag.press_mods.alt);
            move_to(window, at, end, tx);
        })
        .on_step(move |window: &mut Window, by, tx| {
            if let Some(open) = &window.open
                && let Ok(at) = step.times(i64::from(by)).and_then(|d| open.cursor.plus(d))
            {
                move_to(window, at, end, tx);
            }
        })
        .on_step_limit(move |window: &mut Window, last, tx| {
            move_to(window, if last { end } else { Quarters::ZERO }, end, tx);
        });
    if open.writing.is_some() || theme.look != theme::Look::Original {
        strip = beats_between(strip, &meters, width, beat, theme);
    }
    let inset = if open.writing.is_some() { 4.0 } else { 3.0 };
    for (x, words) in bars::numbers(&meters, width, beat) {
        strip = strip.child(
            text(words)
                .absolute(x + inset, 1.0)
                .font(if open.writing.is_some() {
                    theme.number()
                } else {
                    theme::small()
                })
                .color(if open.writing.is_some() {
                    theme.text
                } else {
                    theme.quiet
                })
                .a11y_hidden(),
        );
    }
    let corner = row()
        .size(KEYS, HEIGHT)
        .sticky_left(0.0)
        .fill(theme.ground)
        .child(actions::opener(window, theme));
    let head = el()
        .absolute(0.0, 16.0)
        .size(1.5, HEIGHT - 16.0)
        .fill(theme.progress)
        .live_offset(&open.head)
        .children(open.writing.as_ref().map(|_| {
            let tab = Shape::new().fill_svg("M0 0H10V4L5 9L0 4Z", theme.progress);
            canvas(tab).absolute(-4.0, -1.0).size(10.0, 9.0)
        }))
        .a11y_hidden();
    row()
        .h(HEIGHT)
        .sticky_top(0.0)
        .fill(theme.ground)
        .child(corner)
        .child(strip.child(ticks(window, open, width, theme)).child(head))
}

/// Count the beats as well as the bars when they have room for a name.
fn beats_between(mut strip: El, meters: &MeterMap, width: f32, scale: f32, theme: &Theme) -> El {
    let meter = meters.meter_in(0);
    let gap = beats(meter.beat()) * scale;
    if gap < 66.0 || width / gap > 512.0 {
        return strip;
    }
    for i in 1..=512_u16 {
        let x = f32::from(i) * gap;
        if x >= width - 42.0 {
            break;
        }
        if i % u16::from(meter.beats()) != 0
            && let Ok(at) = meter.beat().times(i64::from(i))
        {
            strip = strip.child(
                text(exact_point(at, meters))
                    .absolute(x + 4.0, 1.0)
                    .font(theme.number())
                    .color(theme.quiet)
                    .a11y_hidden(),
            );
        }
    }
    strip
}

/// A broken line so the solid, moving playhead stays distinct.
pub(crate) fn cursor(open: &Open, height: f32, theme: &Theme) -> El {
    let dashes = StrokeStyle::new()
        .with_cap(LineCap::Butt)
        .with_dash_array([4.0, 4.0]);
    let line =
        Shape::new().stroke_styled([[0.5, 0.0], [0.5, height]], false, 1.0, dashes, theme.text);
    canvas(line)
        .absolute(beats(open.cursor) * open.beat, 0.0)
        .size(1.0, height)
        .a11y_hidden()
}
