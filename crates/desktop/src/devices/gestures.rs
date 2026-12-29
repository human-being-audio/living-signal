//! Device actions use the very same routing path and indices as the header.
use super::racks;
use crate::{Window, context::Popup, window::Menu};
use project::{Chain, Edit};
use rune::{PointerPress, Tx};
use studio::Command;

pub(super) fn chain(w: &mut Window, track: usize, point: PointerPress, tx: &mut Tx) {
    let path = w.path(track);
    let mut p = Popup::new("Devices", "add-device");
    if path.can_play && path.instrument.is_none() {
        p.add("Instrument…", |w, tx| w.open_menu(Menu::Instrument, tx));
    }
    let notes = path.layer.filter(|_| path.notes_only);
    p.add(
        if notes.is_some() {
            "Add note rack"
        } else {
            "New device…"
        },
        move |w, tx| racks::new_device(w, notes, tx),
    );
    p.add("Mixer controls…", |w, tx| w.open_menu(Menu::Mixer, tx));
    p.open(w, point, tx);
}

pub(super) fn device(w: &mut Window, track: usize, at: usize, point: PointerPress, tx: &mut Tx) {
    let path = w.path(track);
    let Some(place) = path.places.iter().find(|p| p.at == at) else {
        return;
    };
    let Some(device) = w.shown().and_then(|(_, devices)| devices.get(at)) else {
        return;
    };
    let mut p = Popup::new(w.device_name(track, at, device), format!("device-{at}"));
    if w.studio.has_editor(track, at) {
        p.add("Open editor", move |w, _| {
            w.act(Command::ShowPlugin { track, device: at });
        });
    }
    if !device.parameters().is_empty() {
        let id = device.id;
        p.add("Controls…", move |w, tx| {
            w.open_menu(Menu::Controls(id), tx);
        });
    }
    if !w.studio.settings(track, at).is_empty() {
        p.add("Automate…", move |w, tx| {
            w.open_menu(Menu::Setting(at), tx);
        });
    }
    let notes = path.layer.filter(|_| path.notes_only);
    p.add(
        if notes.is_some() {
            "Add note rack"
        } else {
            "New device…"
        },
        move |w, tx| racks::new_device(w, notes, tx),
    );
    if !place.instrument {
        p.section();
        for (label, dest) in [("Move back", place.earlier), ("Move on", place.later)] {
            p.item(label, "", dest.is_some(), move |w, _| {
                if let Some(to) = dest {
                    w.act(Command::Edit(Edit::Chain {
                        track,
                        change: Chain::Move { from: at, to },
                    }));
                }
            });
        }
        p.section();
        p.add("Delete device", move |w, _| {
            w.act(Command::Edit(Edit::Chain {
                track,
                change: Chain::Remove(at),
            }));
        });
    }
    p.open(w, point, tx);
}
