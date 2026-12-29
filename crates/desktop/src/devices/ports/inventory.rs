//! Match lasting device ids and numbered connections before
//! making any choice. The position on the screen can change.
use crate::Window;
use project::{Connection, Id, Port, Project, Within};
use std::collections::HashMap;
use studio::{AudioPort, Condition};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    All,
    Input(Id, u32),
    Output(Id, u32),
}

impl Page {
    pub(super) fn key(self) -> String {
        match self {
            Self::All => "all-connections".into(),
            Self::Input(id, n) => format!("input-{id}-{n}"),
            Self::Output(id, n) => format!("output-{id}-{n}"),
        }
    }
}

pub(super) struct Endpoint {
    pub(super) page: Page,
    pub(super) device: Id,
    pub(super) port: Port,
    pub(super) name: String,
    pub(super) plugin: String,
    /// None for an input that used to hear a track that is gone.
    pub(super) wires: Vec<(Option<usize>, bool)>,
    pub(super) status: &'static str,
    pub(super) available: bool,
}

impl Endpoint {
    pub(super) fn input(&self) -> bool {
        matches!(self.page, Page::Input(..))
    }

    pub(super) fn called(&self) -> String {
        let side = if self.input() { "input" } else { "output" };
        format!("{}, {} {side}", self.plugin, self.name)
    }

    pub(super) fn summary(&self, w: &Window) -> String {
        let where_to = match self.wires.as_slice() {
            [] if self.input() => "Nothing".into(),
            [] => "No tracks".into(),
            [(Some(i), after)] if self.input() => format!("{} {}", track(w, *i), tap(*after)),
            [(Some(i), _)] => track(w, *i).to_owned(),
            [(None, _)] => "Missing track".into(),
            many => format!("{} tracks", many.len()),
        };
        let channels = if self.port.channels == 1 {
            "Mono"
        } else {
            "Stereo"
        };
        if self.status.is_empty() {
            format!("{channels} · {where_to}")
        } else {
            format!("{} · {channels} · {where_to}", self.status)
        }
    }
}

pub(super) fn track(w: &Window, i: usize) -> &str {
    w.labels.tracks.get(i).map_or("Mix", String::as_str)
}

pub(super) fn tap(after: bool) -> &'static str {
    if after {
        "after volume"
    } else {
        "before volume"
    }
}

pub(super) fn plugin(w: &Window, on: usize, at: usize) -> String {
    let name = w
        .studio
        .names()
        .get(on)
        .and_then(|all| all.get(at))
        .map_or("Plugin", |(name, _)| name.as_str());
    format!("{name} {}", at + 1)
}

fn observed(bus: &AudioPort) -> Port {
    Port {
        number: bus.number,
        name: bus.name.clone(),
        channels: bus.channels,
        auxiliary: bus.auxiliary,
    }
}

fn source(song: &Project, id: Id) -> Option<usize> {
    match song.part_at(id)? {
        (i, Within::Itself) if i < song.tracks.len() => Some(i),
        _ => None,
    }
}

type Route<'a> = (Option<usize>, &'a Connection);

struct Panel {
    device: Id,
    plugin: String,
    missing: bool,
    starting: bool,
}

// A saved port with a changed guard remains here under its old
// title. Disconnect it to get the replacement with that number.
impl Panel {
    fn side(&self, input: bool, offered: &[AudioPort], saved: &[Route<'_>]) -> Vec<Endpoint> {
        let mut ports: Vec<_> = offered.iter().map(observed).collect();
        for &(_, wire) in saved {
            if let Some(port) = ports.iter_mut().find(|p| p.number == wire.port.number) {
                if !offered
                    .iter()
                    .any(|p| p.number == port.number && p.connected)
                {
                    port.clone_from(&wire.port);
                }
            } else {
                ports.push(wire.port.clone());
            }
        }
        let mut names: Vec<_> = ports.iter().map(|p| p.name.trim().to_owned()).collect();
        if names.iter().any(String::is_empty)
            || names
                .iter()
                .enumerate()
                .any(|(i, name)| names[..i].contains(name))
        {
            for (name, port) in names.iter_mut().zip(&ports) {
                if name.is_empty() {
                    *name = format!("Port {}", port.number);
                } else {
                    *name = format!("{name} ({})", port.number);
                }
            }
        }
        ports
            .into_iter()
            .zip(names)
            .map(|(port, name)| {
                let number = port.number;
                let bus = offered.iter().find(|p| p.number == number);
                let page = if input {
                    Page::Input(self.device, number)
                } else {
                    Page::Output(self.device, number)
                };
                let wires: Vec<_> = saved
                    .iter()
                    .filter(|(_, w)| w.port.number == number)
                    .map(|(i, w)| (*i, w.after_volume))
                    .collect();
                let available = bus.is_some_and(|b| b.connected || wires.is_empty());
                let status = if self.starting {
                    "Starting"
                } else if !available || self.missing && !wires.is_empty() {
                    "Missing"
                } else if bus.is_some_and(|b| b.stays_on) {
                    "Always on"
                } else {
                    ""
                };
                Endpoint {
                    page,
                    device: self.device,
                    port,
                    plugin: self.plugin.clone(),
                    name,
                    wires,
                    status,
                    available,
                }
            })
            .collect()
    }
}

pub(super) fn endpoints(w: &Window, on: usize) -> Vec<Endpoint> {
    let studio = &w.studio;
    let song = studio.project();
    let Some(owner) = song.strip(on) else {
        return vec![];
    };
    let mut given = HashMap::<Id, Vec<Route<'_>>>::new();
    for (i, track) in song.tracks.iter().enumerate() {
        for wire in track.inputs.routes() {
            given.entry(wire.part).or_default().push((Some(i), wire));
        }
    }
    let mut list = vec![];
    for (at, device) in owner
        .devices
        .iter()
        .enumerate()
        .filter(|(_, d)| d.is_plugin())
    {
        let seen = studio.audio_ports(on, at).unwrap_or_default();
        let panel = Panel {
            device: device.id,
            plugin: plugin(w, on, at),
            missing: studio.missing().contains(&(on, at)),
            starting: studio.condition(on, at) == Some(Condition::Starting),
        };
        let keys = device
            .inputs
            .routes()
            .map(|wire| (source(song, wire.part), wire));
        list.extend(panel.side(true, seen.inputs(), &keys.collect::<Vec<_>>()));
        if on < song.tracks.len() {
            list.extend(panel.side(
                false,
                seen.outputs(),
                given.get(&device.id).map_or(&[], Vec::as_slice),
            ));
        }
    }
    list
}
