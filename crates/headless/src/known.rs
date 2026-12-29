use project::{Device, Settings};

/// A kind of device that can be put on a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    pub kind: &'static str,
    pub name: &'static str,
    /// It makes sound from notes, and comes first.
    pub instrument: bool,
    /// What it has that a control can turn.
    pub control: Option<&'static str>,
}

const fn known(kind: &'static str, name: &'static str) -> Known {
    Known {
        kind,
        name,
        instrument: false,
        control: None,
    }
}

/// Every kind of device that can be put on a track.
pub const KNOWN: [Known; 8] = [
    Known {
        instrument: true,
        ..known("kick", "Kick")
    },
    Known {
        instrument: true,
        ..known("bass", "Bass")
    },
    Known {
        control: Some("Oversampling"),
        ..known("drive", "Drive")
    },
    known("gate", "Gate"),
    known("echo", "Echo"),
    known("ducker", "Ducker"),
    known("soft clipper", "Soft clipper"),
    Known {
        instrument: true,
        ..known("sampler", "Sampler")
    },
];

impl Known {
    /// A new device. A sampler starts empty until the player chooses a sound.
    #[must_use]
    pub fn device(&self) -> Device {
        let mut settings = Settings::new();
        if self.kind == "echo" {
            settings.insert("beats".into(), "1/2".into());
        }
        Device::new(self.kind, settings)
    }
}
