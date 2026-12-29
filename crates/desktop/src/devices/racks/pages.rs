//! Choose a device to group, a chain to play or a range to set.

use project::{
    Device, Id, Layer, RackEdit,
    racks::{INSTRUMENT, NOTES},
};
use rune::{El, Tx, col, el, row, text};

use super::{Page, Window, added, button, change, enter, field, find, item, show, word};
use crate::{
    shape,
    theme::{self, Theme},
    window::Menu,
};

type Panel = (String, Vec<El>);

pub(super) fn named(key: &str, title: &str, t: &Theme) -> El {
    item(key, title, t)
        .child(
            text(title)
                .font(theme::label())
                .color(t.text)
                .truncate()
                .shrink(),
        )
        .child(el().grow(1.0))
}

fn wrap(w: &mut Window, id: Id, tx: &mut Tx) {
    if change(w, RackEdit::Wrap(id))
        && let Some(layer) = w.studio.project().device(id).and_then(|d| d.layer)
        && let Some((rack, _, _)) = find(w, layer)
    {
        show(w, Page::Chains(rack.id), tx);
    }
}

fn before(w: &mut Window, id: Id, tx: &mut Tx) {
    if change(w, RackEdit::Before(id))
        && let Some((track, at)) = w.studio.project().device_at(id)
        && let Some(strip) = w.studio.project().strip(track)
        && let Some(rack) = at.checked_sub(1).and_then(|at| strip.devices.get(at))
    {
        show(w, Page::Chains(rack.id), tx);
    }
}

fn go(key: &str, title: &str, page: Page, t: &Theme) -> El {
    named(key, title, t)
        .child(shape::later(t.text))
        .on_press(move |w: &mut Window, tx: &mut Tx| show(w, page, tx))
}

fn all(w: &Window, track: usize, devices: &[Device], t: &Theme) -> Panel {
    let path = w.path(track);
    let label = w.labels.tracks.get(track).map_or("Mix", String::as_str);
    let title = path.names.last().map_or(label, String::as_str);
    let mut rows = vec![];
    if let Some(id) = path.layer {
        rows.push(go("own-chain", "Edit this chain", Page::Layer(id), t));
    }
    for place in path.places {
        let at = place.at;
        let name = w.device_name(track, at, &devices[at]);
        let id = devices[at].id;
        if devices[at].is_rack() {
            rows.push(go(
                &format!("chains-{id}"),
                &format!("Chains of {name}"),
                Page::Chains(id),
                t,
            ));
        }
        let label = format!("Group {name} in rack");
        rows.push(
            named(&format!("group-{id}"), &label, t)
                .on_press(move |w: &mut Window, tx: &mut Tx| wrap(w, id, tx)),
        );
        if place.instrument {
            let label = format!("Add note rack before {name}");
            rows.push(
                named("before-instrument", &label, t)
                    .on_press(move |w: &mut Window, tx: &mut Tx| before(w, id, tx)),
            );
        }
    }
    rows.push(super::presets::load(t));
    (format!("Racks · {title}"), rows)
}

fn chain(layer: &Layer, index: usize, kind: &str, compact: bool, t: &Theme) -> El {
    let id = layer.id;
    let name = format!("{} · {}", index + 1, layer.name);
    let details = field::summary(layer, kind);
    let open = item(
        &format!("enter-{id}"),
        &format!("Devices in chain {name}"),
        t,
    )
    .min_w(0.0)
    .shrink()
    .h(if compact { 26.0 } else { 42.0 })
    .a11y_value(&details)
    .child(
        if compact {
            row().items_center().gap(8.0)
        } else {
            col().gap(2.0)
        }
        .min_w(0.0)
        .grow(1.0)
        .child(
            text(&name)
                .font(theme::label())
                .color(t.text)
                .truncate()
                .shrink(),
        )
        .child(
            text(&details)
                .font(theme::small())
                .color(t.quiet)
                .truncate()
                .shrink(),
        ),
    )
    .child(word("Devices", t))
    .child(shape::later(t.text))
    .on_press(move |w: &mut Window, tx: &mut Tx| enter(w, Some(id), tx));
    let edit = button(
        &format!("edit-chain-{id}"),
        &format!("Edit chain {name}"),
        t,
    )
    .press_on_return()
    .child(word("Edit", t))
    .on_press(move |w: &mut Window, tx: &mut Tx| show(w, Page::Layer(id), tx));
    row()
        .w_full()
        .items_center()
        .gap(4.0)
        .child(open)
        .child(edit)
}

fn chains(w: &Window, track: usize, id: Id, compact: bool, t: &Theme) -> Option<Panel> {
    let song = w.studio.project();
    let (on, at) = song.device_at(id)?;
    let d = song.device(id).filter(|_| track == on)?;
    let layers = &d.rack.as_deref()?.layers;
    let instruments = d.kind == INSTRUMENT;
    let count = layers.len();
    let mut rows: Vec<_> = layers
        .iter()
        .enumerate()
        .map(|(index, layer)| chain(layer, index, &d.kind, compact, t))
        .collect();
    let label = match d.kind.as_str() {
        INSTRUMENT => "Add instrument chain",
        NOTES => "Add note chain",
        _ => "Add effect chain",
    };
    let add = named("add-chain", label, t)
        .disabled(count == project::racks::CHAINS)
        .child(shape::add(t.text))
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if instruments {
                w.open_menu(Menu::Voice(id), tx);
            } else {
                let edit = RackEdit::Add {
                    rack: id,
                    first: None,
                    control: None,
                };
                if change(w, edit) {
                    added(w, id, count, tx);
                }
            }
        });
    rows.push(add);
    if count == 1 {
        let parent = d.layer;
        rows.push(named("ungroup", "Ungroup rack", t).on_press(
            move |w: &mut Window, tx: &mut Tx| {
                if change(w, RackEdit::Ungroup(id)) {
                    enter(w, parent, tx);
                }
            },
        ));
    }
    Some((w.device_name(on, at, d), rows))
}

fn edit(d: &Device, n: usize, layer: &Layer, t: &Theme) -> Option<Panel> {
    let id = layer.id;
    let rack = d.id;
    let count = d.rack.as_deref()?.layers.len();
    let mut rows = vec![
        named("chain-devices", "Devices in this chain", t)
            .child(shape::later(t.text))
            .on_press(move |w: &mut Window, tx: &mut Tx| enter(w, Some(id), tx)),
    ];
    rows.extend(field::lines(layer, &d.kind, t));
    let mut moving = row().w_full().gap(4.0).items_center();
    for (key, name, to) in [
        ("earlier-chain", "Move back", n.checked_sub(1)),
        ("later-chain", "Move on", (n + 1 < count).then_some(n + 1)),
    ] {
        let move_to = button(key, name, t)
            .press_on_return()
            .child(word(name, t))
            .disabled(to.is_none())
            .on_press(move |w: &mut Window| {
                if let Some(to) = to {
                    change(w, RackEdit::Move { layer: id, to });
                }
            });
        moving = moving.child(move_to);
    }
    let delete = button("delete-chain", "Delete chain", t)
        .press_on_return()
        .child(word("Delete chain", t))
        .disabled(count == 1)
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if change(w, RackEdit::Remove(id)) {
                if w.layer == Some(id) {
                    w.layer = w.studio.project().device(rack).and_then(|d| d.layer);
                }
                show(w, Page::Chains(rack), tx);
            }
        });
    rows.push(moving.child(el().grow(1.0)).child(delete));
    Some((format!("Chain {} · {}", n + 1, layer.name), rows))
}

pub(super) fn contents(w: &Window, page: Page, compact: bool, t: &Theme) -> Option<Panel> {
    let (track, devices) = w.shown()?;
    match page {
        Page::All => Some(all(w, track, devices, t)),
        Page::Report(id, start) => super::presets::report(w, id, start, t),
        Page::Chains(id) => chains(w, track, id, compact, t),
        Page::Macros(view) => super::macros::contents(w, track, view, t),
        Page::Layer(id) => {
            let (d, n, layer) = find(w, id)?;
            edit(d, n, layer, t)
        }
        Page::Field(id, field) => Some(field::input(w, find(w, id)?.2, field, t)),
    }
}
