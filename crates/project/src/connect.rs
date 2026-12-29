//! A plugin endpoint belongs to a device. The other end of the
//! connection is an ordinary track and survives a change of position.

use crate::{Format, Id, Project, document::Unknown};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

mod edit;
mod file;
mod graph;
pub use edit::PortEdit;
pub(crate) use graph::circular;

/// What was seen at the plugin end of a connection. CLAP gives
/// a lasting number. VST3 gives a position and needs a name too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub number: u32,
    pub name: String,
    pub channels: u8,
    pub auxiliary: bool,
}

impl Port {
    #[must_use]
    pub fn matches(&self, other: &Self, format: Format) -> bool {
        self.number == other.number
            && self.channels == other.channels
            && self.auxiliary == other.auxiliary
            && (format == Format::Clap || self.name == other.name)
    }

    fn valid(&self) -> bool {
        self.number != u32::MAX && (1..=2).contains(&self.channels) && self.name.len() <= 1024
    }

    fn fits(&self, format: Format) -> bool {
        self.valid() && (format == Format::Clap || self.number < 64)
    }
}

/// The list on a device names tracks that it hears. The list on a
/// track names devices that give it one of their additional outputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    pub part: Id,
    pub port: Port,
    /// Only a device listening to a track can choose the tap.
    pub after_volume: bool,
    unknown: Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Known(Connection),
    Kept(Value),
    BrokenList(Value),
}

/// In the order in which they are mixed. Keep damaged entries in
/// place without ever offering them to a processor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connections(Vec<Entry>);

impl Connections {
    pub fn routes(&self) -> impl Iterator<Item = &Connection> {
        self.0.iter().filter_map(|entry| match entry {
            Entry::Known(wire) => Some(wire),
            Entry::Kept(_) | Entry::BrokenList(_) => None,
        })
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub fn has_damage(&self) -> bool {
        self.0.iter().any(|entry| !matches!(entry, Entry::Known(_)))
    }
}

/// A device lists each output only once even when several tracks
/// hear it. The initial load and every new assignment check the
/// endpoints again before using them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Patch {
    pub inputs: Vec<Port>,
    pub outputs: Vec<Port>,
}

impl Patch {
    /// Whether the same worker can go on. Project patches are
    /// in port number order. A CLAP port can have a new title.
    #[must_use]
    pub fn agrees(&self, other: &Self, format: Format) -> bool {
        let same = |a: &[Port], b: &[Port]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.matches(b, format))
        };
        same(&self.inputs, &other.inputs) && same(&self.outputs, &other.outputs)
    }
}

impl Project {
    /// The additional ports that need to be active on each plugin.
    /// A change of source alone leaves this agreement in place.
    #[must_use]
    pub fn patches(&self) -> HashMap<Id, Patch> {
        if !self.has_ports() {
            return HashMap::new();
        }
        let (_, devices) = self.wire_sources();
        let mut all = HashMap::<Id, Patch>::new();
        for track in self.strips() {
            for device in track.devices.iter().filter(|d| d.identity().is_some()) {
                for source in device.inputs.routes() {
                    all.entry(device.id)
                        .or_default()
                        .inputs
                        .push(source.port.clone());
                }
            }
            for source in track.inputs.routes().filter(|r| devices.contains(&r.part)) {
                let ports = &mut all.entry(source.part).or_default().outputs;
                if !ports.iter().any(|p| p.number == source.port.number) {
                    ports.push(source.port.clone());
                }
            }
        }
        for patch in all.values_mut() {
            patch.inputs.sort_by_key(|p| p.number);
            patch.outputs.sort_by_key(|p| p.number);
        }
        all
    }

    fn wire_sources(&self) -> (HashSet<Id>, HashSet<Id>) {
        let tracks = self.tracks.iter().map(|t| t.id).collect();
        let devices = self
            .tracks
            .iter()
            .flat_map(|t| &t.devices)
            .filter(|d| d.identity().is_some())
            .map(|d| d.id)
            .collect();
        (tracks, devices)
    }

    pub(crate) fn has_ports(&self) -> bool {
        self.strips()
            .any(|t| !t.inputs.is_empty() || t.devices.iter().any(|d| !d.inputs.is_empty()))
    }
}
