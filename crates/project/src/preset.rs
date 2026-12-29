//! A sound independent of the track and song that made it.

mod audio;
pub use audio::RackSound;

use std::collections::{HashMap, HashSet};

use crate::{Device, Does, Id, Memory, Project, Track, racks};

/// One checked family of devices, with no addresses into the song.
#[derive(Clone, Debug, PartialEq)]
pub struct RackPreset {
    devices: Vec<Device>,
    samples: Vec<RackSound>,
}

fn fits(value: &serde_json::Value, depth: usize) -> bool {
    use serde_json::Value;
    match value {
        Value::Array(list) => depth < 127 && list.iter().all(|v| fits(v, depth + 1)),
        Value::Object(map) => depth < 127 && map.values().all(|v| fits(v, depth + 1)),
        _ => true,
    }
}

// A rack file is two levels shallower than a device in a song.
// Count from the outside of the song, even when copying from the
// master. Only settings and preserved fields allow arbitrary JSON.
fn leaves_room(d: &Device) -> bool {
    let fields = |map: &crate::Settings, at| map.values().all(|v| fits(v, at));
    fields(&d.unknown, 5)
        && fields(&d.settings, 6)
        && d.reading.as_ref().is_none_or(|r| fields(&r.unknown, 6))
        && d.rack.as_ref().is_none_or(|rack| {
            fields(&rack.unknown, 6)
                && rack.layers.iter().all(|l| fields(&l.unknown, 8))
                && rack.macros.iter().all(|m| {
                    fields(&m.unknown, 8) && m.routes.iter().all(|p| fields(&p.unknown, 10))
                })
        })
}

impl RackPreset {
    #[must_use]
    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    #[must_use]
    pub fn kind(&self) -> &str {
        &self.devices[0].kind
    }

    /// Only the intervals the devices play.
    #[must_use]
    pub fn samples(&self) -> &[RackSound] {
        &self.samples
    }

    pub(crate) fn copy(&self, song: &mut Project) -> Vec<Device> {
        let mut devices = self.devices.clone();
        racks::remap(&mut devices, |_| true);
        audio::install(&mut devices, &self.samples, song);
        devices
    }

    pub(crate) fn checked(
        devices: Vec<Device>,
        samples: Vec<RackSound>,
    ) -> Result<Self, &'static str> {
        let count = devices.len();
        if count > 1024 {
            return Err("a rack file holds at most 1,024 devices");
        }
        let root = devices
            .first()
            .filter(|d| d.is_rack())
            .ok_or("choose a rack")?;
        let mut seen = HashSet::from([Id::NOBODY, Id::MASTER]);
        if devices
            .iter()
            .flat_map(Device::ids)
            .chain(samples.iter().map(|s| s.about().id))
            .any(|id| !seen.insert(id))
        {
            return Err("each part of a rack needs its own id");
        }
        let parts: HashSet<_> = devices.iter().flat_map(Device::destinations).collect();
        for d in &devices {
            if d.kind == "sampler"
                && (d.unknown.contains_key("reading")
                    || d.unknown.contains_key(crate::sampler::HELD))
            {
                return Err("the rack needs to carry the selected audio");
            }
            if !leaves_room(d) {
                return Err("a field in this rack is nested too deeply to save on a track");
            }
            if (d.can_listen() && d.settings.contains_key(Device::BY))
                || !d.inputs.is_empty()
                || d.unknown.contains_key("inputs")
            {
                return Err("a rack file cannot name a track");
            }
            if d.is_plugin() && d.settings.contains_key(crate::plugin::NUMBER) {
                return Err("a rack file cannot name a running plugin");
            }
            for knob in d.macros() {
                if knob.routes.iter().any(|push| !parts.contains(&push.part)) {
                    return Err("a rack can only reach its own controls");
                }
            }
        }
        let notes = root.kind == racks::NOTES;
        let mut track = Track {
            devices,
            ..Track::default()
        };
        if notes {
            // Check the normal rule for a note rack, including all
            // splits. Only the song will supply the real voice.
            track
                .devices
                .push(Device::new("bass", crate::Settings::new()));
        }
        let layout = track.layout(false).map_err(|(_, why)| why)?;
        if layout.devices[0].after != count {
            return Err("a rack file holds just one rack");
        }
        let mut song = Project::default();
        song.tracks.push(track);
        audio::check(&mut song, &samples)?;
        song.macro_plan()?;
        let mut devices = song.tracks.pop().ok_or("choose a rack")?.devices;
        devices.truncate(count);
        Ok(Self { devices, samples })
    }
}

impl Project {
    /// The rack and the devices that it contains, at all depths.
    ///
    /// # Errors
    /// The rack has gone or its chains are broken.
    pub fn rack_devices(&self, rack: Id) -> Result<&[Device], &'static str> {
        let (on, at) = self.device_at(rack).ok_or("the rack is gone")?;
        let track = self.strip(on).ok_or("the track is gone")?;
        if !track.devices[at].is_rack() {
            return Err("choose a rack");
        }
        let layout = track
            .layout(on == self.tracks.len())
            .map_err(|(_, why)| why)?;
        Ok(&track.devices[at..layout.devices[at].after])
    }
}

fn short(name: &str) -> String {
    name.chars().take(80).filter(|c| !c.is_control()).collect()
}

impl Project {
    /// Take only the sound. Also return what stays in this song,
    /// so the player knows which links to make again.
    ///
    /// # Errors
    /// The rack is gone or cannot stand on its own.
    pub fn rack_preset(
        &self,
        rack: Id,
        memories: &HashMap<u64, Memory>,
    ) -> Result<(RackPreset, Vec<String>), &'static str> {
        self.rack_with_samples(rack, memories, |_| {
            Err("the rack needs to carry its selected audio")
        })
    }

    /// Take a rack and the samples it plays from verified originals.
    /// May read long recordings. Run on a worker.
    ///
    /// # Errors
    /// A device is incomplete, a selection cannot be prepared or
    /// the family cannot stand on its own.
    pub fn rack_with_samples(
        &self,
        rack: Id,
        memories: &HashMap<u64, Memory>,
        find: impl FnMut(&crate::Sound) -> Result<sound::Sound, &'static str>,
    ) -> Result<(RackPreset, Vec<String>), &'static str> {
        let family = self.rack_devices(rack)?;
        let parts: HashSet<_> = family.iter().flat_map(Device::destinations).collect();
        let mut left = self.outside(&parts);
        let mut devices = family.to_vec();
        devices[0].layer = None;
        for (slot, d) in devices.iter_mut().enumerate() {
            d.save_memory(memories);
            let device = slot + 1;
            if d.can_listen() {
                if let Some(track) = d.listens_to().and_then(|at| self.tracks.get(at as usize)) {
                    left.push(format!(
                        "Ducker {device} listening to {}",
                        short(&track.name)
                    ));
                }
                d.listen_to(None);
            }
            for input in d.inputs.routes() {
                let name = self
                    .strips()
                    .find(|s| s.id == input.part)
                    .map_or_else(|| "a missing track".to_owned(), |s| short(&s.name));
                left.push(format!("{} from {name}", short(&input.port.name)));
            }
            if d.unknown.remove("inputs").is_some()
                || d.inputs.has_damage()
                || self.beside.has_kept_inputs(d.id)
            {
                left.push(format!("Other inputs on device {device}"));
            }
            d.inputs = crate::Connections::default();
            if let Some(rack) = &mut d.rack {
                for knob in &mut rack.macros {
                    knob.routes.retain(|push| {
                        if parts.contains(&push.part) {
                            true
                        } else {
                            left.push(format!("Missing destination of {}", short(&knob.name)));
                            false
                        }
                    });
                }
            }
        }
        let samples = audio::pack(self, &mut devices, find)?;
        Ok((RackPreset::checked(devices, samples)?, left))
    }

    fn outside(&self, parts: &HashSet<Id>) -> Vec<String> {
        let mut left = vec![];
        let mut lanes = HashSet::new();
        for (index, lane) in self.controls.iter().enumerate() {
            if parts.contains(&lane.turns.part) {
                lanes.insert(index);
                left.push(format!("Automation of {}", short(&lane.name)));
            }
        }
        if self
            .mappings
            .iter()
            .any(|m| matches!(m.does, Does::Turn(n) if lanes.contains(&(n as usize))))
        {
            left.push("Controller assignments".into());
        }
        for track in self.strips() {
            for input in track.inputs.routes().filter(|i| parts.contains(&i.part)) {
                left.push(format!(
                    "{} to {}",
                    short(&input.port.name),
                    short(&track.name)
                ));
            }
            for d in track.devices.iter().filter(|d| !parts.contains(&d.id)) {
                for knob in d.macros() {
                    if knob.routes.iter().any(|p| parts.contains(&p.part)) {
                        left.push(format!("Mapping from {}", short(&knob.name)));
                    }
                }
            }
        }
        left
    }
}
