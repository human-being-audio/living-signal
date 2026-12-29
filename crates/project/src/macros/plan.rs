//! Resolve by identity once. Only small indices enter the program
//! on a particular device. Sort by source order, never by random id.

use std::collections::{HashMap, HashSet};

use super::{
    MACROS, MAX_PUSH, Macro, PAIRS, Push, ROUTES, SOURCES,
    program::{Cell, Program, Term},
};
use crate::{Device, Id, Parameter, Project, Track, Within, parameter::AMOUNT};

/// A source may fan out, but each destination must see its lane just once.
#[derive(Debug, Default)]
pub struct Plan {
    pub devices: Vec<Binding>,
    /// Ids of saved mappings that could not be heard in this version.
    pub missing: Vec<Id>,
}

#[derive(Debug)]
pub struct Binding {
    pub track: usize,
    pub slot: usize,
    /// A macro's setting on this device is FIRST + its position here.
    pub sources: Vec<Id>,
    pub program: Program,
}

type Key = (Id, u32);

struct Edge<'a> {
    source: &'a Macro,
    push: &'a Push,
}

#[derive(Default)]
struct Routes<'a> {
    incoming: HashMap<Key, Vec<Edge<'a>>>,
    order: HashMap<Id, usize>,
    missing: Vec<Id>,
}

impl<'a> Routes<'a> {
    fn add(
        &mut self,
        source: &'a Macro,
        mut destination: impl FnMut(&Push) -> Result<Option<Parameter>, &'static str>,
    ) -> Result<(), &'static str> {
        if source.name.trim().is_empty() || source.name.chars().any(char::is_control) {
            return Err("a macro needs a name on one line");
        }
        if !(0.0..=1.0).contains(&source.value) {
            return Err("a macro goes from 0 to 100 percent");
        }
        if source.routes.len() > ROUTES {
            return Err("map one macro to at most 16 controls");
        }
        if self.order.insert(source.id, self.order.len()).is_some() {
            return Err("a macro needs an id of its own");
        }
        let mut mapped = HashSet::new();
        for push in &source.routes {
            if !mapped.insert((push.part, push.what.as_str())) {
                return Err("a macro can reach a knob directly only once");
            }
            if ![push.low, push.high].iter().all(|v| v.abs() <= MAX_PUSH) {
                return Err("a push must be between −1,000,000 and 1,000,000");
            }
            if push.part == Id::NOBODY || push.what.trim().is_empty() {
                return Err("a mapping needs a destination");
            }
            let Some(knob) = destination(push)? else {
                self.missing.push(push.id);
                continue;
            };
            let inputs = self.incoming.entry((push.part, knob.id)).or_default();
            if inputs.len() == SOURCES {
                return Err("at most 16 macros can push a control");
            }
            inputs.push(Edge { source, push });
        }
        Ok(())
    }

    fn sources(&self, device: &Device) -> Result<Vec<&Macro>, &'static str> {
        let mut todo: Vec<_> = device
            .parameters()
            .iter()
            .map(|p| (device.id, p.id))
            .collect();
        let mut sources = vec![];
        let mut seen = HashSet::new();
        while let Some(key) = todo.pop() {
            if let Some(edges) = self.incoming.get(&key) {
                for edge in edges {
                    let id = edge.source.id;
                    if seen.insert(id) {
                        if seen.len() > SOURCES {
                            return Err("at most 16 macros can reach one device");
                        }
                        sources.push(edge.source);
                        todo.push((id, AMOUNT.id));
                    }
                }
            }
        }
        sources.sort_unstable_by_key(|m| self.order[&m.id]);
        Ok(sources)
    }

    fn binding(
        &self,
        track: usize,
        slot: usize,
        d: &Device,
    ) -> Result<Option<Binding>, &'static str> {
        let sources = self.sources(d)?;
        if sources.is_empty() {
            return Ok(None);
        }
        let positions: HashMap<_, _> = sources.iter().enumerate().map(|(n, m)| (m.id, n)).collect();
        let terms = |part, knob: Parameter| {
            let edges = self.incoming.get(&(part, knob.id));
            edges
                .into_iter()
                .flatten()
                .map(|edge| Term {
                    at: positions[&edge.source.id],
                    low: edge.push.low,
                    high: edge.push.high,
                })
                .collect()
        };
        let inputs = sources
            .iter()
            .map(|m| Cell::new(AMOUNT, m.value, terms(m.id, AMOUNT)))
            .collect();
        let outputs = d
            .parameters()
            .iter()
            .map(|&p| Cell::new(p, p.base(&d.settings), terms(d.id, p)))
            .collect();
        Ok(Some(Binding {
            track,
            slot,
            sources: sources.iter().map(|m| m.id).collect(),
            program: Program { inputs, outputs },
        }))
    }
}

fn parameter(strip: &Track, part: Within, key: &str) -> Option<Parameter> {
    match part {
        Within::Device(at) => strip.devices.get(at)?.parameter(key),
        Within::Macro(..) if key == AMOUNT.key => Some(AMOUNT),
        _ => None,
    }
}

impl Project {
    pub(super) fn destination(&self, push: &Push) -> Option<Parameter> {
        let (track, part) = self.part_at(push.part)?;
        parameter(self.strip(track)?, part, &push.what)
    }

    fn routes(&self) -> Result<Routes<'_>, &'static str> {
        let places = self.parts_at();
        let mut routes = Routes::default();
        for (on, strip) in self.strips().enumerate() {
            if !strip.devices.iter().any(|d| !d.macros().is_empty()) {
                continue;
            }
            let layout = strip
                .layout(on == self.tracks.len())
                .map_err(|(_, why)| why)?;
            for (at, d) in strip.devices.iter().enumerate() {
                if d.macros().len() > MACROS {
                    return Err("a rack has room for eight macros");
                }
                let family = at..layout.devices[at].after;
                let destination = |push: &Push| {
                    let Some(&(track, part)) = places.get(&push.part) else {
                        return Ok(None);
                    };
                    let inside = match part {
                        Within::Device(slot) => family.contains(&slot),
                        Within::Macro(slot, _) => slot != at && family.contains(&slot),
                        _ => false,
                    };
                    if track != on || !inside {
                        return Err(
                            "a macro can only push its selector and knobs inside its chains",
                        );
                    }
                    Ok(parameter(strip, part, &push.what))
                };
                for source in d.macros() {
                    routes.add(source, destination)?;
                }
            }
        }
        Ok(routes)
    }

    /// Resolve direct and indirect mappings and bound their expansion.
    ///
    /// # Errors
    /// A bad destination or an overfull device, chain or graph.
    pub fn macro_plan(&self) -> Result<Plan, &'static str> {
        if !self.has_macros() {
            return Ok(Plan::default());
        }
        let routes = self.routes()?;
        let mut devices = vec![];
        let mut pairs = 0;
        for (on, strip) in self.strips().enumerate() {
            for (slot, d) in strip.devices.iter().enumerate() {
                if let Some(binding) = routes.binding(on, slot, d)? {
                    pairs += binding.sources.len();
                    if pairs > PAIRS {
                        return Err("the song can send at most 256 macro signals to devices");
                    }
                    devices.push(binding);
                }
            }
        }
        Ok(Plan {
            devices,
            missing: routes.missing,
        })
    }
}

impl Project {
    /// For a control panel, give the second reading of each pushed
    /// knob. A hand or lane can supply its own value before the push.
    #[must_use]
    pub fn heard_controls(
        &self,
        held: impl Fn(Id, Parameter) -> Option<f64>,
    ) -> HashMap<(Id, u32), f64> {
        let mut shown = HashMap::new();
        if !self.has_macros() {
            return shown;
        }
        let Ok(routes) = self.routes() else {
            return shown;
        };
        let mut sources = HashMap::<Id, f64>::new();
        let mut hear = |id: Id, knob: Parameter, base: f64| {
            let mut value = held(id, knob).unwrap_or(base);
            let key = (id, knob.id);
            if let Some(edges) = routes.incoming.get(&key) {
                for edge in edges {
                    let term = Term {
                        at: 0,
                        low: edge.push.low,
                        high: edge.push.high,
                    };
                    value += term.by(sources.get(&edge.source.id).copied().unwrap_or_default());
                }
                shown.insert(key, knob.limited(value));
            }
            if knob.key == AMOUNT.key {
                sources.insert(id, knob.limited(value));
            }
        };
        for d in self.strips().flat_map(|s| &s.devices) {
            for m in d.macros() {
                hear(m.id, AMOUNT, m.value);
            }
            for &knob in d.parameters() {
                if routes.incoming.contains_key(&(d.id, knob.id)) {
                    hear(d.id, knob, knob.base(&d.settings));
                }
            }
        }
        shown
    }
}
