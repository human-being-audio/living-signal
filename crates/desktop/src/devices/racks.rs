//! A chain is another place for the familiar strip. The rack menu
//! creates it, chooses it, and sets limits without changing devices.

mod field;
mod macros;
pub(crate) use macros::View;
mod pages;
mod presets;

pub(crate) use presets::{finished, new_track};

use super::path::Path;
use crate::{
    Window, shape,
    theme::{self, Theme},
    transport::{button, list, word},
    window::Menu,
};
use project::{Device, Edit, Id, Layer, RackEdit, racks::NOTES};
use rune::{Align, El, Key, KeyEvent, ScrollSpec, Side, Tx, col, el, row, text};
use studio::Command;

const OPEN: &str = "racks";
const ROWS: &str = "rack-list";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    All,
    Chains(Id),
    Report(Id, usize),
    Layer(Id),
    Field(Id, field::Field),
    Macros(View),
}

impl Page {
    pub(crate) fn typing(self) -> bool {
        matches!(
            self,
            Self::Field(..) | Self::Macros(View::Name(..) | View::Push(..))
        )
    }
}

/// The layer may already be gone after an edit of the track.
fn find(w: &Window, layer: Id) -> Option<(&Device, usize, &Layer)> {
    let (on, _) = w.shown()?;
    let strip = w.studio.project().strip(on)?;
    let (at, slot) = strip.layer_at(layer)?;
    let rack = &strip.devices[at];
    Some((rack, slot, &rack.rack.as_deref()?.layers[slot]))
}

fn change(w: &mut Window, edit: RackEdit) -> bool {
    w.act(Command::Edit(Edit::Rack(edit)));
    w.studio.connection_problem().is_none()
}

fn show(w: &mut Window, page: Page, tx: &mut Tx) {
    w.open_menu(Menu::Racks(page), tx);
    if let Page::Macros(View::Knobs(id)) = page {
        let first = w
            .studio
            .project()
            .device(id)
            .and_then(|d| d.macros().first());
        let key = first.map_or_else(
            || "add-macro".into(),
            |m| format!("knob-{}-amount", m.id.get()),
        );
        tx.focus(key, tx.focus_visible());
    } else {
        tx.focus(ROWS, tx.focus_visible());
    }
}

pub(crate) fn close(w: &mut Window, tx: &mut Tx) {
    w.close_controls();
    tx.focus(OPEN, tx.focus_visible());
}

pub(crate) fn keys(w: &mut Window, page: Page, key: &KeyEvent, tx: &Tx) -> bool {
    if page.typing() {
        return matches!(key.key, Key::Command(_))
            && !['a', 'c', 'v', 'x', 'z']
                .iter()
                .any(|&letter| key.is_command(letter));
    }
    if matches!(&key.key, Key::Text(letter) if letter == " ") {
        return crate::automation::transport_key(w, " ", tx);
    }
    matches!(key.key, Key::Command(_))
}

fn back(w: &mut Window, tx: &mut Tx) {
    match w.menu {
        Some(Menu::Racks(Page::Macros(view))) => macros::back(w, view, tx),
        Some(Menu::Racks(Page::Field(id, field))) => field::restore(w, id, field, tx),
        Some(Menu::Racks(Page::Layer(id))) if let Some((rack, _, _)) = find(w, id) => {
            show(w, Page::Chains(rack.id), tx);
            tx.focus(format!("edit-chain-{id}"), tx.focus_visible());
        }
        Some(Menu::Racks(Page::Report(id, _))) => {
            show(w, Page::Chains(id), tx);
            tx.focus("rack-details", tx.focus_visible());
        }
        Some(Menu::Racks(Page::Chains(id))) => {
            show(w, Page::All, tx);
            tx.focus(format!("chains-{id}"), tx.focus_visible());
        }
        _ => close(w, tx),
    }
}

pub(super) fn added(w: &mut Window, rack: Id, before: usize, tx: &mut Tx) {
    let layers = w
        .studio
        .project()
        .device(rack)
        .and_then(|d| d.rack.as_deref());
    let layer = layers.and_then(|rack| rack.layers.get(before));
    let page = layer.map_or(Page::Chains(rack), |l| Page::Layer(l.id));
    show(w, page, tx);
}

fn enter(w: &mut Window, layer: Option<Id>, tx: &mut Tx) {
    w.layer = layer;
    w.menu = None;
    tx.focus("add-device", tx.focus_visible());
}

pub(super) fn new_device(w: &mut Window, notes: Option<Id>, tx: &mut Tx) {
    if let Some(layer) = notes {
        let device = Device::rack(NOTES, vec![Layer::new("Chain 1")]);
        let id = device.id;
        let edit = RackEdit::Append {
            layer,
            device,
            control: None,
        };
        if change(w, edit) {
            show(w, Page::Chains(id), tx);
        }
    } else {
        w.open_menu(Menu::Add, tx);
    }
}

impl Window {
    /// Show a rack, one of its chains, or the devices in that chain.
    pub fn show_rack(&mut self, track: usize, part: Id, devices: bool) {
        self.show_devices(track);
        let page = if let Some((rack, _, _)) = find(self, part) {
            if devices {
                self.layer = Some(part);
                self.menu = None;
                return;
            }
            self.layer = rack.layer;
            Page::Layer(part)
        } else {
            self.layer = self.studio.project().device(part).and_then(|r| r.layer);
            Page::Chains(part)
        };
        self.menu = Some(Menu::Racks(page));
    }
}

pub(super) fn add_button(path: &Path, t: &Theme) -> El {
    let notes = path.layer.filter(|_| path.notes_only);
    let title = if notes.is_some() {
        "Add note rack"
    } else {
        "New device"
    };
    let key = button("add-device", title, t).press_on_return();
    let key = if t.look == theme::Look::Original {
        key.child(shape::add(t.text))
    } else {
        key.gap(6.)
            .px(10.)
            .fill(t.text)
            .hover_fill(t.over_key())
            .press_fill(t.over_key())
            .child(shape::add(t.well))
            .child(text(title).font(t.label()).color(t.well))
    };
    key.on_press(move |w: &mut Window, tx: &mut Tx| new_device(w, notes, tx))
}

pub(super) fn empty(id: Id, notes: bool, t: &Theme) -> El {
    let (title, what) = if notes {
        ("Pass notes", "Add note rack")
    } else {
        ("Dry", "Add effect")
    };
    col()
        .w(super::WIDTH)
        .h(super::CONTROLS)
        .fill(t.panel)
        .padding(8.0)
        .gap(8.0)
        .child(word(title, t))
        .child(
            button("empty-chain", what, t)
                .press_on_return()
                .child(word(what, t))
                .on_press(move |w: &mut Window, tx: &mut Tx| {
                    new_device(w, notes.then_some(id), tx);
                }),
        )
}

pub(super) fn parent(path: &Path, t: &Theme) -> Option<El> {
    let id = path.parent?;
    Some(
        button("parent-rack", "Back to rack", t)
            .press_on_return()
            .child(shape::earlier(t.text))
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                w.layer = w.studio.project().device(id).and_then(|rack| rack.layer);
                show(w, Page::Chains(id), tx);
            }),
    )
}

pub(super) fn macros_button(id: Id, t: &Theme) -> El {
    button("rack-macros", "Macros", t)
        .press_on_return()
        .child(word("Macros", t))
        .child(shape::later(t.text))
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            w.close_controls();
            show(w, Page::Macros(View::Knobs(id)), tx);
        })
}

pub(super) fn chains(id: Id, at: usize, called: &str, title: &str, t: &Theme) -> El {
    button(&format!("rack-{at}"), &format!("Chains of {called}"), t)
        .press_on_return()
        .shrink()
        .min_w(0.0)
        .child(word(title, t).shrink().truncate())
        .on_press(move |w: &mut Window, tx: &mut Tx| show(w, Page::Chains(id), tx))
}

pub(super) fn button_for(w: &Window, t: &Theme) -> El {
    let open = matches!(w.menu, Some(Menu::Racks(_) | Menu::Voice(_)));
    button(OPEN, "Racks", t)
        .expanded(open)
        .press_on_return()
        .child(word("Racks", t))
        .on_press(|w: &mut Window, tx: &mut Tx| show(w, Page::All, tx))
}

fn item(key: &str, label: &str, t: &Theme) -> El {
    button(key, label, t)
        .press_on_return()
        .h(26.0)
        .w_full()
        .gap(6.0)
}

fn header(title: &str, page: Page, t: &Theme) -> El {
    let previous = (page != Page::All).then(|| {
        button(
            "rack-back",
            if page.typing() { "Cancel" } else { "Back" },
            t,
        )
        .press_on_return()
        .child(shape::earlier(t.text))
        .on_press(back)
    });
    let done = button("close-racks", "Close racks", t)
        .press_on_return()
        .child(shape::close(t.text))
        .on_press(close);
    row()
        .w_full()
        .items_center()
        .gap(8.0)
        .children(previous)
        .child(
            text(title)
                .font(theme::title())
                .color(t.text)
                .truncate()
                .shrink()
                .a11y_hidden(),
        )
        .child(el().grow(1.0))
        .children(if let Page::Chains(id) = page {
            Some(
                row()
                    .items_center()
                    .gap(6.0)
                    .child(macros_button(id, t))
                    .child(presets::save(id, t)),
            )
        } else {
            None
        })
        .child(done)
}

pub(super) fn panel(w: &Window, page: Page, height: f32, t: &Theme) -> El {
    let reason = presets::notice(w, page, t);
    let reserve = if reason.is_some() { 24.0 } else { 0.0 };
    let room = (height - super::height(w, height) - 106.0 - reserve).clamp(54.0, 395.0);
    let compact = matches!(page, Page::Chains(_)) && room < 86.0;
    let (title, contents) = pages::contents(w, page, compact, t)
        .unwrap_or_else(|| ("Chain no longer available".into(), vec![]));
    let rows = col()
        .key(ROWS)
        .w_full()
        .gap(2.0)
        .max_h(if compact { 54.0 } else { room })
        .scroll(ScrollSpec::default());
    let rows = if page.typing() || matches!(page, Page::Macros(View::Knobs(_))) {
        rows
    } else {
        rows.focus_group()
    };
    list("rack-panel", OPEN, (Side::Top, Align::Start), t)
        .role("dialog")
        .label(&title)
        .modal_tx(true, back)
        .w(
            if matches!(page, Page::Chains(_) | Page::Macros(_) | Page::Report(..)) {
                528.0
            } else {
                400.0
            },
        )
        .gap(8.0)
        .child(header(&title, page, t))
        .children(reason)
        .child(rows.children(contents))
}
