use super::{Connection, Connections, Entry, Id, Port, Project};
use crate::Within;

/// A connection says where it belongs by id. Disconnecting only
/// needs the endpoint that was saved, even on a different machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortEdit {
    Listen {
        device: Id,
        input: Port,
        /// A track and whether to listen after its volume.
        source: Option<(Id, bool)>,
    },
    /// Make an empty receiver and open the output in one step.
    NewTrack { device: Id, output: Port },
    Receive {
        track: Id,
        device: Id,
        output: Port,
        on: bool,
    },
}

impl PortEdit {
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Listen { .. } => "Plugin sidechain",
            Self::Receive { .. } => "Plugin output",
            Self::NewTrack { .. } => "New output track",
        }
    }
}

const MISSING: &str = "The track or plugin is no longer there";
const INVALID: &str = "This connection does not match the plugin’s audio ports";

impl Connections {
    fn put(&mut self, slot: (Id, u32), wire: Option<Connection>) -> Result<(), &'static str> {
        if matches!(self.0.as_slice(), [Entry::BrokenList(_)]) {
            return Err("The list of audio connections is damaged");
        }
        let device = slot.0 == Id::NOBODY;
        let mut first = None;
        let mut unknown = None;
        for (at, entry) in self.0.iter().enumerate() {
            if entry.slot(device) == Some(slot) {
                first.get_or_insert(at);
                if let Entry::Known(old) = entry {
                    unknown = Some(old.unknown.clone());
                }
            }
        }
        self.0.retain(|entry| entry.slot(device) != Some(slot));
        if let Some(mut wire) = wire {
            wire.unknown = unknown.unwrap_or_default();
            self.0
                .insert(first.unwrap_or(self.0.len()), Entry::Known(wire));
        }
        Ok(())
    }

    fn forget(&mut self, gone: &super::HashSet<Id>, device: bool) {
        // Removing a source must not give a duplicate its place
        // the next time the song is opened.
        let slots: super::HashSet<_> = self
            .0
            .iter()
            .filter(|e| e.source().is_some_and(|id| gone.contains(&id)))
            .filter_map(|e| e.slot(device))
            .collect();
        self.0.retain(|entry| {
            !entry.source().is_some_and(|id| gone.contains(&id))
                && !entry.slot(device).is_some_and(|id| slots.contains(&id))
        });
    }
}

impl Project {
    /// Replacing a plugin or deleting a track also detaches the
    /// wires that name it, including receivers on other tracks.
    pub(crate) fn disconnect(&mut self, gone: &[Id]) {
        if !self.has_ports() {
            return;
        }
        let gone: super::HashSet<_> = gone.iter().copied().collect();
        for track in self.tracks.iter_mut().chain([&mut self.master]) {
            track.inputs.forget(&gone, false);
            for device in &mut track.devices {
                device.inputs.forget(&gone, true);
            }
        }
    }

    /// # Errors
    /// A missing part, feedback, an invalid port or no more room.
    /// A refusal and a repeated edit both leave the song untouched.
    pub fn connect(&mut self, change: &PortEdit) -> Result<(), &'static str> {
        let mut next = self.clone();
        next.set_connection(change)?;
        next.check_ports()?;
        *self = next;
        Ok(())
    }

    fn set_connection(&mut self, change: &PortEdit) -> Result<(), &'static str> {
        match change {
            PortEdit::Listen {
                device,
                input,
                source,
            } => {
                let (track, slot) = self.device_at(*device).ok_or(MISSING)?;
                if let Some((id, _)) = source
                    && !self.tracks.iter().any(|t| t.id == *id)
                {
                    return Err(MISSING);
                }
                let owner = &mut self.strip_mut(track).ok_or(MISSING)?.devices[slot];
                if !owner.is_plugin() {
                    return Err(MISSING);
                }
                if source.is_some()
                    && !owner
                        .identity()
                        .is_some_and(|(format, _)| input.fits(format))
                {
                    return Err(INVALID);
                }
                let wire = source.map(|(part, after_volume)| Connection {
                    part,
                    port: input.clone(),
                    after_volume,
                    unknown: super::Unknown::new(),
                });
                owner.inputs.put((Id::NOBODY, input.number), wire)
            }
            PortEdit::NewTrack { device, output } => {
                let name = output.name.trim();
                let name = if name.is_empty() {
                    format!("Track {}", self.tracks.len() + 1)
                } else {
                    name.to_owned()
                };
                let receiver = crate::Track {
                    name,
                    ..crate::Track::default()
                };
                let track = receiver.id;
                self.insert_track(self.tracks.len(), receiver);
                self.set_connection(&PortEdit::Receive {
                    track,
                    device: *device,
                    output: output.clone(),
                    on: true,
                })
            }
            PortEdit::Receive {
                track,
                device,
                output,
                on,
            } => {
                let Some((at, Within::Itself)) = self.part_at(*track) else {
                    return Err(MISSING);
                };
                if *on {
                    let (from, slot) = self.device_at(*device).ok_or(MISSING)?;
                    let owner = &self.tracks.get(from).ok_or(MISSING)?.devices[slot];
                    if !owner
                        .identity()
                        .is_some_and(|(format, _)| output.fits(format))
                    {
                        return Err(INVALID);
                    }
                }
                let wire = on.then(|| Connection {
                    part: *device,
                    port: output.clone(),
                    after_volume: false,
                    unknown: super::Unknown::new(),
                });
                self.tracks
                    .get_mut(at)
                    .ok_or(MISSING)?
                    .inputs
                    .put((*device, output.number), wire)
            }
        }
    }
}
