//! A setting with no lane is a direct edit. Keep it apart from what a
//! performance can turn. A new engine still has to say what it knows,
//! even where the value is the default and a device plays on from a lane.

use std::collections::{HashMap, HashSet};

use engine::{Payload, Schedule};
use project::{
    Project, What,
    parameter::{AMOUNT, MUTED, PAN, VOLUME},
};
use timing::{NodeId, Occurrence, OutOfRange, RenderFrame};

use crate::{
    Rig,
    strip::{EDIT, OPEN, SENDS},
    wiring::Wiring,
};

type Key = (u64, u32);

/// The resting values of the mix and devices without automation, by part
/// and setting. Never hand a plugin an edit meant for one of these.
#[derive(Clone, Debug)]
pub struct Bases(HashMap<Key, f64>);

enum Place {
    Macro,
    Device(usize),
    Strip(u32),
}

fn each(project: &Project, mut see: impl FnMut(usize, Place, Key, f64)) {
    let on = project.controls.iter().filter_map(|control| {
        let address = &control.turns;
        let What::Name(name) = &address.what else {
            return None;
        };
        Some((address.part, name.as_str()))
    });
    let lanes: HashSet<_> = on.collect();
    let paths = project.open_paths();
    let mut shared = paths[project.tracks.len() + 1..].iter();
    for (track, strip) in project.strips().enumerate() {
        let mix = strip.mix;
        let id = strip.id.get();
        see(
            track,
            Place::Strip(OPEN),
            (id, OPEN),
            f64::from(paths[track]),
        );
        for (knob, value) in [
            (VOLUME, f64::from(mix.volume)),
            (PAN, f64::from(mix.pan)),
            (MUTED, f64::from(mix.muted)),
        ] {
            if !lanes.contains(&(strip.id, knob.key)) {
                see(track, Place::Strip(knob.id), (id, knob.id), value);
            }
        }
        // The key stays with the send while its port is local to this rig.
        for ((slot, send), &open) in (0..).zip(&strip.sends).zip(shared.by_ref()) {
            let key = send.id.get();
            see(
                track,
                Place::Strip(OPEN + 1 + slot),
                (key, OPEN),
                f64::from(open),
            );
            if !lanes.contains(&(send.id, VOLUME.key)) {
                see(
                    track,
                    Place::Strip(SENDS + slot),
                    (key, VOLUME.id),
                    f64::from(send.volume),
                );
            }
        }
        for (slot, device) in strip.devices.iter().enumerate() {
            for knob in device.macros() {
                if !lanes.contains(&(knob.id, AMOUNT.key)) {
                    see(track, Place::Macro, (knob.id.get(), AMOUNT.id), knob.value);
                }
            }
            for knob in device.parameters() {
                if !lanes.contains(&(device.id, knob.key)) {
                    let key = (device.id.get(), knob.id);
                    see(track, Place::Device(slot), key, knob.base(&device.settings));
                }
            }
        }
    }
}

impl Bases {
    #[must_use]
    pub fn of(project: &Project) -> Self {
        let mut values = HashMap::new();
        each(project, |_, _, key, value| {
            values.insert(key, value);
        });
        Self(values)
    }
}

#[derive(Clone, Debug)]
struct Rest {
    node: NodeId,
    key: Key,
    setting: u32,
    value: f64,
    initial: bool,
}

impl Rest {
    fn payload(&self) -> Payload {
        Payload::Set {
            setting: self.setting,
            value: self.value,
        }
    }
}

/// Every setting that is free to turn in this rig. Another version
/// of the song can have lanes for some of these.
#[derive(Clone, Debug, Default)]
pub(crate) struct Free {
    knobs: Vec<Rest>,
    started: bool,
}

impl Free {
    pub(crate) fn new(project: &Project, wiring: &Wiring<'_>) -> Self {
        let mut knobs = vec![];
        each(project, |track, place, key, value| {
            let (node, setting, initial) = match place {
                // These have several destinations. Wire them in macros::bind.
                Place::Macro => return,
                Place::Device(slot) => (wiring.device(track, slot), key.1, true),
                // A fresh strip is already set. It needs an event only
                // if the fader moves while this rig is waiting.
                Place::Strip(setting) => (NodeId::new(wiring.stem(track)), setting | EDIT, false),
            };
            knobs.push(Rest {
                node,
                key,
                setting,
                value,
                initial,
            });
        });
        Self {
            knobs,
            started: false,
        }
    }

    pub(crate) fn add_macro(&mut self, id: u64, node: NodeId, setting: u32, value: f64) {
        self.knobs.push(Rest {
            node,
            key: (id, AMOUNT.id),
            setting,
            value,
            initial: true,
        });
    }

    /// Give the device its initial settings on the very first frame,
    /// before the first note. The engine adds its input latency.
    pub(crate) fn start(
        &mut self,
        engine: &impl Schedule,
        told: &mut Vec<(NodeId, Occurrence, Payload, bool)>,
    ) -> Result<(), OutOfRange> {
        if !self.started && !self.knobs.is_empty() {
            let first = engine.next();
            let nodes = &engine.plan().plan().nodes;
            for one in self.knobs.iter().filter(|one| one.initial) {
                let behind = nodes.get(one.node.index()).ok_or(OutOfRange)?.input_latency;
                let at = first.occurrence(behind)?;
                told.push((one.node, at, one.payload(), false));
            }
            self.started = true;
        }
        Ok(())
    }

    fn update(&mut self, bases: &Bases, mut send: impl FnMut(&Rest)) {
        for one in &mut self.knobs {
            let new = bases.0.get(&one.key).copied();
            // A route that has gone must stay shut, even with a
            // previously scheduled turn already on its way.
            if let Some(new) = new.or_else(|| (one.key.1 == OPEN).then_some(0.0))
                && one.value.to_bits() != new.to_bits()
            {
                one.value = new;
                one.initial = true;
                if self.started {
                    send(one);
                }
            }
        }
    }

    /// A later edit wins while the player's hands are full.
    pub(crate) fn turn(
        &mut self,
        bases: &Bases,
        next: RenderFrame,
        owed: &mut Vec<(NodeId, RenderFrame, Payload)>,
    ) {
        self.update(bases, |one| {
            owed.retain(|&(node, _, what)| {
                node != one.node
                    || !matches!(what, Payload::Set { setting, .. } if setting == one.setting)
            });
            owed.push((one.node, next, one.payload()));
        });
    }
}

impl Rig {
    /// Update a rig that is still waiting to be heard.
    pub fn set_bases(&mut self, bases: &Bases) {
        self.free.update(bases, |_| {});
    }
}
