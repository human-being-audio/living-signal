//! The rack owns the knobs. A mapping never edits the knob it reaches.
mod fields;
mod targets;

use project::{
    Edit, Id, Macro, MacroEdit, Within,
    macros::{MACROS, ROUTES},
    parameter::AMOUNT,
};
use rune::{El, Tx, el, row};
use studio::Command;

use super::{Page, Theme, Window, button, close, pages::named, shape, show, word};
use crate::{devices::controls::macro_row, window::Menu};
use targets::Choice;

pub(crate) type Panel = (String, Vec<El>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum View {
    Knobs(Id),
    Source(Id),
    Targets(Id),
    Name(Id, Option<Id>),
    Push(Choice),
}

impl Window {
    /// Show the macro controls and optionally the mappings on one knob.
    pub fn show_macros(&mut self, track: usize, rack: Id, source: Option<Id>) {
        self.show_rack(track, rack, false);
        self.menu = Some(Menu::Racks(Page::Macros(
            source.map_or(View::Knobs(rack), View::Source),
        )));
    }
}

fn change(w: &mut Window, edit: MacroEdit) -> bool {
    w.act(Command::Edit(Edit::Macro(edit)));
    w.studio.connection_problem().is_none()
}

fn open(w: &mut Window, view: View, tx: &mut Tx) {
    w.close_controls();
    show(w, Page::Macros(view), tx);
}

fn owner(w: &Window, id: Id) -> Option<(usize, usize, &Macro)> {
    let project = w.studio.project();
    let (track, Within::Macro(slot, index)) = project.part_at(id)? else {
        return None;
    };
    let source = project
        .strip(track)?
        .devices
        .get(slot)?
        .macros()
        .get(index)?;
    Some((track, slot, source))
}

fn parent(w: &Window, id: Id) -> Option<Id> {
    let (track, slot, _) = owner(w, id)?;
    Some(w.studio.project().strip(track)?.devices[slot].id)
}

pub(super) fn back(w: &mut Window, view: View, tx: &mut Tx) {
    let (page, key) = match view {
        View::Knobs(id) => {
            w.close_controls();
            (Page::Chains(id), "rack-macros".into())
        }
        View::Source(id) => {
            let Some(rack) = parent(w, id) else {
                return close(w, tx);
            };
            (Page::Macros(View::Knobs(rack)), format!("map-{id}"))
        }
        View::Targets(id) => (Page::Macros(View::Source(id)), "add-mapping".into()),
        View::Name(rack, None) => (Page::Macros(View::Knobs(rack)), "add-macro".into()),
        View::Name(_, Some(id)) => (Page::Macros(View::Source(id)), "rename-macro".into()),
        View::Push(choice) => match choice.route {
            Some(route) => (
                Page::Macros(View::Source(choice.source)),
                format!("mapping-{route}"),
            ),
            None => (Page::Macros(View::Targets(choice.source)), choice.key()),
        },
    };
    show(w, page, tx);
    tx.focus(key, tx.focus_visible());
}

fn knobs(w: &Window, track: usize, id: Id, t: &Theme) -> Option<Panel> {
    let project = w.studio.project();
    let (on, slot) = project.device_at(id)?;
    let device = project
        .device(id)
        .filter(|d| d.rack.is_some() && on == track)?;
    let title = format!("Macros · {}", w.device_name(track, slot, device));
    let macros = device.macros();
    let readings = w.readings();
    let mut rows = vec![];
    for (n, knob) in macros.iter().enumerate() {
        let source = knob.id;
        let heard = readings.get(&(source, AMOUNT.id)).copied();
        let slider = macro_row(w, knob, n, heard, t);
        let count = knob.routes.len();
        let total = if count == 1 {
            "1 mapping".into()
        } else {
            format!("{count} mappings")
        };
        let label = format!("Map macro {} {}", n + 1, knob.name);
        let edit = button(&format!("map-{source}"), &label, t)
            .press_on_return()
            .a11y_value(total)
            .child(word(&format!("Map · {count}"), t))
            .child(shape::later(t.text))
            .on_press(move |w: &mut Window, tx: &mut Tx| open(w, View::Source(source), tx));
        rows.push(
            row()
                .key(format!("macro-row-{source}"))
                .w_full()
                .gap(8.0)
                .items_center()
                .child(slider)
                .child(el().grow(1.0))
                .child(edit),
        );
    }
    let add = named("add-macro", "Add macro", t)
        .disabled(macros.len() == MACROS)
        .child(shape::add(t.text))
        .on_press(move |w: &mut Window, tx: &mut Tx| fields::name(w, id, None, tx));
    rows.push(add);
    Some((title, rows))
}

fn source(w: &Window, rack: Id, knob: &Macro, t: &Theme) -> Option<Panel> {
    let id = knob.id;
    let mut rows = vec![
        named("rename-macro", "Rename macro", t)
            .on_press(move |w: &mut Window, tx: &mut Tx| fields::name(w, rack, Some(id), tx)),
    ];
    rows.extend(targets::routes(w, knob, t)?);
    rows.push(
        named("add-mapping", "Map", t)
            .disabled(knob.routes.len() == ROUTES)
            .child(shape::add(t.text))
            .on_press(move |w: &mut Window, tx: &mut Tx| open(w, View::Targets(id), tx)),
    );
    rows.push(named("delete-macro", "Delete macro", t).on_press(
        move |w: &mut Window, tx: &mut Tx| {
            if change(w, MacroEdit::Remove(id)) {
                open(w, View::Knobs(rack), tx);
                tx.focus("add-macro", tx.focus_visible());
            }
        },
    ));
    Some((format!("Mappings · {}", knob.name), rows))
}

pub(super) fn contents(w: &Window, track: usize, view: View, t: &Theme) -> Option<Panel> {
    match view {
        View::Knobs(id) => knobs(w, track, id, t),
        View::Source(id) => source(w, parent(w, id)?, owner(w, id)?.2, t),
        View::Targets(id) => targets::list(w, owner(w, id)?.2, t),
        View::Name(rack, id) => fields::rename(w, rack, id, t),
        View::Push(choice) => fields::ends(w, choice, t),
    }
}
