//! One rack. Its only addresses are to parts of the same sound.

mod audio;

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::WrittenDevice;
use crate::{Device, OpenError, Project, RackPreset, SaveError, file};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written<'a> {
    format: String,
    version: u32,
    devices: Vec<WrittenDevice<'a>>,
    #[serde(default, borrow, skip_serializing_if = "Vec::is_empty")]
    samples: Vec<audio::Audio<'a>>,
}

fn broken(why: impl Into<String>) -> OpenError {
    OpenError::Broken(why.into())
}

/// Count separators too. An array of zeroes should never need a
/// gigabyte of heap just because the file could hold a large state.
fn within_bounds(text: &str) -> Result<(), OpenError> {
    if text.len() as u64 > file::LARGEST {
        return Err(broken(file::TOO_LARGE));
    }
    let mut string = false;
    let mut bytes = text.bytes();
    let mut marks = 0;
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' if string => {
                let _ = bytes.next();
            }
            b'"' => string = !string,
            b'[' | b'{' | b':' | b',' if !string => {
                marks += 1;
                if marks > 262_144 {
                    return Err(broken("too many parts in this rack"));
                }
            }
            _ => {}
        }
    }
    crate::json::check_names(text).map_err(broken)
}

fn read(device: WrittenDevice<'_>) -> Result<Device, OpenError> {
    if device.inputs.is_some() {
        return Err(broken("a rack file cannot name an input"));
    }
    let mut unknown = device.unknown.into_owned();
    let reading = if device.kind == "sampler" {
        unknown
            .remove("reading")
            .map(|value| {
                crate::json::part(&value)
                    .map(Box::new)
                    .map_err(|_| broken("a sampler selection cannot be read"))
            })
            .transpose()?
    } else {
        None
    };
    Ok(Device {
        xy: Device::read_axes(&mut unknown),
        id: device.id,
        kind: device.kind.into_owned(),
        sound: device.sound,
        reading,
        layer: device.layer,
        rack: device.rack.map(|rack| Box::new(rack.into_owned())),
        inputs: crate::Connections::default(),
        settings: device.settings.into_owned(),
        unknown,
    })
}

impl super::Beside {
    pub(crate) fn has_kept_inputs(&self, device: crate::Id) -> bool {
        let (lost, others) = self.inputs(device);
        lost.is_some() || !others.is_empty()
    }
}

impl RackPreset {
    /// The same devices as in the song, with no other parts to look up.
    ///
    /// # Errors
    /// The sound cannot be written within the size or complexity limits.
    pub fn to_text(&self) -> Result<String, OpenError> {
        let song = Project::default();
        let devices = self
            .devices()
            .iter()
            .map(|device| song.write_device(device, &|_| None, &|_| false))
            .collect();
        let written = Written {
            format: "rack".into(),
            version: 2,
            samples: self.samples().iter().map(audio::Audio::from).collect(),
            devices,
        };
        let text = serde_json::to_string_pretty(&written).map_err(|e| broken(e.to_string()))?;
        within_bounds(&text)?;
        Ok(text)
    }

    /// # Errors
    /// This isn't one complete, independent rack that we can read.
    pub fn from_text(text: &str) -> Result<Self, OpenError> {
        within_bounds(text)?;
        let rack: Written<'_> = serde_json::from_str(text)
            .map_err(|e| broken(format!("could not read a rack here ({e})")))?;
        if rack.format != "rack" || rack.version != 2 {
            return Err(broken("this version cannot open that rack"));
        }
        let devices = rack
            .devices
            .into_iter()
            .map(read)
            .collect::<Result<_, _>>()?;
        Self::checked(devices, audio::read(rack.samples)?).map_err(broken)
    }

    /// # Errors
    /// The file could not be read or did not hold a rack.
    pub fn open(path: &Path) -> Result<Self, OpenError> {
        Self::from_text(&file::read_text(path).map_err(|error| match error {
            OpenError::NotASong => broken("this is not a rack file"),
            other => other,
        })?)
    }

    /// Keep the previous sound beside the new one.
    ///
    /// # Errors
    /// The file there is not a rack or the replacement failed.
    pub fn save(&self, path: &Path) -> Result<(), SaveError> {
        let text = self.to_text().map_err(|e| SaveError::File(e.to_string()))?;
        let read = |text: &str| Self::from_text(text).map(|_| ());
        read(&text).map_err(|e| SaveError::File(e.to_string()))?;
        file::save_text(path, &text, read, "the rack is locked", None)
    }
}
