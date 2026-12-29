//! Choose a source of marks and refine them before one shared edit.
use rune::{Align, El, Side, Tx, el, row, text};
use studio::SliceBy;
use timing::Quarters;

use super::{KEY, Preview, STEPS, Theme, WIDTH, Window, apply, button, change, close, waveform};
use crate::{shape, theme, transport};

pub(super) fn word(key: &str, label: &str, caption: &str, on: bool, theme: &Theme) -> El {
    button(key, label, theme)
        .disabled(!on)
        .press_on_return()
        .px(7.0)
        .fill(theme.well)
        .child(
            text(caption)
                .font(theme::label())
                .color(if on { theme.text } else { theme.quiet }),
        )
}

pub(super) fn arrow(key: &str, label: &str, earlier: bool, on: bool, theme: &Theme) -> El {
    let color = if on { theme.text } else { theme.quiet };
    let icon = if earlier {
        shape::earlier(color)
    } else {
        shape::later(color)
    };
    button(key, label, theme)
        .disabled(!on)
        .press_on_return()
        .help(label)
        .fill(theme.well)
        .w(25.0)
        .child(icon)
}

fn navigate(p: &Preview, theme: &Theme) -> El {
    let count = p.draft.marks().len();
    let tracks = &p.draft;
    let name = if count == 0 {
        "No marks".into()
    } else {
        format!("Mark {} of {count}", p.index + 1)
    };
    let has_one = p.mark().is_some();
    let last = tracks.edges()[1].frame;
    row()
        .w_full()
        .items_center()
        .gap(5.0)
        .child(text("Slice sound").font(theme::title()).color(theme.text))
        .child(el().grow(1.0))
        .child(
            arrow(
                "slice-prev",
                "Previous slice mark",
                true,
                p.index > 0,
                theme,
            )
            .on_press(|w: &mut Window, tx: &mut Tx| change(w, tx, |p| p.step(-1, false))),
        )
        .child(text(name).font(theme::label()).color(theme.text))
        .child(
            arrow(
                "slice-next",
                "Next slice mark",
                false,
                p.index + 1 < count,
                theme,
            )
            .on_press(|w: &mut Window, tx: &mut Tx| change(w, tx, |p| p.step(1, false))),
        )
        .child(
            word(
                "slice-before",
                "Add slice mark before",
                "Before",
                has_one && count < 127,
                theme,
            )
            .help("Split the previous slice in half (Shift A)")
            .on_press(|w: &mut Window, tx: &mut Tx| change(w, tx, |p| p.add(true))),
        )
        .child(
            word(
                "slice-add",
                "Add slice mark",
                if has_one { "After" } else { "Add" },
                count < 127 && last > 0,
                theme,
            )
            .help("Split the next slice in half (A)")
            .on_press(|w: &mut Window, tx: &mut Tx| change(w, tx, |p| p.add(false))),
        )
        .child(
            word(
                "slice-remove",
                "Remove slice mark",
                "Remove",
                has_one,
                theme,
            )
            .on_press(|w: &mut Window, tx: &mut Tx| change(w, tx, Preview::remove)),
        )
}

fn choices(p: &Preview, theme: &Theme) -> El {
    let mut bar = row().w_full().items_center().gap(3.0);
    for (key, label, short, method) in [
        (
            "transients",
            "Slice at transients",
            "Transients",
            SliceBy::Transients,
        ),
        (
            "anchors",
            "Slice at beat anchors",
            "Anchors",
            SliceBy::Anchors,
        ),
        (
            "quarters",
            "Slice into quarter notes",
            "1/4",
            SliceBy::Grid(Quarters::whole(1)),
        ),
        (
            "eighths",
            "Slice into eighth notes",
            "1/8",
            SliceBy::Grid(Quarters::new(1, 2).expect("half")),
        ),
        (
            "sixteenths",
            "Slice into sixteenth notes",
            "1/16",
            SliceBy::Grid(Quarters::new(1, 4).expect("a quarter")),
        ),
        (
            "thirty-seconds",
            "Slice into thirty-second notes",
            "1/32",
            SliceBy::Grid(Quarters::new(1, 8).expect("an eighth")),
        ),
    ] {
        let chosen = p.method == Some(method);
        let control = word(&format!("slice-{key}"), label, short, true, theme)
            .fill(if chosen { theme.on } else { theme.well })
            .checked(chosen)
            .grow(1.0)
            .help(label)
            .description_static("Replace the marks in this preview")
            .on_press(move |w: &mut Window, tx: &mut Tx| change(w, tx, |p| p.suggest(method)));
        bar = bar.child(control);
    }
    bar
}

fn adjust(window: &Window, p: &Preview, theme: &Theme) -> El {
    let selected = p.mark();
    let name = selected.map_or_else(
        || "Add a mark to begin".into(),
        |m| {
            let place = studio::exact_point(m.at, window.studio.meters());
            format!("{place}  ·  Frame {}", m.frame)
        },
    );
    row()
        .w_full()
        .gap(5.0)
        .items_center()
        .child(
            arrow(
                "slice-left",
                "One frame earlier",
                true,
                selected.is_some(),
                theme,
            )
            .on_press(|w: &mut Window, tx: &mut Tx| change(w, tx, |p| p.step(-1, true))),
        )
        .child(
            text(name)
                .font(theme::label())
                .color(theme.text)
                .shrink()
                .truncate(),
        )
        .child(
            arrow(
                "slice-right",
                "One frame later",
                false,
                selected.is_some(),
                theme,
            )
            .on_press(|w: &mut Window, tx: &mut Tx| change(w, tx, |p| p.step(1, true))),
        )
        .child(el().grow(1.0))
        .child(
            word(
                "slice-less",
                "Zoom out",
                "−",
                p.zoom + 1 < STEPS.len(),
                theme,
            )
            .w(26.0)
            .on_press(|w: &mut Window, tx: &mut Tx| change(w, tx, |p| p.zoom(false))),
        )
        .child(
            text(format!("1 ∶ {}", STEPS[p.zoom]))
                .font(theme::small())
                .color(theme.quiet),
        )
        .child(
            word("slice-more", "Zoom in", "+", p.zoom > 0, theme)
                .w(26.0)
                .on_press(|w: &mut Window, tx: &mut Tx| change(w, tx, |p| p.zoom(true))),
        )
}

fn status(p: &Preview, theme: &Theme) -> El {
    let note = if let Some(why) = p.problem {
        why.to_owned()
    } else if p.draft.marks().is_empty() {
        "No marks inside the selection. Try a grid or add one.".to_owned()
    } else if p.omitted != 0 {
        format!(
            "{} marks left out to fit the spacing or the 128-pad limit.",
            p.omitted
        )
    } else {
        "Drag to adjust. Double-click between marks to add one.".to_owned()
    };
    text(note)
        .key("slice-status")
        .role("status")
        .w_full()
        .truncate()
        .color(if p.problem.is_some() {
            theme.text
        } else {
            theme.quiet
        })
        .font(theme::label())
}

fn actions(p: &Preview, theme: &Theme) -> El {
    let enabled = !p.draft.marks().is_empty();
    let n = p.draft.marks().len() + 1;
    let summary = if enabled {
        format!("{n} slices and {n} pads")
    } else {
        "No slices yet".into()
    };
    row()
        .w_full()
        .items_center()
        .gap(5.0)
        .child(text(summary).font(theme::label()).color(theme.text))
        .child(el().grow(1.0))
        .child(word("slice-cancel", "Cancel", "Cancel", true, theme).on_press(close))
        .child(
            word(
                "slice-apply",
                "Slice and make pads",
                "Slice and make pads",
                enabled,
                theme,
            )
            .fill(if enabled { theme.on } else { theme.well })
            .on_press(apply),
        )
}

pub(super) fn view(window: &Window, p: &Preview, room: f32, theme: &Theme) -> El {
    let height = (room - 304.0).clamp(32.0, 142.0);
    transport::list("slice-editor", KEY, (Side::Bottom, Align::Start), theme)
        .role("dialog")
        .label("Slice sound")
        .w(WIDTH + 22.0)
        .gap(6.0)
        .modal_tx(true, close)
        .child(navigate(p, theme))
        .child(choices(p, theme))
        .child(waveform::overview(p, theme))
        .child(waveform::detail(window, p, height, theme))
        .child(adjust(window, p, theme))
        .child(status(p, theme))
        .child(actions(p, theme))
}
