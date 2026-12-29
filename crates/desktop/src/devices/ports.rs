//! The strip that hosts a plugin chooses its keys and where its
//! outputs go. A receiver can also let go of an output itself.
mod inventory;

use crate::{
    Window, shape,
    theme::{self, Theme},
    transport::{button, list, word},
    window::Menu,
};
use inventory::Page;
use inventory::{Endpoint, endpoints, tap, track};
use project::{Connection, Edit, PortEdit};
use rune::{Align, El, Key, KeyEvent, ScrollSpec, Side, Tx, col, el, row, text};
use studio::{Command, Condition};

const OPEN: &str = "connections";
const ROWS: &str = "port-list";
const CLOSE: &str = "close-ports";

/// Keep the opener even as the player moves between ports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Panel {
    page: Page,
    sidechain: Option<project::Id>,
}

fn sidechain_key(id: project::Id) -> String {
    format!("sidechain-{}", id.get())
}

impl Window {
    /// Show a strip's connections for a still. For one port give
    /// the device position, port number and whether it's an input.
    pub fn show_connections(&mut self, on: usize, port: Option<(usize, u32, bool)>) {
        self.show_devices(on);
        let page = port.and_then(|(slot, n, input)| {
            let id = self.studio.project().strip(on)?.devices.get(slot)?.id;
            Some(if input {
                Page::Input(id, n)
            } else {
                Page::Output(id, n)
            })
        });
        self.menu = Some(Menu::Connections(Panel {
            page: page.unwrap_or(Page::All),
            sidechain: None,
        }));
    }
}

pub(super) fn button_for(w: &Window, on: usize, t: &Theme) -> Option<El> {
    let open = matches!(w.menu, Some(Menu::Connections(_)));
    (open || w.studio.has_audio_ports(on)).then(|| {
        button(OPEN, &format!("Connections on {}", track(w, on)), t)
            .expanded(open)
            .focus_return("close-devices")
            .press_on_return()
            .child(word("Connections", t))
            .on_press(|w: &mut Window, tx: &mut Tx| show(w, Page::All, tx))
    })
}

/// Index the inputs once per visible chain. A route may come from
/// any other track, including one outside the current view.
#[derive(Default)]
pub(super) struct Sidechains(std::collections::HashMap<project::Id, Vec<Endpoint>>);

impl Sidechains {
    pub(super) fn new(w: &Window, on: usize, visible: bool) -> Self {
        let mut inputs = Self::default();
        if visible && w.studio.has_audio_ports(on) {
            for port in endpoints(w, on).into_iter().filter(Endpoint::input) {
                inputs.0.entry(port.device).or_default().push(port);
            }
        }
        inputs
    }

    /// Open the exact port on this instance. For several inputs
    /// let the player choose from all the sources and taps.
    pub(super) fn pick(&self, w: &Window, id: project::Id, called: &str, t: &Theme) -> Option<El> {
        let inputs = self.0.get(&id)?;
        let one = inputs.first()?;
        let (page, title) = if inputs.len() > 1 {
            (Page::All, "Inputs".to_owned())
        } else {
            (one.page, one.summary(w))
        };
        let key = sidechain_key(id);
        let label = format!("Sidechain on {called}");
        let words = title.split_once(" · ").map_or(title.as_str(), |(_, s)| s);
        let pick = button(&key, &label, t)
            .press_on_return()
            .focus_return(super::path::card_key(id))
            .px(5.)
            .gap(4.)
            .shrink()
            .grow(1.)
            .a11y_value(title.as_str())
            .description(one.called())
            .child(
                text(words)
                    .font(t.label())
                    .color(t.text)
                    .truncate()
                    .shrink(),
            )
            .child(el().grow(1.))
            .child(shape::unfolded(t.quiet))
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                open(
                    w,
                    Panel {
                        page,
                        sidechain: Some(id),
                    },
                    tx,
                );
            });
        Some(
            row()
                .w_full()
                .h(24.)
                .gap(5.)
                .items_center()
                .child(text("Sidechain").font(theme::small()).color(t.quiet))
                .child(pick),
        )
    }
}

fn show(w: &mut Window, page: Page, tx: &mut Tx) {
    let sidechain = if let Some(Menu::Connections(panel)) = w.menu {
        panel.sidechain
    } else {
        None
    };
    open(w, Panel { page, sidechain }, tx);
}

fn open(w: &mut Window, panel: Panel, tx: &mut Tx) {
    w.open_menu(Menu::Connections(panel), tx);
    tx.focus(ROWS, tx.focus_visible());
}

pub(crate) fn close(w: &mut Window, tx: &mut Tx) {
    if let Some(Menu::Connections(Panel {
        sidechain: Some(id),
        ..
    })) = w.menu.take()
        && let Some((track, devices)) = w.shown()
    {
        let target = if endpoints(w, track)
            .iter()
            .any(|p| p.input() && p.device == id)
        {
            sidechain_key(id)
        } else if devices.iter().any(|d| d.id == id) {
            super::path::card_key(id)
        } else {
            "add-device".to_owned()
        };
        tx.focus(target.clone(), tx.focus_visible());
        tx.scroll_into_view_in("chain", target);
        return;
    }
    let target = if w.chain.is_some_and(|on| w.studio.has_audio_ports(on)) {
        OPEN
    } else {
        "close-devices"
    };
    tx.focus(target, tx.focus_visible());
}

pub(crate) fn keys(w: &mut Window, key: &KeyEvent, tx: &Tx) -> bool {
    if matches!(&key.key, Key::Text(letter) if letter == " ") {
        return crate::automation::transport_key(w, " ", tx);
    }
    matches!(key.key, Key::Command(_))
}

fn back(w: &mut Window, tx: &mut Tx) {
    if let Some(Menu::Connections(Panel { page, .. })) = w.menu
        && page != Page::All
    {
        show(w, Page::All, tx);
        if w.chain
            .is_some_and(|on| endpoints(w, on).iter().any(|e| e.page == page))
        {
            tx.focus(page.key(), tx.focus_visible());
        }
    } else {
        close(w, tx);
    }
}

fn edit(w: &mut Window, tx: &mut Tx, action: &PortEdit) {
    w.act(Command::Edit(Edit::Connect(action.clone())));
    let Some(on) = w.chain else { return };
    let Some(Menu::Connections(Panel { page, .. })) = w.menu else {
        return;
    };
    if !w.studio.has_audio_ports(on) {
        close(w, tx);
    } else if page == Page::All || !endpoints(w, on).iter().any(|e| e.page == page) {
        show(w, Page::All, tx);
    }
}

fn line(key: &str, label: &str, t: &Theme) -> El {
    button(key, label, t)
        .w_full()
        .press_on_return()
        .justify_start()
        .gap(8.0)
        .fill(t.panel)
}

fn name(called: &str, t: &Theme) -> El {
    text(called)
        .font(theme::label())
        .color(t.text)
        .truncate()
        .shrink()
        .a11y_hidden()
}

fn dot(w: &Window, on: usize, t: &Theme) -> El {
    el().w(8.0)
        .h(8.0)
        .radius(2.0)
        .fill(w.paint(Some(on), t).signal)
}

fn overview(w: &Window, port: &Endpoint, t: &Theme) -> El {
    let page = port.page;
    let detail = port.summary(w);
    let side = if port.input() { "In" } else { "Out" };
    let to = match &*port.wires {
        [(Some(i), _)] => Some(dot(w, *i, t)),
        _ => None,
    };
    line(&page.key(), &port.called(), t)
        .a11y_value(&detail)
        .child(
            text(side)
                .w(28.0)
                .font(theme::label())
                .color(t.quiet)
                .a11y_hidden(),
        )
        .child(name(&port.name, t))
        .child(el().grow(1.0))
        .children(to)
        .child(
            text(&detail)
                .font(theme::label())
                .color(t.quiet)
                .truncate()
                .shrink()
                .a11y_hidden(),
        )
        .child(shape::later(t.text))
        .on_press(move |w: &mut Window, tx: &mut Tx| show(w, page, tx))
}

fn incoming(w: &Window, wire: &Connection) -> (Option<usize>, String) {
    let song = w.studio.project();
    let from = song.device_at(wire.part);
    let source = from.map_or_else(
        || "Missing plugin".into(),
        |(i, at)| format!("{}, {}", track(w, i), inventory::plugin(w, i, at)),
    );
    let number = wire.port.number;
    let panel = from.and_then(|(i, at)| w.studio.audio_ports(i, at));
    let current = panel.as_ref().and_then(|p| {
        p.outputs()
            .iter()
            .find(|b| b.number == number && b.connected)
    });
    let status = match from {
        Some((i, at)) if w.studio.condition(i, at) == Some(Condition::Starting) => "Starting · ",
        Some(pair) if current.is_none() || w.studio.missing().contains(&pair) => "Missing · ",
        _ => "",
    };
    let title = current.map_or(&wire.port.name, |b| &b.name).trim();
    let port = if title.is_empty() {
        format!("Port {number}")
    } else {
        format!("{title} ({number})")
    };
    (from.map(|(i, _)| i), format!("{status}{source}, {port}"))
}

fn receiving(
    w: &Window,
    on: usize,
    wire: &Connection,
    from: Option<usize>,
    label: &str,
    t: &Theme,
) -> El {
    let song = w.studio.project();
    let number = wire.port.number;
    let action = PortEdit::Receive {
        track: song.tracks[on].id,
        device: wire.part,
        output: wire.port.clone(),
        on: false,
    };
    let key = format!("receive-{}-{number}", wire.part);
    line(&key, &format!("Disconnect {label}"), t)
        .children(from.map(|i| dot(w, i, t)))
        .child(name(label, t))
        .child(el().grow(1.0))
        .child(word("Disconnect", t))
        .on_press(move |w: &mut Window, tx: &mut Tx| edit(w, tx, &action))
}

fn heading(label: &str, t: &Theme) -> El {
    text(label).font(theme::label()).color(t.quiet).truncate()
}

fn all(w: &Window, on: usize, ports: &[Endpoint], t: &Theme) -> Vec<El> {
    let mut rows = vec![];
    let mut last = None;
    for port in ports {
        if last != Some(port.device) {
            rows.push(heading(&port.plugin, t));
            last = Some(port.device);
        }
        rows.push(overview(w, port, t));
    }
    if let Some(owner) = w.studio.project().tracks.get(on) {
        let mut wires = owner.inputs.routes().peekable();
        if wires.peek().is_some() {
            rows.push(heading("Receiving from", t));
            let labels: Vec<_> = wires.map(|wire| (wire, incoming(w, wire))).collect();
            let mut seen = std::collections::HashMap::new();
            for (_, (_, label)) in &labels {
                *seen.entry(label).or_insert(0usize) += 1;
            }
            for (i, (wire, (from, label))) in labels.iter().enumerate() {
                let distinct = (seen[label] > 1).then(|| format!("{label} (connection {})", i + 1));
                let label = distinct.as_deref().unwrap_or(label);
                rows.push(receiving(w, on, wire, *from, label, t));
            }
        }
    }
    rows
}

fn choice(row: El, label: &str, input: bool, selected: bool, action: PortEdit, t: &Theme) -> El {
    let mark = if selected {
        shape::on(t.text)
    } else {
        shape::off(t.quiet)
    };
    row.role(if input { "radio" } else { "checkbox" })
        .checked(selected)
        .fill(if selected { t.on } else { t.panel })
        .child(name(label, t))
        .child(el().grow(1.0))
        .child(mark)
        .on_press(move |w: &mut Window, tx: &mut Tx| edit(w, tx, &action))
}

fn inputs(w: &Window, on: usize, port: &Endpoint, t: &Theme) -> Vec<El> {
    let listen = |source| PortEdit::Listen {
        device: port.device,
        input: port.port.clone(),
        source,
    };
    let nothing = choice(
        line("no-input", "Nothing", t),
        "Nothing",
        true,
        port.wires.is_empty(),
        listen(None),
        t,
    );
    let mut rows = vec![nothing];
    let song = w.studio.project();
    let blocked = song.reached_from(on);
    for (i, src) in song.tracks.iter().enumerate() {
        if blocked[i] || !port.available {
            continue;
        }
        for after in [false, true] {
            let selected = port.wires.contains(&(Some(i), after));
            let label = format!("{} {}", track(w, i), tap(after));
            let key = format!("listen-{}-{after}", src.id);
            let item = line(&key, &label, t).child(dot(w, i, t));
            rows.push(choice(
                item,
                &label,
                true,
                selected,
                listen(Some((src.id, after))),
                t,
            ));
        }
    }
    rows
}

fn outputs(w: &Window, on: usize, port: &Endpoint, t: &Theme) -> Vec<El> {
    let mut rows = vec![];
    if port.available {
        let action = PortEdit::NewTrack {
            device: port.device,
            output: port.port.clone(),
        };
        let new = line("new-receiver", "New track", t)
            .child(shape::add(t.text))
            .child(word("New track", t))
            .on_press(move |w: &mut Window, tx: &mut Tx| edit(w, tx, &action));
        rows.push(new);
    }
    let song = w.studio.project();
    let blocked = song.feeding(on);
    for (i, receiver) in song.tracks.iter().enumerate() {
        let selected = port.wires.iter().any(|(at, _)| *at == Some(i));
        if !selected && (blocked[i] || !port.available) {
            continue;
        }
        let key = format!("output-to-{}", receiver.id);
        let label = track(w, i);
        let item = line(&key, &format!("Send to {label}"), t).child(dot(w, i, t));
        let action = PortEdit::Receive {
            track: receiver.id,
            device: port.device,
            output: port.port.clone(),
            on: !selected,
        };
        rows.push(choice(item, label, false, selected, action, t));
    }
    rows
}

fn header(title: &str, page: Page, t: &Theme) -> El {
    let back = (page != Page::All).then(|| {
        button("all-ports", "All connections", t)
            .press_on_return()
            .child(shape::earlier(t.text))
            .on_press(back)
    });
    let done = button(CLOSE, "Close connections", t)
        .press_on_return()
        .child(shape::close(t.text))
        .on_press(close);
    row()
        .w_full()
        .items_center()
        .gap(8.0)
        .children(back)
        .child(
            text(title)
                .font(theme::title())
                .color(t.text)
                .truncate()
                .shrink()
                .a11y_hidden(),
        )
        .child(el().grow(1.0))
        .child(done)
}

pub(super) fn panel(w: &Window, Panel { page, .. }: Panel, height: f32, t: &Theme) -> El {
    let Some((on, _)) = w.shown() else {
        return el();
    };
    let ports = endpoints(w, on);
    let (title, contents) = if page == Page::All {
        (
            format!("Connections on {}", track(w, on)),
            all(w, on, &ports, t),
        )
    } else if let Some(port) = ports.iter().find(|p| p.page == page) {
        let items = if port.input() {
            inputs(w, on, port, t)
        } else {
            outputs(w, on, port, t)
        };
        let mut contents = vec![heading(&port.summary(w), t)];
        contents.extend(items);
        (port.called(), contents)
    } else {
        ("Missing port".into(), vec![])
    };
    let reason = w.studio.connection_problem().map(|why| {
        text(why)
            .role("status")
            .label(why)
            .font(theme::label())
            .color(t.text)
            .truncate()
    });
    let reserve = if reason.is_some() { 24.0 } else { 0.0 };
    let rows = col()
        .key(ROWS)
        .w_full()
        .gap(2.0)
        .max_h((height - super::height(w, height) - 86.0 - reserve).clamp(54.0, 378.0))
        .scroll(ScrollSpec::default())
        .focus_group()
        .children(contents);
    list("port-panel", OPEN, (Side::Top, Align::Start), t)
        .role("dialog")
        .label(&title)
        .modal_tx(true, back)
        .w(440.0)
        .gap(8.0)
        .child(header(&title, page, t))
        .children(reason)
        .child(rows)
}
