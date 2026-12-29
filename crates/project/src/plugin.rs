use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;

use crate::{Device, Project, Settings};

pub(crate) const KIND: &str = "plugin";

/// Which of the plugins that run it is. That is only true for as long as the
/// program runs, so it is in no file.
pub(crate) const NUMBER: &str = "number";

const STATE: &str = "state";

/// Everything that a plugin remembers of itself. Only the plugin can read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Memory(Arc<Value>);

impl Memory {
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(Arc::new(STANDARD.encode(bytes).into()))
    }

    /// `None` if someone else wrote it, in a way that we can't read. It is still
    /// kept.
    #[must_use]
    pub fn bytes(&self) -> Option<Vec<u8>> {
        STANDARD.decode(self.0.as_str()?).ok()
    }
}

/// What a plugin is made for. The same plugin in another format is another one:
/// neither can read what the other remembers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Format {
    Clap,
    Vst3,
}

impl Format {
    /// How a song writes it, and how its files end.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Clap => "clap",
            Self::Vst3 => "vst3",
        }
    }

    /// What people call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Clap => "CLAP",
            Self::Vst3 => "VST3",
        }
    }

    /// The format that is written like this, if we know it.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut all = [Self::Clap, Self::Vst3].into_iter();
        all.find(|format| format.as_str() == text)
    }
}

/// A device that is a plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plugin<'a> {
    /// The master is counted after the last track.
    pub track: usize,
    /// Its place in the chain.
    pub device: usize,
    /// No other one has this number for as long as the program runs.
    pub number: u64,
    pub format: Format,
    /// The same on every computer, and only once in a format. In VST3 it is 32
    /// hexadecimal digits in upper case.
    pub id: &'a str,
    pub name: &'a str,
    pub is_instrument: bool,
}

impl Device {
    /// A plugin that has not been set up in any way.
    #[must_use]
    pub fn plugin(format: Format, id: &str, name: &str, is_instrument: bool) -> Self {
        let settings = [
            ("format", Value::from(format.as_str())),
            ("id", id.into()),
            ("name", name.into()),
            ("instrument", is_instrument.into()),
        ];
        let settings = settings.into_iter();
        let settings = settings.map(|(name, value)| (name.into(), value));
        Self::new(KIND, settings.collect())
    }

    /// The settings of a plugin of a format that we know.
    pub(crate) fn as_plugin(&mut self) -> Option<&mut Settings> {
        self.identity().is_some().then_some(&mut self.settings)
    }

    /// The number that it was given, if it is a plugin.
    #[must_use]
    pub fn plugged(&self) -> Option<u64> {
        let number = self.settings.get(NUMBER).and_then(Value::as_u64);
        number.filter(|_| self.identity().is_some())
    }

    /// Which plugin this version of the host can ask for.
    #[must_use]
    pub fn identity(&self) -> Option<(Format, &str)> {
        let text = |name: &str| self.settings.get(name).and_then(Value::as_str);
        let format = text("format").filter(|_| self.is_plugin() && self.has_version());
        Some((format.and_then(Format::read)?, text("id")?))
    }

    /// Whether an edit leaves this plugin in place.
    pub(crate) fn keeps_plugin(&self, new: &Self) -> bool {
        self.plugged() == new.plugged() && self.identity() == new.identity()
    }

    pub(crate) fn save_memory(&mut self, memories: &HashMap<u64, Memory>) {
        if let Some(settings) = self.as_plugin() {
            let number = settings.remove(NUMBER).as_ref().and_then(Value::as_u64);
            let memory = number.and_then(|number| memories.get(&number));
            if let Some(Memory(state)) = memory {
                settings.insert(STATE.into(), Value::clone(state));
            }
        }
    }

    /// Forget which one was running for it.
    pub(crate) fn unplug(&mut self) {
        if self.is_plugin() {
            self.settings.remove(NUMBER);
        }
    }
}

impl Project {
    /// The devices of every track and of the master.
    pub(crate) fn devices_mut(&mut self) -> impl Iterator<Item = &mut Device> {
        let tracks = self.tracks.iter_mut().chain([&mut self.master]);
        tracks.flat_map(|track| &mut track.devices)
    }

    /// The plugins that have been given a number.
    #[must_use]
    pub fn plugins(&self) -> Vec<Plugin<'_>> {
        let mut plugins = vec![];
        for (track, chain) in self.strips().enumerate() {
            for (device, described) in chain.devices.iter().enumerate() {
                let number = described.settings.get(NUMBER).and_then(Value::as_u64);
                let (Some((format, id)), Some(number)) = (described.identity(), number) else {
                    continue;
                };
                let name = described.settings.get("name").and_then(Value::as_str);
                let is_instrument = described.settings.get("instrument");
                plugins.push(Plugin {
                    track,
                    device,
                    number,
                    format,
                    id,
                    name: name.unwrap_or(id),
                    is_instrument: is_instrument.and_then(Value::as_bool).unwrap_or(false),
                });
            }
        }
        plugins
    }

    /// The number of the plugin in a place, if there is one that has been given any.
    #[must_use]
    pub fn plugged(&self, track: usize, device: usize) -> Option<u64> {
        let track = self.tracks.get(track).or_else(|| self.strip(track))?;
        track.devices.get(device)?.plugged()
    }

    /// Give each plugin that has no number the next one, and take out what the
    /// plugins remember. That is kept apart, so that undoing something else
    /// doesn't undo it.
    pub fn plug_in(&mut self, next: &mut u64) -> Vec<(u64, Memory)> {
        if self.is_plugged_in() {
            return vec![];
        }
        let (mut taken, mut memories) = (HashSet::new(), vec![]);
        for settings in self.devices_mut().filter_map(Device::as_plugin) {
            let number = settings.get(NUMBER).and_then(Value::as_u64);
            let number = number.filter(|&number| taken.insert(number));
            let number = number.unwrap_or_else(|| {
                let new = *next;
                *next = next.saturating_add(1);
                taken.insert(new);
                settings.insert(NUMBER.into(), new.into());
                new
            });
            if let Some(state) = settings.remove(STATE) {
                memories.push((number, Memory(Arc::new(state))));
            }
        }
        memories
    }

    /// Whether every plugin has a number of its own, and none has its memory here.
    fn is_plugged_in(&self) -> bool {
        let mut taken = HashSet::new();
        let devices = self.strips().flat_map(|track| &track.devices);
        let mut plugins = devices.filter(|device| device.identity().is_some());
        plugins.all(|device| {
            let number = device.settings.get(NUMBER).and_then(Value::as_u64);
            let is_own = number.is_some_and(|number| taken.insert(number));
            is_own && !device.settings.contains_key(STATE)
        })
    }

    /// The project as it is saved: with what the plugins remember, and without
    /// their numbers.
    #[must_use]
    pub fn with_memories(&self, memories: &HashMap<u64, Memory>) -> Self {
        let mut whole = self.clone();
        for device in whole.devices_mut() {
            device.save_memory(memories);
        }
        whole
    }
}
