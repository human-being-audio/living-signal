//! The computer's outputs for sound.

use cpal::traits::{DeviceTrait, HostTrait};

/// One that could be played on. Finding out about it doesn't open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioOutput {
    /// What tells it from the others, also after the computer was started again.
    pub id: String,
    pub name: String,
    pub channels: u16,
    /// The computer plays everything else on it.
    pub is_system: bool,
}

impl AudioOutput {
    /// All there are now, the one that the computer has chosen first.
    #[must_use]
    pub fn all() -> Vec<Self> {
        let host = cpal::default_host();
        let system = host.default_output_device().as_ref().and_then(id);
        let all = host.output_devices().into_iter().flatten();
        let output = |device: cpal::Device| {
            let id = id(&device)?;
            Some(Self {
                // One can go away at any time, also between these questions.
                name: device.description().ok()?.name().to_owned(),
                channels: channels(&device, device.default_output_config().ok()?.channels()),
                is_system: system.as_ref() == Some(&id),
                id,
            })
        };
        let mut all: Vec<_> = all.filter_map(output).collect();
        all.sort_by_key(|output| !output.is_system);
        all
    }
}

fn id(device: &cpal::Device) -> Option<String> {
    device.id().ok().map(|id| id.id().to_owned())
}

pub(crate) fn find(wanted: &str) -> Option<cpal::Device> {
    let mut all = cpal::default_host().output_devices().ok()?;
    all.find(|device| id(device).as_deref() == Some(wanted))
}

/// How many channels a device has. On macOS its usual format is that of its first
/// stream, and an interface can have several. What it supports counts them all.
pub(crate) fn channels(device: &cpal::Device, usual: u16) -> u16 {
    if !cfg!(target_os = "macos") {
        return usual;
    }
    let all = device.supported_output_configs().into_iter().flatten();
    all.map(|config| config.channels()).fold(usual, u16::max)
}
