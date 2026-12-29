//! Keep unrecognised connections exactly where they were. A second
//! entry for the same endpoint cannot rescue a damaged first one.

use super::{Connection, Connections, Entry, Id, Port, Value};
use crate::{json::part, mend::Mends};
use std::collections::HashSet;

fn source(value: &Value) -> Option<Id> {
    part(value.get("part")?).ok()
}

fn slot(value: &Value, device: bool) -> Option<(Id, u32)> {
    let number = value.get(if device { "into" } else { "port" })?.as_u64()?;
    Some((
        if device { Id::NOBODY } else { source(value)? },
        number.try_into().ok()?,
    ))
}

impl Entry {
    pub(super) fn slot(&self, device: bool) -> Option<(Id, u32)> {
        match self {
            Self::Known(wire) => Some((
                if device { Id::NOBODY } else { wire.part },
                wire.port.number,
            )),
            Self::Kept(raw) => slot(raw, device),
            Self::BrokenList(_) => None,
        }
    }

    pub(super) fn source(&self) -> Option<Id> {
        match self {
            Self::Known(wire) => Some(wire.part),
            Self::Kept(raw) => source(raw),
            Self::BrokenList(_) => None,
        }
    }
}

impl Connection {
    fn read(raw: &Value, device: bool, number: u32) -> Option<Self> {
        let from = source(raw)?;
        if [Id::NOBODY, Id::MASTER].contains(&from) {
            return None;
        }
        let after_volume = if device {
            match raw.get("port") {
                None => false,
                Some(value) if value == "after volume" => true,
                _ => return None,
            }
        } else {
            if raw.get("into").is_some() {
                return None;
            }
            false
        };
        let port = Port {
            number,
            name: raw.get("seen")?.as_str()?.into(),
            channels: raw.get("channels")?.as_u64()?.try_into().ok()?,
            auxiliary: raw.get("auxiliary")?.as_bool()?,
        };
        if !port.valid() {
            return None;
        }
        let mut unknown = raw.as_object()?.clone();
        for key in ["part", "port", "into", "seen", "channels", "auxiliary"] {
            unknown.remove(key);
        }
        Some(Self {
            part: from,
            port,
            after_volume,
            unknown,
        })
    }

    fn written(&self, device: bool) -> Value {
        let mut fields = self.unknown.clone();
        fields.insert("part".into(), self.part.to_string().into());
        let number = self.port.number.into();
        if device {
            fields.insert("into".into(), number);
            if self.after_volume {
                fields.insert("port".into(), "after volume".into());
            }
        } else {
            fields.insert("port".into(), number);
        }
        fields.insert("seen".into(), self.port.name.as_str().into());
        fields.insert("channels".into(), self.port.channels.into());
        fields.insert("auxiliary".into(), self.port.auxiliary.into());
        Value::Object(fields)
    }
}

impl Connections {
    pub(crate) fn read(value: Option<Value>, device: bool, name: &str, mends: &mut Mends) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let Value::Array(all) = value else {
            mends.keep(format!("the audio connections of {name}, which are kept"));
            return Self(vec![Entry::BrokenList(value)]);
        };
        let mut seen = HashSet::new();
        let mut duplicates = HashSet::new();
        for owner in all.iter().filter_map(|raw| slot(raw, device)) {
            if !seen.insert(owner) {
                duplicates.insert(owner);
            }
        }
        let entries = all.into_iter().map(|value| {
            let claim = slot(&value, device).filter(|owner| !duplicates.contains(owner));
            if let Some(wire) =
                claim.and_then(|(_, number)| Connection::read(&value, device, number))
            {
                return Entry::Known(wire);
            }
            mends.keep(format!("an audio connection of {name}, which is kept"));
            Entry::Kept(value)
        });
        Self(entries.collect())
    }

    pub(crate) fn written(&self, device: bool) -> Option<Value> {
        if self.is_empty() {
            return None;
        }
        if let [Entry::BrokenList(value)] = self.0.as_slice() {
            return Some(value.clone());
        }
        let values = self.0.iter().map(|entry| match entry {
            Entry::Known(wire) => wire.written(device),
            Entry::Kept(raw) | Entry::BrokenList(raw) => raw.clone(),
        });
        Some(Value::Array(values.collect()))
    }
}

impl super::Project {
    pub(crate) fn notice_ports(&self, mends: &mut Mends) {
        if !self.has_ports() {
            return;
        }
        let (tracks, devices) = self.wire_sources();
        for track in self.strips() {
            let name = &track.name;
            for device in &track.devices {
                for wire in device.inputs.routes().filter(|r| !tracks.contains(&r.part)) {
                    mends.keep(format!(
                        "the missing source of input {} on {name}, which is kept",
                        wire.port.name
                    ));
                }
            }
            for wire in track.inputs.routes().filter(|r| !devices.contains(&r.part)) {
                mends.keep(format!(
                    "the missing plugin for output {} on {name}, which is kept",
                    wire.port.name
                ));
            }
        }
    }
}
