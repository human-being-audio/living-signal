//! The file span and the direction of play are separate. An invalid
//! interval stays on screen while the player chooses another end.

use project::Device;
use rune::{Align, El, Side, Tx, col, el, row, text};
use studio::SampleDraft;

use super::{Field, State, Window, cancel, change, current, focus, request, wave};
use crate::{
    sound_edits::duration,
    theme::{self, Theme},
    transport::{button, list},
};

fn action(key: &str, label: &str, words: &str, theme: &Theme) -> El {
    button(key, label, theme)
        .fill(theme.ground)
        .press_on_return()
        .child(text(words).font(theme::label()).color(theme.text))
}

fn words(label: &str, theme: &Theme) -> El {
    text(label)
        .font(theme::label())
        .color(theme.quiet)
        .shrink()
        .truncate()
        .help(label)
}

pub(crate) fn source_buttons(window: &Window, device: &Device, theme: &Theme) -> Option<El> {
    if !device.accepts_sample() {
        return None;
    }
    let on = device.id;
    let v = current(window, on);
    let file = v.and_then(|v| window.studio.project().sound(v.sound));
    let name = file.map_or("No sample", |f| f.name.as_str());
    let title = words(name, theme).color(theme.text).w(258.0);
    let find = action("find-sample", "Find sound", "Find sound", theme).on_press(
        move |w: &mut Window, tx: &mut Tx| {
            w.close_controls();
            crate::finding::open_for(w, Some(on), tx);
        },
    );
    let edit = action("edit-sample", "Edit sample", "Edit sample", theme)
        .disabled(v.is_none())
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            w.show_sample(on);
            focus(w, tx);
        });
    Some(
        col()
            .gap(5.0)
            .child(title)
            .child(row().gap(6.0).child(find).child(edit)),
    )
}

fn heading(window: &Window, draft: &SampleDraft, theme: &Theme) -> El {
    let p = window.studio.project();
    let destination = draft.on().map_or_else(
        || "New track".to_owned(),
        |id| {
            p.device_at(id)
                .and_then(|(n, _)| p.tracks.get(n))
                .map_or_else(
                    || "Sampler unavailable".to_owned(),
                    |t| format!("Sampler on {}", t.name),
                )
        },
    );
    let name = &draft.file.name;
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(text("Sample").font(theme::title()).color(theme.text))
        .child(words(name, theme).color(theme.text))
        .child(el().grow(1.0))
        .child(words(&destination, theme))
}

fn file_line(draft: &SampleDraft, s: &State, theme: &Theme) -> El {
    let file = &draft.file;
    let length = duration(file.frames, file.rate);
    let line = format!("{} Hz · {} frames · {length}", file.rate, file.frames);
    let whole = s.visible == [0, s.frames];
    let controls = [
        ("sample-all", "Show whole file", "All", whole),
        ("sample-fit", "Zoom to selection", "Selection", false),
        ("sample-out", "Zoom out", "−", whole),
        ("sample-in", "Zoom in", "+", !s.closer()),
    ];
    let zoom = controls.into_iter().map(|(key, label, name, off)| {
        action(key, label, name, theme)
            .disabled(off)
            .help(label)
            .on_press(move |w: &mut Window, _: &mut Tx| {
                change(w, |s| match key {
                    "sample-all" => s.visible = [0, s.frames],
                    "sample-fit" => s.fit(),
                    _ => s.zoom(key == "sample-in"),
                });
            })
    });
    row()
        .w_full()
        .items_center()
        .gap(4.0)
        .child(words(&line, theme))
        .child(el().grow(1.0))
        .children(zoom)
}

fn status(window: &Window, draft: &SampleDraft, s: &State, theme: &Theme) -> El {
    let file = &draft.file;
    let v = s.selection;
    let n = v.end - v.from;
    let rate = window.studio.sample_rate();
    let length = if n == 1 {
        "1 frame".into()
    } else {
        format!("{n} frames")
    };
    let mut description = match s.root(rate) {
        Some(voice) => format!("{length} · {} at root", duration(voice.frames(), rate)),
        None => length,
    };
    let left = file.lost.partition_point(|g| g.from < v.end);
    let lost = left
        - file.lost[..left]
            .partition_point(|g| g.frames.is_some_and(|n| g.from.saturating_add(n) <= v.from));
    if lost > 0 {
        description.push_str(" · Lost sound");
    }
    let studio = &window.studio;
    let problem = s.problem(file).or_else(|| studio.sample_problem());
    let status = if studio.applying_sample() {
        "Preparing the keys"
    } else if studio.auditioning_sample() && studio.sample_progress().is_none() {
        "Preparing audition"
    } else {
        problem.unwrap_or(&description)
    };
    let [start, end] = s.visible;
    let shown = format!("Showing {start} – {end}");
    row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(
            words(status, theme)
                .role("status")
                .key("sample-status")
                .color(if problem.is_some() {
                    theme.text
                } else {
                    theme.quiet
                }),
        )
        .child(el().grow(1.0))
        .children((s.visible != [0, s.frames] && problem.is_none()).then(|| words(&shown, theme)))
}

fn cancel_button(theme: &Theme) -> El {
    action("sample-cancel", "Cancel", "Cancel", theme).on_press(cancel)
}

fn footer(window: &Window, s: &State, valid: bool, theme: &Theme) -> El {
    let studio = &window.studio;
    let busy = studio.applying_sample();
    let hearing = studio.auditioning_sample();
    let listen = if hearing {
        "Stop audition"
    } else {
        "Audition sample"
    };
    let reverse = s.selection.backwards;
    row()
        .w_full()
        .items_center()
        .gap(6.0)
        .child(
            action("sample-reverse", "Reverse", "Reverse", theme)
                .role("switch")
                .checked(reverse)
                .fill(if reverse { theme.on } else { theme.ground })
                .disabled(busy)
                .children(
                    reverse.then(|| el().absolute(10.0, 21.0).size(40.0, 2.0).fill(theme.text)),
                )
                .on_press(|w: &mut Window| {
                    change(w, |s| s.selection.backwards = !s.selection.backwards);
                }),
        )
        .child(
            action("sample-audition", listen, listen, theme)
                .disabled(busy || (!valid && !hearing))
                .help("Hear up to ten seconds at the root key, before tuning")
                .on_press(|w: &mut Window| request(w, true)),
        )
        .child(el().grow(1.0))
        .child(cancel_button(theme))
        .child(
            action("sample-apply", "Apply", "Apply", theme)
                .disabled(busy || !valid)
                .fill(if busy || !valid {
                    theme.ground
                } else {
                    theme.on
                })
                .on_press(|w: &mut Window| request(w, false)),
        )
}

pub(crate) fn view(window: &Window, room: f32, theme: &Theme) -> Option<El> {
    let editor = window.sampler.as_ref()?;
    let studio = &window.studio;
    let panel = list(
        "sample-editor",
        "transport",
        (Side::Bottom, Align::End),
        theme,
    )
    .role("dialog")
    .label("Sample")
    .modal_tx(true, cancel)
    .w(wave::WIDTH + 22.0)
    .gap(7.0);
    let (Some(draft), Some(s)) = (studio.sample_draft(), editor.ready.as_ref()) else {
        let line = studio
            .sample_problem()
            .unwrap_or(if studio.loading_sample() {
                "Reading sample"
            } else {
                "Sample unavailable"
            });
        return Some(
            panel.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(6.0)
                    .child(words(line, theme).role("status"))
                    .child(el().grow(1.0))
                    .child(cancel_button(theme)),
            ),
        );
    };
    let busy = studio.applying_sample();
    let height = (room - 238.0).clamp(52.0, 224.0);
    let fields = Field::ALL.map(|f| f.view(s, theme).disabled(busy));
    Some(
        panel
            .child(heading(window, draft, theme))
            .child(file_line(draft, s, theme))
            .child(wave::view(window, draft, s, height, theme).disabled(busy))
            .child(row().gap(6.0).children(fields))
            .child(status(window, draft, s, theme))
            .child(footer(window, s, s.problem(&draft.file).is_none(), theme)),
    )
}
