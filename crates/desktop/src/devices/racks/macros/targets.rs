//! Each choice names a chain, device and knob. Resolve a fresh list
//! after every edit. No position in that list is a saved address.
use std::collections::HashMap;

use project::{Id, Macro, MacroEdit, Parameter, Push, parameter::AMOUNT};
use rune::{El, Tx, col, row, text};

use super::{Panel, Theme, View, Window, button, change, fields, open, owner, word};
use crate::{devices::racks::item, shape, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Choice {
    pub source: Id,
    pub part: Id,
    pub what: &'static str,
    pub route: Option<Id>,
}

impl Choice {
    pub(super) fn key(self) -> String {
        format!("target-{}-{}", self.part, self.what)
    }
    pub(super) fn find(self, w: &Window) -> Option<Target> {
        all(w, self.source)?
            .into_iter()
            .find(|target| target.choice == self)
    }
    pub(super) fn existing(self, w: &Window) -> Option<&Push> {
        owner(w, self.source)?
            .2
            .routes
            .iter()
            .find(|p| Some(p.id) == self.route && self.part == p.part && self.what == p.what)
    }
}

pub(super) struct Target {
    choice: Choice,
    pub name: String,
    pub path: String,
    pub knob: Parameter,
}

fn all(w: &Window, source: Id) -> Option<Vec<Target>> {
    let (track, at, m) = owner(w, source)?;
    let song = w.studio.project();
    let strip = song.strip(track)?;
    let layout = strip.layout(track == song.tracks.len()).ok()?;
    let mut list = vec![];
    let mut paths = HashMap::<Id, String>::new();
    for (slot, d) in strip
        .devices
        .iter()
        .enumerate()
        .take(layout.devices[at].after)
        .skip(at)
    {
        let parent = d.layer.and_then(|id| paths.get(&id));
        let name = w.device_name(track, slot, d);
        let path = parent.map_or_else(|| name.clone(), |prefix| format!("{prefix} / {name}"));
        let mut add = |part, knob: Parameter, name: String| {
            let what = knob.key;
            let old = m
                .routes
                .iter()
                .find(|push| push.part == part && push.what == what);
            let choice = Choice {
                source,
                part,
                what,
                route: old.map(|p| p.id),
            };
            list.push(Target {
                choice,
                knob,
                name,
                path: path.clone(),
            });
        };
        for &knob in d.parameters() {
            add(d.id, knob, knob.name.into());
        }
        if slot != at {
            for (index, other) in d.macros().iter().enumerate() {
                add(
                    other.id,
                    AMOUNT,
                    format!("Macro {} {}", index + 1, other.name),
                );
            }
        }
        if let Some(rack) = &d.rack {
            for (index, layer) in rack.layers.iter().enumerate() {
                paths.insert(layer.id, format!("{path} / {} {}", index + 1, layer.name));
            }
        }
    }
    Some(list)
}

fn label(top: &str, bottom: &str, t: &Theme) -> El {
    col()
        .min_w(0.0)
        .grow(1.0)
        .gap(2.0)
        .child(text(top).font(theme::label()).color(t.text).truncate())
        .child(text(bottom).font(theme::small()).color(t.quiet).truncate())
}

pub(super) fn list(w: &Window, knob: &Macro, t: &Theme) -> Option<Panel> {
    let mut rows = vec![];
    for target in all(w, knob.id)? {
        let choice = target.choice;
        if choice.route.is_some() {
            continue;
        }
        let title = format!("Map to {} in {}", target.name, target.path);
        let pick = item(&choice.key(), &title, t)
            .h(42.0)
            .child(label(&target.name, &target.path, t))
            .child(shape::later(t.text))
            .on_press(move |w: &mut Window, tx: &mut Tx| fields::edit(w, choice, tx));
        rows.push(pick);
    }
    if rows.is_empty() {
        let empty = "No more controls to map in this rack.";
        rows.push(
            text(empty)
                .label(empty)
                .role("status")
                .font(theme::label())
                .color(t.text),
        );
    }
    Some((format!("Map {} to", knob.name), rows))
}

pub(super) fn routes(w: &Window, knob: &Macro, t: &Theme) -> Option<Vec<El>> {
    let all = all(w, knob.id)?;
    let mut rows = vec![];
    for (index, push) in knob.routes.iter().enumerate() {
        let source = knob.id;
        let route = push.id;
        let target = all.iter().find(|item| item.choice.route == Some(route));
        let (path, headline) = match target {
            Some(dest) => {
                let values = fields::summary(dest.knob, push);
                (dest.path.clone(), format!("{} · {values}", dest.name))
            }
            None => (
                format!("Mapping {}", index + 1),
                format!("Missing {}", push.what),
            ),
        };
        let line = format!("{headline} in {path}");
        let body = label(&headline, &path, t);
        let edit = if let Some(dest) = target {
            let choice = dest.choice;
            item(
                &format!("mapping-{route}"),
                &format!("Edit mapping {line}"),
                t,
            )
            .min_w(0.0)
            .shrink()
            .h(42.0)
            .child(body)
            .on_press(move |w: &mut Window, tx: &mut Tx| fields::edit(w, choice, tx))
        } else {
            body.label(&line).role("status")
        };
        let remove = button(
            &format!("remove-{route}"),
            &format!("Remove mapping {line}"),
            t,
        )
        .press_on_return()
        .child(word("Remove mapping", t))
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if change(w, MacroEdit::Disconnect { source, route }) {
                open(w, View::Source(source), tx);
                tx.focus("add-mapping", tx.focus_visible());
            }
        });
        rows.push(
            row()
                .key(format!("push-{route}"))
                .w_full()
                .items_center()
                .gap(6.0)
                .child(edit)
                .child(remove),
        );
    }
    Some(rows)
}
