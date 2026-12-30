//! Device actions use the very same routing path and indices as the header.
use super::{
    path::{self, Follow, Place},
    racks,
};
use crate::{
    Window,
    context::Popup,
    shape,
    theme::{Look, Theme},
    transport::button,
    window::Menu,
};
use project::{Chain, Edit, Id};
use rune::{El, PointerPress, Tx};
use studio::Command;

/// Keep the original device as the target while the worker can change
/// state between drawing the button and receiving the press.
#[derive(Clone, Copy)]
pub(super) enum PluginAction {
    Open,
    Restart,
}

impl PluginAction {
    pub(super) fn button(
        self,
        w: &Window,
        (track, device): (usize, usize),
        id: Id,
        name: &str,
        t: &Theme,
    ) -> El {
        let song = w.studio.opened();
        let prefix = match self {
            Self::Open => "open",
            Self::Restart => "start",
        };
        button(&format!("{prefix}-{}", id.get()), name, t)
            .focus_return(path::card_key(id))
            .press_on_return()
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                let here = w
                    .studio
                    .project()
                    .strip(track)
                    .and_then(|strip| strip.devices.get(device))
                    .map(|d| d.id);
                if w.chain != Some(track) || w.studio.opened() != song || here != Some(id) {
                    return;
                }
                match self {
                    Self::Open if w.studio.has_editor(track, device) => {
                        w.act(Command::ShowPlugin { track, device });
                    }
                    Self::Restart
                        if matches!(
                            w.studio.condition(track, device),
                            Some(studio::Condition::Stopped(_))
                        ) =>
                    {
                        w.act(Command::StartAgain { track, device });
                        // Start again disappears even while the plugin starts.
                        // Its card survives both success and another failure.
                        let card = path::card_key(id);
                        tx.focus(card.clone(), true);
                        tx.scroll_into_view_in("chain", card);
                    }
                    Self::Open | Self::Restart => {}
                }
            })
    }
}

pub(super) fn heading(
    Place {
        track,
        at,
        instrument: is_instrument,
        earlier: back,
        later: next,
    }: Place,
    id: Id,
    top: El,
    called: &str,
    theme: &Theme,
) -> El {
    if is_instrument {
        return top;
    }
    let fill = if theme.look == Look::Original {
        theme.control
    } else {
        theme.panel
    };
    let action = |key: String, what: &str, mark: El, enabled: bool| {
        button(&key, &format!("{what} {called}"), theme)
            .press_on_return()
            .px(6.0)
            .fill(fill)
            .child(mark)
            .disabled(!enabled)
    };
    let move_btn = |what: &str, mark: El, dest: Option<usize>, follow: Follow| {
        let forward = matches!(follow, Follow::Later);
        action(path::move_key(id, forward), what, mark, dest.is_some()).on_press(
            move |window: &mut Window, tx: &mut Tx| {
                if let Some(to) = dest {
                    window.move_device(track, at, to, follow, tx);
                }
            },
        )
    };
    let color = |enabled| if enabled { theme.text } else { theme.quiet };
    crate::dragging::source(top, crate::dragging::Source::Device { track, index: at })
        .child(move_btn(
            "Move back",
            shape::earlier(color(back.is_some())),
            back,
            Follow::Earlier,
        ))
        .child(move_btn(
            "Move on",
            shape::later(color(next.is_some())),
            next,
            Follow::Later,
        ))
        .child(
            action(
                path::delete_key(id),
                "Delete",
                shape::close(theme.text),
                true,
            )
            .on_press(move |window: &mut Window| {
                window.act(Command::Edit(Edit::Chain {
                    track,
                    change: Chain::Remove(at),
                }));
            }),
        )
}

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
    let mut p = Popup::new(w.device_name(track, at, device), path::card_key(device.id));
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
        let id = device.id;
        p.add("Automate…", move |w, tx| {
            w.open_menu(Menu::Setting(id), tx);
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
            p.item(label, "", dest.is_some(), move |w, tx| {
                if let Some(to) = dest {
                    w.move_device(track, at, to, Follow::Card, tx);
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
