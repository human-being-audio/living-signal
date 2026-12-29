//! Read or write one sound. A file chooser belongs to the song
//! from which it was opened. The studio also checks the target
//! again after the file has arrived.

use std::path::Path;

use project::{
    Id,
    racks::{INSTRUMENT, NOTES},
};
use rune::{El, FileDialogOptions, Tx, row, text};
use studio::{Command, RackFile, RackResult};

use super::{Menu, Page, ROWS, Theme, Window, button, pages, show, theme, word};

fn dialog(title: &str) -> FileDialogOptions {
    FileDialogOptions {
        title: title.into(),
        filters: vec![("Rack".into(), vec!["rack".into()])],
        ..FileDialogOptions::default()
    }
}

pub(super) fn save(id: Id, t: &Theme) -> El {
    button("save-rack", "Save rack", t)
        .press_on_return()
        .child(word("Save rack", t))
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            let Some(device) = w.studio.project().device(id) else {
                return;
            };
            let name = match device.kind.as_str() {
                INSTRUMENT => "Instrument",
                NOTES => "Notes",
                _ => "Effect",
            };
            let opened = w.studio.opened();
            let options = FileDialogOptions {
                file_name: Some(format!("{name}.rack")),
                ..dialog("Save rack")
            };
            tx.save_file(options, move |w: &mut Window, answer, _| {
                if w.studio.opened() == opened {
                    crate::window::chosen(w, answer, |path| {
                        Command::RackFile(RackFile::Save { rack: id, path })
                    });
                }
            });
        })
}

fn target(w: &Window) -> Option<Id> {
    let (on, _) = w.shown()?;
    let strip = w.studio.project().strip(on)?;
    Some(w.path(on).layer.unwrap_or(strip.id))
}

fn choose(w: &Window, on: Option<Id>, tx: &mut Tx) {
    let opened = w.studio.opened();
    tx.open_file(dialog("Load rack"), move |w: &mut Window, answer, _| {
        if w.studio.opened() == opened {
            crate::window::chosen(w, answer, |path| {
                Command::RackFile(RackFile::Load { on, path })
            });
        }
    });
}

pub(super) fn load(t: &Theme) -> El {
    pages::named("load-rack", "Load rack", t).on_press(|w: &mut Window, tx: &mut Tx| {
        if let Some(id) = target(w) {
            choose(w, Some(id), tx);
        }
    })
}

pub(crate) fn new_track(w: &mut Window, tx: &mut Tx) {
    tx.focus("project", tx.focus_visible());
    choose(w, None, tx);
}

/// Follow the new sound only if the player is still at the
/// command that brought it in. Never take focus during playback.
pub(crate) fn finished(w: &mut Window, tx: &mut Tx) -> bool {
    let Some(result) = w.studio.take_rack_result() else {
        return false;
    };
    if let RackResult::Loaded { rack, on, .. } = &result
        && !w.studio.is_playing()
        && let Some((track, _)) = w.studio.project().device_at(*rack)
    {
        let here = match on {
            Some(id) => {
                w.menu == Some(Menu::Racks(Page::All))
                    && target(w) == Some(*id)
                    && tx.focused() == Some("load-rack")
            }
            None => w.menu.is_none() && tx.focused() == Some("project"),
        };
        if here {
            w.show_rack(track, *rack, false);
            tx.focus(ROWS, tx.focus_visible());
        }
    }
    w.rack_result = Some(result);
    true
}

fn file(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

fn said(words: &str, t: &Theme) -> El {
    text(words)
        .role("status")
        .label(words)
        .font(theme::label())
        .color(t.text)
        .truncate()
        .shrink()
}

pub(super) fn notice(w: &Window, page: Page, t: &Theme) -> Option<El> {
    if let Some(job) = w.studio.rack_file() {
        let what = match job {
            RackFile::Load { .. } => "Loading rack",
            RackFile::Save { .. } => "Saving rack",
        };
        return Some(said(what, t));
    }
    if let Some(why) = w.studio.rack_file_problem() {
        return Some(said(why, t));
    }
    receipt(w, page, t).or_else(|| w.studio.connection_problem().map(|why| said(why, t)))
}

fn receipt(w: &Window, page: Page, t: &Theme) -> Option<El> {
    match w.rack_result.as_ref()? {
        RackResult::Saved {
            rack,
            path,
            left,
            stored,
        } if page == Page::Chains(*rack) => {
            let name = format!("Saved {}", file(path));
            let count = left.len() + stored.len();
            let id = *rack;
            let details = (count > 0).then(|| {
                let title = format!("Details · {count}");
                button("rack-details", &title, t)
                    .press_on_return()
                    .description("What stayed in the song and which plugins were unavailable")
                    .child(word(&title, t))
                    .child(crate::shape::later(t.text))
                    .on_press(move |w: &mut Window, tx: &mut Tx| show(w, Page::Report(id, 0), tx))
            });
            Some(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(said(&name, t))
                    .children(details),
            )
        }
        RackResult::Loaded { rack, path, on }
            if page == Page::Chains(*rack)
                || (page == Page::All
                    && on.is_some()
                    && *on == target(w)
                    && w.studio.project().device(*rack).is_some()) =>
        {
            Some(said(&format!("Loaded {}", file(path)), t))
        }
        _ => None,
    }
}

const PAGE: usize = 16;

/// Keep the work to draw a frame bounded even when a large rack
/// has thousands of connections. Every entry gets a reader stop.
pub(super) fn report(w: &Window, rack: Id, start: usize, t: &Theme) -> Option<(String, Vec<El>)> {
    let RackResult::Saved {
        rack: id,
        path,
        left,
        stored,
    } = w.rack_result.as_ref()?
    else {
        return None;
    };
    let count = left.len() + stored.len();
    if *id != rack || start >= count {
        return None;
    }
    let end = (start + PAGE).min(count);
    let mut rows = vec![];
    for n in start..end {
        let title = if let Some(link) = left.get(n) {
            format!("Kept in song · {link}")
        } else {
            format!(
                "{} unavailable · Kept settings from the song",
                stored[n - left.len()]
            )
        };
        rows.push(
            text(&title)
                .key(format!("rack-detail-{n}"))
                .role("listitem")
                .label(&title)
                .focusable(true)
                .focus_ring(1.5, 1., t.text)
                .w_full()
                .padding(5.)
                .font(theme::label())
                .color(t.text)
                .wrap(),
        );
    }
    let turn = |title: &str, to: usize| {
        pages::named(title, title, t).on_press(move |w: &mut Window, tx: &mut Tx| {
            show(w, Page::Report(rack, to), tx);
            tx.focus(format!("rack-detail-{to}"), tx.focus_visible());
        })
    };
    if end < count {
        rows.push(turn("More details", end));
    }
    if start > 0 {
        rows.push(turn("Previous details", start.saturating_sub(PAGE)));
    }
    let title = format!("{}–{end} of {count} · {}", start + 1, file(path));
    Some((title, rows))
}

impl Window {
    /// A completed save and its list of connections for a still.
    pub fn show_saved_rack(&mut self, result: RackResult, details: bool) {
        if let RackResult::Saved { rack, .. } = &result
            && let Some((track, _)) = self.studio.project().device_at(*rack)
        {
            self.show_rack(track, *rack, false);
            if details {
                self.menu = Some(Menu::Racks(Page::Report(*rack, 0)));
            }
            self.rack_result = Some(result);
        }
    }
}
