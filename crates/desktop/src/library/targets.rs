//! The track, gap or card under the pointer. Use the same destination
//! through a named button for a keyboard or a screen reader.
use super::{
    Family, Role, SEARCH, changed,
    panel::{glyph, word},
    place,
};
use crate::{
    Window,
    dragging::{self, Destination},
    shape,
    theme::Theme,
    transport::button,
    window::Stage,
};
use rune::{El, Tx, col, row, text};

// Drop areas use the same protocol as slots and chain headers.
pub(crate) fn instrument(view: El, w: &Window, index: usize, t: &Theme) -> El {
    dragging::target(view, w, Destination::Instrument(index), t)
}

pub(crate) fn track(view: El, w: &Window, index: usize, t: &Theme) -> El {
    dragging::target(view, w, Destination::Track(index), t)
}

pub(crate) fn new_track(w: &Window, t: &Theme) -> Option<El> {
    if w.studio.project().can_begin_clip() && w.chain.is_none() {
        return None;
    }
    new_target(w, t)
}

fn new_target(w: &Window, t: &Theme) -> Option<El> {
    if !w.library.open || w.stage != Stage::Play {
        return None;
    }
    let (version, selected) = (w.library.version, w.library.at);
    let id = format!("library-drop-track-{version}-{selected:?}");
    let face = button(&id, "Drop device on a new track", t)
        .press_on_return()
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if w.library.at != selected || w.library.version != version {
                return;
            }
            if let Some(at) = selected
                && let Some(edit) = place::plan(w, version, at, Destination::NewTrack)
            {
                place::apply(w, edit, tx);
            } else {
                tx.focus(SEARCH, true);
            }
        });
    let face = if w.studio.project().can_begin_clip() && w.chain.is_none() {
        let chosen = w.library.chosen();
        let title = if chosen.is_some() {
            "New track"
        } else {
            "Choose a device"
        };
        let detail = chosen.map_or_else(
            || "Search by name or maker".to_owned(),
            |i| format!("{} · {}", i.name(), i.family().title()),
        );
        let ink = t.well;
        face.w(252.)
            .h(68.)
            .px(14.)
            .gap(12.)
            .radius(t.edge(10.))
            .fill(t.text)
            .hover_fill(t.over_key())
            .press_fill(t.quiet)
            .description(format!("{title} · {detail}"))
            .child(glyph("M1.5 3H14.5V13H1.5Z M5 3V9 M8 3V9 M11 3V9", ink))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .gap(3.)
                    .child(text(title).font(crate::theme::heading()).color(ink))
                    .child(word(&detail, ink, t)),
            )
            .child(
                row()
                    .px(6.)
                    .h(24.)
                    .items_center()
                    .radius(t.edge(4.))
                    .border(1., ink.alpha(0.45))
                    .child(text("Enter").font(crate::theme::keycap()).color(ink))
                    .a11y_hidden(),
            )
    } else {
        face.h(24.)
            .gap(5.)
            .px(9.)
            .border(1., t.line)
            .fill(t.ground)
            .child(shape::add(t.quiet))
            .child(word("New track", t.quiet, t))
    };
    Some(dragging::target(face, w, Destination::NewTrack, t))
}

pub(crate) fn marker(w: &Window, track: usize, at: usize, t: &Theme) -> Option<El> {
    if !w.library.open || w.stage != Stage::Play {
        return None;
    }
    let before = w.studio.project().strip(track)?.devices.get(at)?;
    if before.kind == project::racks::NOTES {
        return None;
    }
    let name = format!("Insert after {}", w.device_name(track, at, before));
    let version = w.library.version;
    let gap = button(&format!("library-after-{version}-{track}-{at}"), &name, t)
        .press_on_return()
        .w(18.)
        .h_full()
        .px(0.)
        .fill(if w.library.gap == Some(Destination::After(track, at)) {
            t.on
        } else {
            t.ground
        })
        .help(name.as_str())
        .child(shape::add(t.quiet))
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if w.library.version == version {
                place::open_at(w, track, at, tx);
            }
        });
    Some(dragging::target(gap, w, Destination::After(track, at), t))
}

pub(crate) fn first(w: &Window, clip: El, t: &Theme) -> El {
    if let Some(add) = new_target(w, t) {
        return add;
    }
    let choice = button("first-instrument", "Choose an instrument", t)
        .h(30.)
        .gap(6.)
        .press_on_return()
        .child(glyph("M1.5 3H14.5V13H1.5Z M5 3V9 M8 3V9 M11 3V9", t.text))
        .child(word("Choose an instrument", t.text, t))
        .on_press(|w: &mut Window, tx: &mut Tx| {
            w.show_library();
            w.library.role = Role::Instruments;
            w.library.family = Family::Any;
            w.library.edit = rune::TextEdit::default();
            changed(w, tx);
            tx.focus(SEARCH, true);
        });
    col()
        .w(252.)
        .gap(9.)
        .items_center()
        .child(clip)
        .child(choice)
}

pub(crate) fn end(w: &Window, track: usize, t: &Theme) -> Option<El> {
    let b = &w.library;
    if !b.open || w.stage != Stage::Play {
        return None;
    }
    let target = Destination::Chain(track);
    let chosen = b
        .chosen()
        .filter(|item| place::locate(w, item, target).is_some());
    let track_name = w.labels.tracks.get(track).map_or("Mix", String::as_str);
    let label = chosen.map_or_else(
        || format!("Browse effects for {track_name}"),
        |i| format!("Add {} to {track_name}", i.name()),
    );
    let name = chosen.map_or("Effects", super::Item::name);
    let (version, at) = (b.version, b.at);
    let load = chosen.is_some();
    let id = format!("append-device-{version}-{track}-{at:?}");
    let end = button(&id, &label, t)
        .press_on_return()
        .help(label.as_str())
        .w(112.)
        .h_full()
        .gap(8.)
        .border(1., t.line)
        .fill(t.ground)
        .child(
            col()
                .w_full()
                .items_center()
                .gap(5.)
                .child(shape::add(t.text))
                .child(word(if load { "Add" } else { "Browse" }, t.quiet, t))
                .child(word(name, t.text, t)),
        )
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if w.chain != Some(track) || w.library.version != version || w.library.at != at {
                return;
            }
            if load {
                if let Some(at) = at
                    && let Some(edit) = place::plan(w, version, at, target)
                {
                    place::apply(w, edit, tx);
                }
            } else {
                w.library.edit = rune::TextEdit::default();
                w.library.gap = None;
                w.library.role = Role::Effects;
                w.library.family = Family::Any;
                changed(w, tx);
                tx.focus(SEARCH, true);
            }
        });
    Some(dragging::target(end, w, target, t))
}

/// Continue with a bar on the new instrument without arming it or pressing Play.
pub(crate) fn clip(w: &Window, track: usize, t: &Theme) -> Option<El> {
    use crate::window::Showing;
    let song = w.studio.project();
    let strip = song.tracks.get(track)?;
    if w.stage != Stage::Play
        || w.layer.is_some()
        || !strip.devices.iter().any(project::Device::is_instrument)
    {
        return None;
    }
    let at = w.studio.start();
    let action = match w.showing {
        Showing::Launcher
            if !song.scenes.is_empty() && w.studio.slot(track, 0) == project::Slot::Empty =>
        {
            "New clip in the first scene"
        }
        Showing::Arrangement if strip.placements.is_empty() => "New clip at the start marker",
        _ => return None,
    };
    let id = strip.id;
    let name = format!("New clip on {}", w.labels.tracks[track]);
    Some(
        button("instrument-clip", &name, t)
            .help(action)
            .press_on_return()
            .px(7.)
            .gap(4.)
            .child(shape::add(t.text))
            .child(word("New clip", t.text, t))
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                if w.chain != Some(track)
                    || w.studio
                        .project()
                        .tracks
                        .get(track)
                        .is_none_or(|s| s.id != id)
                {
                    return;
                }
                match w.showing {
                    Showing::Launcher => w.open_slot(track, 0, tx),
                    Showing::Arrangement => crate::arrangement::new_clip(w, track, at, tx),
                }
            }),
    )
}
