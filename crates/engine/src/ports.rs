//! Audio beyond the main pair. A running device has one layout.
//! Only connected ports take space on its way to the audio thread.

/// Extra pairs on one device in either direction.
pub const EXTRA_PAIRS: usize = 8;

/// A socket beside the main one, as it was when the device started.
/// The first connected one corresponds to audio pair one, and so on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioPort {
    pub number: u32,
    pub name: String,
    pub channels: u8,
    /// Some devices have more than one main output.
    pub auxiliary: bool,
    /// This port carries audio between the graph and the device.
    pub connected: bool,
    /// The plugin cannot be told a port is disconnected.
    pub stays_on: bool,
}

/// The available and active ports after negotiation. The main
/// path through the chain is implicit, even on a silent device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioPorts {
    inputs: Vec<AudioPort>,
    outputs: Vec<AudioPort>,
}

impl AudioPorts {
    pub(crate) const EMPTY: Self = Self {
        inputs: Vec::new(),
        outputs: Vec::new(),
    };

    /// `None` if ambiguous, wider than a pair or over the limit.
    #[must_use]
    pub fn new(inputs: Vec<AudioPort>, outputs: Vec<AudioPort>) -> Option<Self> {
        for ports in [&inputs, &outputs] {
            if ports.len() > 64 || ports.iter().filter(|p| p.connected).count() > EXTRA_PAIRS {
                return None;
            }
            for (at, port) in ports.iter().enumerate() {
                if port.number == u32::MAX
                    || (port.connected && port.stays_on)
                    || !(1..=2).contains(&port.channels)
                    || port.name.len() > 1_024
                    || ports[..at].iter().any(|other| other.number == port.number)
                {
                    return None;
                }
            }
        }
        Some(Self { inputs, outputs })
    }

    #[must_use]
    pub fn inputs(&self) -> &[AudioPort] {
        &self.inputs
    }

    #[must_use]
    pub fn outputs(&self) -> &[AudioPort] {
        &self.outputs
    }

    /// Pairs following the main one on each side of the device.
    #[must_use]
    pub fn extra(&self) -> [usize; 2] {
        [&self.inputs, &self.outputs].map(|ports| ports.iter().filter(|p| p.connected).count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bus(number: u32) -> AudioPort {
        AudioPort {
            number,
            name: String::new(),
            auxiliary: true,
            channels: 2,
            connected: true,
            stays_on: false,
        }
    }

    #[test]
    fn a_number_is_only_unique_in_its_direction_and_only_active_ports_cost_pairs() {
        let mut ports: Vec<_> = (0..8).map(bus).collect();
        ports.push(AudioPort {
            connected: false,
            ..bus(8)
        });
        let panel = AudioPorts::new(ports.clone(), vec![bus(7)]).unwrap();
        assert_eq!(panel.extra(), [8, 1]);
        ports[8].connected = true;
        assert_eq!(AudioPorts::new(vec![], ports), None);
        assert_eq!(AudioPorts::new(vec![bus(0), bus(0)], vec![]), None);
        for channels in [0, 3, 255] {
            let wide = AudioPort { channels, ..bus(0) };
            assert_eq!(AudioPorts::new(vec![], vec![wide]), None);
        }
    }
}
