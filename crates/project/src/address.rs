//! What can be turned, and where in the song that is.

use std::collections::HashMap;

use serde_json::Value;

use crate::{Device, Id, Mix, Project, What};

/// Something that can be turned: a part of the song, and what about it. It stays true
/// whatever is moved, added or deleted around that part.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Address {
    /// A device, a macro, a track, the master or a send.
    pub part: Id,
    pub what: What,
}

impl Address {
    #[must_use]
    pub fn new(part: Id, what: impl Into<What>) -> Self {
        let what = what.into();
        Self { part, what }
    }
}

/// One that names nothing.
impl Default for Address {
    fn default() -> Self {
        Self::new(Id::NOBODY, What::default())
    }
}

/// Which part of a track is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Within {
    Itself,
    Device(usize),
    /// The rack and the position of the macro in that rack.
    Macro(usize, usize),
    Send(usize),
}

impl Within {
    #[must_use]
    pub fn amount(self, what: &What) -> Option<crate::Parameter> {
        let knob = crate::parameter::AMOUNT;
        (matches!(self, Self::Macro(..)) && matches!(what, What::Name(key) if key == knob.key))
            .then_some(knob)
    }

    /// A send has one fader. The master has the same three controls as a track.
    #[must_use]
    pub fn fader(self, what: &What) -> Option<crate::Parameter> {
        use crate::parameter::{MUTED, PAN, SEND, VOLUME};

        let What::Name(key) = what else { return None };
        match (self, key.as_str()) {
            (Self::Itself, What::VOLUME) => Some(VOLUME),
            (Self::Itself, What::PAN) => Some(PAN),
            (Self::Itself, What::MUTED) => Some(MUTED),
            (Self::Send(_), What::VOLUME) => Some(SEND),
            _ => None,
        }
    }
}

impl Project {
    /// The track that an address is about, and what of it. The master counts after the
    /// last track.
    #[must_use]
    pub fn part_at(&self, part: Id) -> Option<(usize, Within)> {
        self.strips().enumerate().find_map(|(track, strip)| {
            let device = || strip.devices.iter().position(|device| device.id == part);
            let knob = || {
                strip.devices.iter().enumerate().find_map(|(slot, d)| {
                    let index = d.macros().iter().position(|m| m.id == part)?;
                    Some(Within::Macro(slot, index))
                })
            };
            let send = || strip.sends.iter().position(|send| send.id == part);
            let itself = (strip.id == part).then_some(Within::Itself);
            let within = itself.or_else(|| device().map(Within::Device));
            Some((
                track,
                within.or_else(|| send().map(Within::Send)).or_else(knob)?,
            ))
        })
    }

    /// The track of a device and its place there. The master counts after the last track.
    #[must_use]
    pub fn device_at(&self, part: Id) -> Option<(usize, usize)> {
        match self.part_at(part)? {
            (track, Within::Device(device)) => Some((track, device)),
            _ => None,
        }
    }

    #[must_use]
    pub fn device(&self, part: Id) -> Option<&Device> {
        let (track, device) = self.device_at(part)?;
        self.strip(track)?.devices.get(device)
    }

    /// Each addressable part, including the master and individual sends.
    #[must_use]
    pub fn parts_at(&self) -> HashMap<Id, (usize, Within)> {
        let mut parts = HashMap::new();
        for (track, strip) in self.strips().enumerate() {
            parts.insert(strip.id, (track, Within::Itself));
            for (slot, device) in strip.devices.iter().enumerate() {
                parts.insert(device.id, (track, Within::Device(slot)));
                for (at, knob) in device.macros().iter().enumerate() {
                    parts.insert(knob.id, (track, Within::Macro(slot, at)));
                }
            }
            for (slot, send) in strip.sends.iter().enumerate() {
                parts.insert(send.id, (track, Within::Send(slot)));
            }
        }
        parts
    }

    /// Find an existing lane without building a temporary address.
    #[must_use]
    pub fn lane_on(&self, part: Id, key: &str) -> Option<usize> {
        self.controls.iter().position(|lane| {
            lane.turns.part == part && matches!(&lane.turns.what, What::Name(name) if name == key)
        })
    }

    /// A strip has a permanent mapping, with or without a lane.
    /// A send or a device maps the individual lane.
    #[must_use]
    pub fn binding(&self, does: crate::Does) -> crate::Does {
        use crate::Does;
        let Does::Turn(index) = does else { return does };
        let Some(control) = self.controls.get(index as usize) else {
            return does;
        };
        let Some((track, Within::Itself)) = self.part_at(control.turns.part) else {
            return does;
        };
        let on = (track < self.tracks.len())
            .then(|| u32::try_from(track).ok())
            .flatten();
        let What::Name(what) = &control.turns.what else {
            return does;
        };
        match what.as_str() {
            What::VOLUME => Does::Volume(on),
            What::PAN => Does::Pan(on),
            What::MUTED => Does::Mute(on),
            _ => does,
        }
    }

    /// Set what an address names, no further than it goes, or have a device forget it.
    /// Nothing happens if there is no such thing. A plugin keeps its settings to itself.
    pub(crate) fn set(&mut self, at: &Address, value: Option<&Value>) {
        let (Some((track, within)), What::Name(what)) = (self.part_at(at.part), &at.what) else {
            return;
        };
        if what == Device::BY {
            self.beside.chosen_input(at.part);
        }
        let Some(strip) = self.strip_mut(track) else {
            return;
        };
        let volume = (Mix::QUIETEST, Mix::LOUDEST);
        match (within, what.as_str()) {
            (Within::Itself, What::VOLUME) => put(&mut strip.mix.volume, value, volume),
            (Within::Itself, What::PAN) => put(&mut strip.mix.pan, value, (-1.0, 1.0)),
            (Within::Itself, What::MUTED) => {
                let muted = value.and_then(Value::as_bool);
                strip.mix.muted = muted.unwrap_or(strip.mix.muted);
            }
            (Within::Send(send), What::VOLUME) => {
                put(&mut strip.sends[send].volume, value, volume);
            }
            (Within::Macro(slot, at), "amount") => {
                if let Some(rack) = strip.devices[slot].rack.as_mut()
                    && let Some(number) = value.and_then(Value::as_f64)
                {
                    rack.macros[at].value = crate::parameter::AMOUNT.limited(number);
                }
            }
            (Within::Device(device), _) => {
                let device = &mut strip.devices[device];
                if device.is_plugin() {
                    return;
                }
                if device.can_listen() && what == Device::BY {
                    device.unknown.remove("inputs");
                }
                let knob = device.parameter(what);
                let settings = &mut device.settings;
                if let (Some(knob), Some(value)) = (knob, value) {
                    if let Some(value) = value.as_f64() {
                        settings.insert(what.clone(), knob.limited(value).into());
                    }
                    return;
                }
                match value {
                    Some(value) => settings.insert(what.clone(), value.clone()),
                    None => settings.remove(what),
                };
            }
            _ => {}
        }
    }
}

/// Turn a fader to a number, if it is one.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a fader has a shorter number, and what came from one is that again"
)]
fn put(fader: &mut f32, to: Option<&Value>, (low, high): (f32, f32)) {
    if let Some(to) = to.and_then(Value::as_f64) {
        *fader = (to as f32).clamp(low, high);
    }
}
