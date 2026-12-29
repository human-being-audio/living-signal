//! A short page at any window height, including in a new song.
//! The whole relative path stays available for speech and on hover.

use rune::{Align, El, Key, Side, Tx, col, el, row, text, text_input};
use studio::{Candidate, place};

use super::{
    CHOOSE, SEARCH, Window, add, audition, changed, choose, close, key, on_row, select, wave,
};
use crate::{
    theme::{self, Theme},
    transport::{button, list},
};

fn word(label: &str, theme: &Theme) -> El {
    text(label)
        .color(theme.quiet)
        .font(theme::label())
        .shrink()
        .truncate()
}

fn action(key: &str, name: &str, short: &str, theme: &Theme) -> El {
    button(key, name, theme)
        .fill(theme.ground)
        .child(text(short).color(theme.text).font(theme::label()))
}

fn heading(window: &Window, theme: &Theme) -> El {
    let studio = &window.studio;
    let title = if window.browser.on.is_some() {
        "Find sound for Sampler"
    } else {
        "Find sounds"
    };
    let name = studio.found().map_or("", |folder| folder.folder.as_str());
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            text(title)
                .font(theme::title())
                .color(theme.text)
                .a11y_hidden(),
        )
        .child(word(name, theme).help(name))
        .child(el().grow(1.0))
        .child(action(CHOOSE, "Choose folder", "Choose folder", theme).on_press(choose))
        .child(action("close-finder", "Close Find sounds", "×", theme).on_press(close))
}

fn search(window: &Window, theme: &Theme) -> El {
    text_input(&window.browser.edit, theme::label())
        .key(SEARCH)
        .label("Search sounds")
        .placeholder("Search sounds", theme.quiet)
        .single_line()
        .max_len(120)
        .w_full()
        .h(24.0)
        .px(7.0)
        .py(3.5)
        .fill(theme.ground)
        .border(1.0, theme.line)
        .color(theme.text)
        .focus_ring(1.5, 1.0, theme.text)
        .on_edit(|window: &mut Window| &mut window.browser.edit)
        .on_input_change(changed)
        .on_submit(|window: &mut Window, tx| select(window, 0, tx))
        .on_input_key(|window: &mut Window, event, tx| {
            if event.key == Key::Down {
                select(window, 0, tx);
                true
            } else {
                false
            }
        })
}

fn entry(file: &Candidate, at: usize, page: usize, picked: bool, theme: &Theme) -> El {
    let name = &file.name;
    let folder = &file.folder;
    let full = if folder.is_empty() {
        name.clone()
    } else {
        format!("{folder}/{name}")
    };
    let label = format!("{} · {full}", at + 1);
    let file = text(name)
        .color(theme.text)
        .font(theme::label())
        .shrink()
        .truncate()
        .a11y_hidden();
    let parent = text(folder)
        .color(theme.quiet)
        .font(theme::small())
        .max_w(126.0)
        .truncate()
        .a11y_hidden();
    button(&key(at), &label, theme)
        .w_full()
        .fill(if picked { theme.on } else { theme.ground })
        .checked(picked)
        .help(&full)
        .description_static("Return auditions this file. Up and Down choose another file.")
        .child(
            text(if picked { "✓" } else { "" })
                .font(theme::label())
                .w(16.0)
                .color(theme.text)
                .a11y_hidden(),
        )
        .child(file)
        .child(el().grow(1.0).min_w(6.0))
        .child(parent)
        .on_press(move |window: &mut Window, tx: &mut Tx| select(window, at, tx))
        .on_key(move |window: &mut Window, event, tx| on_row(window, at, page, event, tx))
}

fn page_buttons(window: &Window, page: usize, theme: &Theme) -> El {
    let b = &window.browser;
    let n = b.rows.len();
    let first = b.at / page * page;
    let count = if n == 0 {
        "0 sounds".to_owned()
    } else {
        format!("{} of {n}", b.at + 1)
    };
    let incomplete = window.studio.found().is_some_and(|list| list.incomplete);
    let previous = first.saturating_sub(page);
    let next = first + page;
    row()
        .w_full()
        .gap(5.0)
        .items_center()
        .child(word(&count, theme).role("status"))
        .children(incomplete.then(|| word("Incomplete list", theme)))
        .child(el().grow(1.0))
        .child(
            action("results-back", "Previous sounds", "‹", theme)
                .disabled(first == 0)
                .on_press(move |w: &mut Window, tx: &mut Tx| select(w, previous, tx)),
        )
        .child(
            action("results-forward", "Next sounds", "›", theme)
                .disabled(next >= n)
                .on_press(move |w: &mut Window, tx: &mut Tx| select(w, next, tx)),
        )
}

fn results(window: &Window, page: usize, theme: &Theme) -> El {
    let b = &window.browser;
    let count = b.rows.len();
    let first = b.at / page * page;
    let list = window.studio.found();
    let mut rows = col()
        .role("list")
        .label("Sounds found")
        .w_full()
        .gap(2.0)
        .focus_group();
    for at in first..count.min(first + page) {
        if let Some(file) = list.and_then(|list| list.get(b.rows[at])) {
            rows = rows.child(entry(file, at, page, at == b.at, theme));
        }
    }
    let empty = if window.studio.finding() {
        "Looking for sounds"
    } else if let Some(why) = window.studio.audition_problem() {
        why
    } else if list.is_none() {
        "No folder chosen"
    } else if b.edit.text.is_empty() {
        "No WAV files"
    } else {
        "No matches"
    };
    col()
        .w(350.0)
        .gap(6.0)
        .child(search(window, theme))
        .children((count > 0).then_some(rows))
        .children((count == 0).then(|| word(empty, theme).role("status")))
        .child(el().grow(1.0))
        .child(page_buttons(window, page, theme))
}

fn detail(window: &Window, file: &Candidate, height: f32, theme: &Theme) -> El {
    let studio = &window.studio;
    let about = studio.auditioned().filter(|info| info.file == file.choice);
    let playing = studio.auditioning().filter(|a| a.0 == file.choice);
    let waiting = matches!(playing, Some((_, None)));
    let label = if playing.is_some() {
        "Stop audition"
    } else {
        "Audition"
    };
    let at = place(studio.start(), studio.meters());
    let add_name = format!("Add to new track at {at}");
    let mut right = col().w(wave::WIDTH).gap(6.0).child(
        text(&file.name)
            .font(theme::title())
            .color(theme.text)
            .truncate()
            .help(&file.name),
    );
    if let Some(info) = about {
        let channels = if info.channels == 1 { "Mono" } else { "Stereo" };
        let duration = wave::seconds(info, 1000);
        let shape = format!("{duration} · {} Hz · {channels}", info.rate);
        right = right
            .child(word(&shape, theme))
            .child(wave::view(window, info, height, theme));
    } else if !file.folder.is_empty() {
        right = right.child(word(&file.folder, theme).help(&file.folder));
    }
    let origin = about.map(|info| format!("From {}", wave::seconds(info, window.browser.from)));
    let line = if waiting {
        Some("Reading")
    } else {
        origin.as_deref()
    };
    let listen = action("audition", label, label, theme)
        .help("Hear up to ten seconds without adding the file to the song")
        .on_press(audition);
    let keys = action("keys-found", "On keys", "On keys", theme)
        .help(if window.browser.on.is_some() {
            "Choose an interval for this sampler"
        } else {
            "Choose an interval for the keys of a new track"
        })
        .disabled(waiting)
        .on_press(super::to_keys);
    let add = action("add-found", &add_name, "Add to new track", theme)
        .disabled(waiting)
        .on_press(add);
    right
        .child(el().grow(1.0))
        .children(
            studio
                .audition_problem()
                .map(|why| word(why, theme).role("status").help(why)),
        )
        .child(
            row()
                .items_center()
                .w_full()
                .child(listen)
                .child(el().grow(1.0))
                .children(line.map(|s| word(s, theme))),
        )
        .child(
            row()
                .items_center()
                .w_full()
                .gap(5.0)
                .children(window.browser.on.is_none().then_some(add))
                .children(
                    window
                        .browser
                        .on
                        .is_none()
                        .then(|| word(&format!("At {at}"), theme)),
                )
                .child(el().grow(1.0))
                .child(keys),
        )
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the number of visible rows is clamped between four and ten"
)]
pub(crate) fn view(window: &Window, room: f32, theme: &Theme) -> Option<El> {
    if !window.browser.open {
        return None;
    }
    let panel = list(
        "find-sounds",
        "transport",
        (Side::Bottom, Align::End),
        theme,
    )
    .role("dialog")
    .label(if window.browser.on.is_some() {
        "Find sound for Sampler"
    } else {
        "Find sounds"
    })
    .gap(8.0)
    .modal_tx(true, close)
    .child(heading(window, theme));
    let file = window
        .browser
        .selected()
        .and_then(|f| window.studio.found()?.get(f));
    if window.studio.found().is_none() && !window.studio.finding() {
        let line = window
            .studio
            .audition_problem()
            .unwrap_or("No folder chosen");
        let body = word(line, theme).role("status").help(line);
        return Some(panel.w(410.0).child(body));
    }
    if file.is_none() {
        return Some(panel.w(665.0).child(results(window, 4, theme)));
    }
    let page = ((room - 186.0) / 26.0).clamp(4.0, 10.0) as u16;
    let height = f32::from(page) * 26.0 + 64.0;
    let wave = (height - 127.0).min(178.0);
    let body = row()
        .w_full()
        .h(height)
        .gap(12.0)
        .child(results(window, usize::from(page), theme))
        .child(el().w(1.0).h_full().fill(theme.line))
        .children(file.map(|file| detail(window, file, wave, theme)));
    Some(panel.w(665.0).child(body))
}
