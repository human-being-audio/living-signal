//! A macro pushes a knob without taking its place.
//! Resolve the names once, before the first sample.

mod edit;
mod plan;
mod program;

pub use edit::MacroEdit;
pub use plan::{Binding, Plan};
pub use program::{FIRST, Program};

use crate::{Address, Device, Id, Project, Within, document::Unknown};
use serde::{Deserialize, Serialize};

pub const MACROS: usize = 8;
pub const ROUTES: usize = 16;
pub const SOURCES: usize = 16;
pub const PAIRS: usize = 256;
pub const MAX_PUSH: f64 = 1_000_000.0;

/// A source on a rack with its own identity and resting value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    pub id: Id,
    pub name: String,
    pub value: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<Push>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

/// Add an amount at each end of the source's travel, in target units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Push {
    pub id: Id,
    pub part: Id,
    pub what: String,
    pub low: f64,
    pub high: f64,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Macro {
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            id: Id::new(),
            name: name.into(),
            value: 0.0,
            routes: vec![],
            unknown: Unknown::new(),
        }
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        std::iter::once(self.id).chain(self.routes.iter().map(|push| push.id))
    }

    pub(crate) fn ids_mut(&mut self) -> impl Iterator<Item = &mut Id> {
        std::iter::once(&mut self.id).chain(self.routes.iter_mut().map(|push| &mut push.id))
    }
}

impl Push {
    #[must_use]
    pub fn new(part: Id, what: &str, low: f64, high: f64) -> Self {
        Self {
            id: Id::new(),
            part,
            what: what.into(),
            low,
            high,
            unknown: Unknown::new(),
        }
    }

    #[must_use]
    pub fn address(&self) -> Address {
        Address::new(self.part, self.what.as_str())
    }
}

impl Device {
    /// The macro knobs in saved order.
    #[must_use]
    pub fn macros(&self) -> &[Macro] {
        self.rack.as_ref().map_or(&[], |rack| &rack.macros)
    }

    pub(crate) fn into_destinations(self) -> impl Iterator<Item = Id> {
        let macros = self.rack.into_iter().flat_map(|r| r.macros).map(|m| m.id);
        std::iter::once(self.id).chain(macros)
    }

    /// All the places on this device that could own a lane.
    pub(crate) fn destinations(&self) -> impl Iterator<Item = Id> + '_ {
        std::iter::once(self.id).chain(self.macros().iter().map(|m| m.id))
    }
}

impl Project {
    pub(crate) fn has_macros(&self) -> bool {
        self.strips()
            .flat_map(|s| &s.devices)
            .any(|d| !d.macros().is_empty())
    }

    #[must_use]
    pub fn macro_knob(&self, id: Id) -> Option<&Macro> {
        let (track, Within::Macro(slot, index)) = self.part_at(id)? else {
            return None;
        };
        self.strip(track)?.devices.get(slot)?.macros().get(index)
    }
}
