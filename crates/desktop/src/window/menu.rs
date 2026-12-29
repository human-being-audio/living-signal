use crate::devices;
use project::Id;

/// A list of things to choose from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Menu {
    Project,
    /// With the device panel to go back to, if it was open.
    Automation(Option<crate::automation::Back>),
    /// What a track is played on.
    Instrument,
    /// What a track can be played through as well.
    Add,
    /// How long the echo in some place of the chain is.
    Echo(usize),
    /// The tracks that a device in some place can listen to.
    Listen(usize),
    /// The tracks that a track can go into.
    Output(usize),
    /// What a track can listen to.
    Input(usize),
    /// The usual time signatures.
    Signature,
    /// Controls of one of our devices, by its identity.
    Controls(Id),
    /// Plugin inputs and outputs on the open chain.
    Connections(devices::ports::Page),
    /// Choose and edit parallel chains or their next instrument.
    Racks(devices::racks::Page),
    Voice(Id),
    /// The faders, mute and actual sends of this strip.
    Mixer,
    /// What can be automated at this place in the chain.
    Setting(usize),
    /// Assign by identity so the menu survives reordering.
    Axis(Id, project::Axis),
    /// The colors that a track can have.
    Color(usize),
}

impl Menu {
    /// Whether it is so long that it can be searched.
    pub(crate) const fn is_searched(self) -> bool {
        matches!(
            self,
            Self::Instrument
                | Self::Voice(_)
                | Self::Add
                | Self::Setting(_)
                | Self::Mixer
                | Self::Axis(..)
        )
    }
}
