//! Clip controls shared by the strip and the full-height editor.

use project::{Clip, Edit, Named};
use rune::{El, Tx, col, el, row, text};
use studio::{Command, length};

use super::{Open, TOP, entry, groove, pins, sources};
use crate::{
    Window, drops, naming,
    theme::Theme,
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
        button(key, name, theme).child(text(words).font(theme.label()).color(theme.text))
    };
    let size_button = |key: &str, label: &str, add| {
        let mark = if add {
            crate::glyph::add
        } else {
            crate::glyph::minus
        };
        let button = button(key, label, theme)
            .w(24.)
            .px(0.)
            .press_fill(theme.on)
            .child(mark(theme.text));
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
                    theme.heading()
                } else {
                    theme.label()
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
                .font(theme.number())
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

/// Give the lane its own line before it can obscure the grid control.
pub(super) fn two_rows(clip: &Clip, width: f32) -> bool {
    width < 1000. || (!clip.sounds.is_empty() && width < 1340.)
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
    let compact = available < 1220.0;
    let gap = if compact { 3.0 } else { 8.0 };
    let separate = two_rows(clip, available);
    let index = open.clip;
    let small = |key: &str, name: &str, words: &str| {
        button(key, name, theme).child(text(words).font(theme.label()).color(theme.text))
    };
    let tools = row()
        .key("clip-fields")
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
        .child(entry::fit(open, false, theme));
    if separate {
        col()
            .key("clip-toolbar")
            .w_full()
            .child(tool_strip(window, tools, None, gap, theme).key("fields"))
            .child(lane.px(8.0).h(TOP))
    } else {
        tool_strip(window, tools, Some(lane), gap, theme)
    }
}

/// Leave the way out in sight even while the other controls scroll.
fn tool_strip(window: &Window, tools: El, lane: Option<El>, gap: f32, theme: &Theme) -> El {
    // The same value control stays mounted when the column becomes a
    // row. A long clip name can scroll, leaving its controls in reach.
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
        .children(
            window
                .open
                .as_ref()
                .filter(|_| !super::first::devices_in_strip(window))
                .and_then(|o| super::detail::devices(window, o, o.sources.len() > 1, theme)),
        )
        .children(groove::shortcut(window, theme))
        .children(
            window
                .open
                .as_ref()
                .map(|o| super::layout::switch(o, false, theme)),
        )
        .child(close_button(window, theme))
}

/// The dock shares its steppers and lane with the expanded panel.
/// Moving the clip controls here keeps the pitch area tall.
pub(super) fn dock(window: &Window, open: &Open, clip: &Clip, t: &Theme) -> El {
    let [name, length, minus, plus, grid, sound] =
        clip_buttons(window, open, clip, open.sources.len() <= 1, false, t);
    let paint = open.paint(window, t);
    let title = row()
        .items_center()
        .gap(7.)
        .w(if open.sources.len() > 1 {
            306.
        } else {
            super::inspector::WIDTH
        })
        .px(10.)
        .child(el().size(4., 20.).radius(2.).fill(paint.drawn))
        .child(name.shrink().min_w(0.).h(26.).fill(t.panel));
    let bar = row()
        .items_center()
        .gap(3.)
        .radius(t.edge(5.))
        .fill(t.readout())
        .child(minus)
        .child(length)
        .child(plus);
    row()
        .h(super::layout::DOCK)
        .w_full()
        .pr(6.)
        .gap(8.)
        .items_center()
        .border_sides([0., 0., 1., 0.], t.line)
        .fill(t.panel)
        .child(title)
        .children(super::detail::devices(
            window,
            open,
            open.sources.len() > 1,
            t,
        ))
        .child(bar)
        .child(grid)
        .child(sound.gap(5.).child(crate::glyph::sound(t.text)))
        .child(el().grow(1.))
        .children(groove::shortcut(window, t))
        .child(crate::zoom::clip_buttons(false, t))
        .child(entry::fit(open, false, t))
        .child(el().w(1.).h(18.).fill(t.line))
        .child(super::layout::switch(open, false, t))
        .child(close_button(window, t))
}

pub(super) fn close_button(window: &Window, theme: &Theme) -> El {
    button("close-notes", "Close notes", theme)
        .press_on_return()
        .gap(6.)
        .help("Close notes")
        .children(
            window
                .roll_expanded()
                .then(|| text("Close notes").font(theme.label()).color(theme.text)),
        )
        .child(crate::glyph::close(theme.text))
        .on_press(super::layout::close)
}
