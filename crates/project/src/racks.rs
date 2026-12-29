//! One flat list in the song, one checked view of its chains for
//! editing, playback and export. A range always includes the children.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::{Device, Id, Project, Track, document::Unknown};

pub const INSTRUMENT: &str = "instrument rack";
pub const EFFECT: &str = "effect rack";
pub const NOTES: &str = "note rack";

pub const CHAINS: usize = 16;
const DEPTH: usize = 8;
const VOICES: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rack {
    pub layers: Vec<Layer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<crate::Macro>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: Id,
    pub name: String,
    pub keys: [u8; 2],
    pub velocity: [u16; 2],
    pub selector: [u8; 2],
    pub transpose: i8,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Rack {
    fn wired_like(&self, other: &Self) -> bool {
        let Self {
            layers,
            macros,
            unknown,
        } = self;
        unknown == &other.unknown
            && macros.len() == other.macros.len()
            && macros
                .iter()
                .zip(&other.macros)
                .all(|(a, b)| a.id == b.id && a.routes == b.routes && a.unknown == b.unknown)
            && layers.len() == other.layers.len()
            && layers.iter().zip(&other.layers).all(|(a, b)| {
                a.id == b.id
                    && a.keys == b.keys
                    && a.velocity == b.velocity
                    && a.selector == b.selector
                    && a.transpose == b.transpose
                    && a.unknown == b.unknown
            })
    }
}

impl Layer {
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            id: Id::new(),
            name: name.into(),
            keys: [0, 127],
            velocity: [0, u16::MAX],
            selector: [0, 127],
            transpose: 0,
            unknown: Unknown::new(),
        }
    }

    fn check(&self, kind: &str) -> Result<(), &'static str> {
        if self.name.trim().is_empty() || self.name.chars().any(char::is_control) {
            return Err("a chain needs a name on one line");
        }
        let inside = |[low, high]: [u8; 2]| low <= high && high <= 127;
        if !inside(self.keys) || !inside(self.selector) || self.velocity[0] > self.velocity[1] {
            return Err("the range of a chain is outside its limits");
        }
        if self.transpose == i8::MIN || (kind != NOTES && self.transpose != 0) {
            return Err("only a note chain can transpose up to 127 semitones");
        }
        if kind == EFFECT && (self.keys != [0, 127] || self.velocity != [0, u16::MAX]) {
            return Err("an effect chain takes sound and has no key or velocity");
        }
        Ok(())
    }
}

impl Device {
    pub(crate) fn same_split(&self, other: &Self) -> bool {
        match (&self.rack, &other.rack) {
            (Some(a), Some(b)) => a.wired_like(b),
            (None, None) => true,
            _ => false,
        }
    }

    #[must_use]
    pub fn rack(kind: &str, layers: Vec<Layer>) -> Self {
        let mut device = Self::new(kind, crate::Settings::new());
        device.rack = Some(Box::new(Rack {
            layers,
            ..Rack::default()
        }));
        device
    }

    #[must_use]
    pub fn inside(mut self, layer: &Layer) -> Self {
        self.layer = Some(layer.id);
        self
    }

    #[must_use]
    pub fn is_rack(&self) -> bool {
        matches!(self.kind.as_str(), INSTRUMENT | EFFECT | NOTES)
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        let children = self.rack.iter().flat_map(|rack| rack.ids());
        std::iter::once(self.id).chain(children)
    }

    pub(crate) fn ids_mut(&mut self) -> impl Iterator<Item = &mut Id> {
        let children = self.rack.iter_mut().flat_map(|rack| {
            let layers = rack.layers.iter_mut().map(|layer| &mut layer.id);
            layers.chain(rack.macros.iter_mut().flat_map(crate::Macro::ids_mut))
        });
        std::iter::once(&mut self.id).chain(children)
    }
}

impl Rack {
    fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        self.layers
            .iter()
            .map(|layer| layer.id)
            .chain(self.macros.iter().flat_map(crate::Macro::ids))
    }
}

/// The place of each device in its track. A step over a rack
/// skips its whole family, however deep it goes.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// One entry per device, in the same order.
    pub devices: Vec<Section>,
    /// Where sound joins, after any note devices and instrument.
    pub after_instrument: usize,
    /// How many strikes a single key can send to one instrument.
    pub paths: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Section {
    pub after: usize,
    pub chains: Vec<Range<usize>>,
    /// A note rack takes notes too, but still needs an instrument.
    pub instrument: bool,
}

impl Layout {
    /// Direct children, in the order in which they are heard.
    pub fn children(&self, mut range: Range<usize>) -> impl Iterator<Item = usize> + '_ {
        std::iter::from_fn(move || {
            if range.is_empty() {
                return None;
            }
            let at = range.start;
            range.start = self.devices.get(at)?.after;
            Some(at)
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Takes {
    Either,
    Notes,
    Instrument,
    Audio,
}

struct Reader<'a> {
    devices: &'a [Device],
    at: usize,
    here: usize,
    voices: usize,
    layout: Layout,
}

impl Track {
    /// # Errors
    /// A device outside its parent, a misplaced instrument or an
    /// unbounded split cannot be played.
    pub fn layout(&self, master: bool) -> Result<Layout, (usize, &'static str)> {
        let mut reader = Reader {
            devices: &self.devices,
            at: 0,
            here: 0,
            voices: 0,
            layout: Layout::default(),
        };
        let takes = if master { Takes::Audio } else { Takes::Either };
        reader
            .chain(None, takes, 0, 1)
            .map_err(|reason| (reader.here, reason))?;
        if reader.at != self.devices.len() {
            return Err((reader.at, "a device is outside its rack chain"));
        }
        Ok(reader.layout)
    }
}

impl Reader<'_> {
    fn chain(
        &mut self,
        layer: Option<Id>,
        mut takes: Takes,
        depth: usize,
        mut paths: usize,
    ) -> Result<usize, &'static str> {
        while let Some(device) = self.devices.get(self.at).filter(|d| d.layer == layer) {
            let at = self.at;
            self.here = at;
            let notes = device.kind == NOTES;
            let instrument = !notes
                && (device.is_instrument()
                    || (matches!(takes, Takes::Either | Takes::Instrument)
                        && !device.known_role()));
            if takes == Takes::Notes && !notes {
                return Err("a note chain can only contain note racks");
            }
            if takes == Takes::Audio && (notes || instrument) {
                return Err("an instrument comes first");
            }
            if takes == Takes::Instrument && !(instrument || notes) {
                return Err("a chain needs an instrument before its effects");
            }
            self.at += 1;
            self.layout.devices.push(Section::default());
            if device.rack.is_some() != device.is_rack() {
                return Err("a rack and its chains must stay together");
            }
            if let Some(rack) = device.rack.as_deref() {
                paths = self.rack(rack, at, depth, paths)?;
            } else if instrument {
                self.layout.paths = self.layout.paths.max(paths);
                self.voices += 1;
                if self.voices > VOICES {
                    return Err("a track can have at most 32 instruments");
                }
            }
            let section = &mut self.layout.devices[at];
            section.instrument = instrument;
            section.after = self.at;
            if notes {
                if takes != Takes::Notes {
                    takes = Takes::Instrument;
                }
            } else {
                if depth == 0 && instrument {
                    self.layout.after_instrument = self.at;
                }
                takes = Takes::Audio;
            }
        }
        if takes == Takes::Instrument {
            return Err("a chain needs an instrument");
        }
        Ok(paths)
    }

    fn rack(
        &mut self,
        rack: &Rack,
        at: usize,
        depth: usize,
        paths: usize,
    ) -> Result<usize, &'static str> {
        let device = &self.devices[at];
        if depth >= DEPTH {
            return Err("racks can be at most eight deep");
        }
        if device.sound != 1 || !(1..=CHAINS).contains(&rack.layers.len()) {
            return Err("a version 1 rack needs one to 16 chains");
        }
        let takes = match device.kind.as_str() {
            NOTES => Takes::Notes,
            INSTRUMENT => Takes::Instrument,
            _ => Takes::Audio,
        };
        let mut total = 0;
        for layer in &rack.layers {
            self.here = at;
            layer.check(&device.kind)?;
            let start = self.at;
            let count = self.chain(Some(layer.id), takes, depth + 1, paths)?;
            self.layout.devices[at].chains.push(start..self.at);
            if takes == Takes::Notes {
                total += count;
                if total > CHAINS {
                    return Err("one key can take at most 16 paths through note racks");
                }
            }
        }
        Ok(if takes == Takes::Notes { total } else { paths })
    }
}

impl Project {
    pub(crate) fn has_racks(&self) -> bool {
        self.strips().any(|track| {
            track
                .devices
                .iter()
                .any(|d| d.rack.is_some() || d.layer.is_some() || d.is_rack())
        })
    }

    // Repairing a parent id would leave its children under another
    // chain. Keep the usual repair for unrelated duplicate ids.
    pub(crate) fn check_layer_ids(&mut self) -> Result<(), &'static str> {
        let mut layers: std::collections::HashSet<_> = self
            .strips()
            .flat_map(|track| &track.devices)
            .filter_map(|d| d.rack.as_deref())
            .flat_map(Rack::ids)
            .collect();
        if layers.is_empty() {
            return Ok(());
        }
        let count = layers.len();
        layers.remove(&Id::MASTER);
        layers.remove(&Id::NOBODY);
        if layers.len() != count
            || self.ids_mut().filter(|id| layers.contains(*id)).count() != count
        {
            return Err("a chain, macro or mapping needs an id of its own");
        }
        Ok(())
    }

    pub(crate) fn check_racks(&self) -> Result<(), &'static str> {
        if self.has_macros() {
            self.macro_plan()?;
        }
        for (at, track) in self.strips().enumerate() {
            if track
                .devices
                .iter()
                .any(|d| d.rack.is_some() || d.layer.is_some() || d.is_rack())
            {
                track
                    .layout(at == self.tracks.len())
                    .map_err(|(_, reason)| reason)?;
            }
        }
        Ok(())
    }
}

/// Copy a whole family. A source can point both forwards to children
/// and back to its own selector, so fix references in a second pass.
pub(crate) fn remap(devices: &mut [Device], fresh: impl Fn(Id) -> bool) {
    let mut moved = std::collections::HashMap::new();
    let mut replace = |id: &mut Id| {
        let new = Id::new();
        moved.insert(*id, new);
        *id = new;
    };
    for d in &mut *devices {
        if fresh(d.id) {
            replace(&mut d.id);
            d.unplug();
        }
        if let Some(rack) = &mut d.rack {
            for layer in &mut rack.layers {
                replace(&mut layer.id);
            }
            for knob in &mut rack.macros {
                if fresh(knob.id) {
                    replace(&mut knob.id);
                }
                for route in &mut knob.routes {
                    route.id = Id::new();
                }
            }
        }
    }
    for d in devices {
        d.layer = d.layer.and_then(|id| moved.get(&id).copied());
        if let Some(rack) = &mut d.rack {
            for route in rack.macros.iter_mut().flat_map(|m| &mut m.routes) {
                if let Some(new) = moved.get(&route.part) {
                    route.part = *new;
                }
            }
        }
    }
}
