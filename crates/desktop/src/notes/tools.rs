//! Clip controls shared by the strip and the full-height editor.

use project::{Clip, Edit, Named};
use rune::{El, Tx, col, el, row, text};
use studio::{Command, length};

use super::{Open, TOP, entry, first, groove, pins, sources};
use crate::{
    Window, drops, naming, shape,
    theme::{self, Theme},
    transport::{button, word},
};

pub(super) fn clip_buttons(
    window: &Window,
    open: &Open,
    clip: &Clip,
    compact: bool,
    beside: bool,
    theme: &Theme,
) -> [El; 6] {
    let (index, bars, meter) = (open.clip, clip.length, window.clip_meter());
    let bar = meter.bar();
    let resize = move |by: i64| {
        move |window: &mut Window| {
            let by = bar.times(by).unwrap_or_default();
            let length = bars.plus(by).unwrap_or(bars);
            if length >= bar {
                window.act(Command::Edit(Edit::Length {
                    clip: index,
                    length,
                }));
            }
        }
    };
    let small = |key: &str, name: &str, words: &str| {
        button(key, name, theme).child(text(words).font(theme::label()).color(theme.text))
    };
    let size_button = |key: &str, label: &str, add| {
        let button = if open.writing.is_some() {
            let mark = if add {
                crate::glyph::add
            } else {
                crate::glyph::minus
            };
            button(key, label, theme)
                .w(24.0)
                .px(0.0)
                .press_fill(theme.on)
                .child(mark(theme.text))
        } else {
            small(key, label, if add { "+" } else { "−" })
        };
        button.on_press(resize(if add { 1 } else { -1 }))
    };
    let named = Named::Clip(index);
    let limit = if compact { 172.0 } else { 240.0 };
    let name = button("clip-name", &format!("Rename {}", clip.name), theme)
        .max_w(limit)
        .help(&clip.name)
        .child(
            text(&clip.name)
                .font(if beside {
                    theme::heading()
                } else {
                    theme::label()
                })
                .color(theme.text)
                .shrink()
                .truncate(),
        );
    let name = if open.sources.len() > 1 {
        sources::chooser(window, open, compact, theme)
    } else {
        name.on_press(move |window: &mut Window, tx: &mut Tx| window.name(named, tx))
    };
    [
        naming::field(window, named, limit.min(160.0), theme).unwrap_or(name),
        if beside {
            text(length(bars, meter))
                .font(theme::number())
                .color(theme.text)
                .truncate()
                .shrink()
        } else {
            word(&length(bars, meter), theme)
        },
        size_button("shorter", "One bar shorter", false),
        size_button("longer", "One bar longer", true),
        crate::edit_grid::grid_button(window, true, beside, theme),
        small(
            "sound",
            &format!("Choose a sound for {}", clip.name),
            "Sound",
        )
        .on_press(move |_: &mut Window, tx: &mut Tx| drops::choose(tx, index)),
    ]
}

/// Clip, grid, note values and zoom.
pub(super) fn bar(
    window: &Window,
    open: &Open,
    clip: &Clip,
    span: (i32, i32),
    available: f32,
    theme: &Theme,
) -> El {
    let compact = available < 1040.0;
    let gap = if compact { 3.0 } else { 8.0 };
    let separate = !clip.sounds.is_empty() && available < 1340.0;
    let index = open.clip;
    let small = |key: &str, name: &str, words: &str| {
        button(key, name, theme).child(text(words).font(theme::label()).color(theme.text))
    };
    let tools = row()
        .h(TOP)
        .px(3.0)
        .gap(gap)
        .items_center()
        .children(clip_buttons(window, open, clip, compact, false, theme))
        .children(crate::sound_edits::opener(clip, theme))
        .children(crate::anchors::opener(clip, compact, theme))
        .children((!clip.sounds.is_empty()).then(|| {
            if window.studio.project().take_lanes(clip.id).is_some() {
                return small(
                    "open-lanes",
                    &format!("Take lanes for {}", clip.name),
                    "Take lanes",
                )
                .has_popup(rune::HasPopup::Dialog)
                .help("Choose phrases from the recorded passes")
                .on_press(crate::comping::source);
            }
            let called = format!("Delete sound from {}", clip.name);
            small("remove-sound", &called, "Delete sound").on_press(move |window: &mut Window| {
                window.act(Command::Edit(Edit::RemoveSounds(index)));
            })
        }));
    let lane = row()
        .key("lane-tools")
        .items_center()
        .gap(gap)
        .child(pins::controls(open, span, compact, theme))
        .child(crate::zoom::clip_buttons(compact && !separate, theme))
        .children(entry::fit(open, false, theme));
    if separate {
        // Give the waveform actions the whole strip. A long source
        // name must not push the note controls out of reach.
        col()
            .w_full()
            .child(tool_strip(window, tools, None, gap, theme))
            .child(lane.px(8.0).h(TOP))
    } else {
        tool_strip(window, tools, Some(lane), gap, theme)
    }
}

/// Leave the way out in sight even while the other controls scroll.
fn tool_strip(window: &Window, tools: El, lane: Option<El>, gap: f32, theme: &Theme) -> El {
    // The same value control stays mounted when the column becomes a
    // row. A long clip name can scroll, leaving its controls in reach.
    let (tools, lane) = if window.writing_first_clip() {
        (tools, lane)
    } else {
        (tools.children(lane), None)
    };
    row()
        .key("clip-toolbar")
        .w_full()
        .h(TOP)
        .items_center()
        .px(5.0)
        .gap(gap)
        .child(
            el().key("clip-tools")
                .h_full()
                .grow(1.0)
                .min_w(0.0)
                .scroll_x()
                .child(tools),
        )
        .children(lane)
        .children(groove::shortcut(window, theme))
        .child(close_button(window, theme))
}

pub(super) fn close_button(window: &Window, theme: &Theme) -> El {
    button("close-notes", "Close notes", theme)
        .press_on_return()
        .gap(6.0)
        .help("Close notes")
        .children(
            window
                .writing_first_clip()
                .then(|| text("Close notes").font(theme::label()).color(theme.text)),
        )
        .child(if window.writing_first_clip() {
            crate::glyph::close(theme.text)
        } else {
            shape::close(theme.text)
        })
        .on_press(first::close)
}
