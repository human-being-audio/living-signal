//! The agreement between the worker and its host. Port names
//! and raw bus numbers travel once, before any audio.

use engine::{AudioPort, AudioPorts, EXTRA_PAIRS};
use serde::{Deserialize, Serialize};

/// One exposed audio port. The device and the direction supply
/// the rest of its identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Socket {
    pub number: u32,
    pub name: String,
    pub channels: u8,
    pub auxiliary: bool,
}

impl Socket {
    /// A VST3 number only says where the bus was in the list.
    #[must_use]
    pub fn matches(&self, saved: &Self, positional: bool) -> bool {
        self.number == saved.number
            && self.channels == saved.channels
            && self.auxiliary == saved.auxiliary
            && (!positional || self.name == saved.name)
    }

    fn valid(&self, positional: bool) -> bool {
        self.name.len() <= 1_024
            && (1..=2).contains(&self.channels)
            && if positional {
                self.number < 64
            } else {
                self.number != u32::MAX
            }
    }
}

/// Only the additional ports explicitly requested by the song.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Patch {
    pub inputs: Vec<Socket>,
    pub outputs: Vec<Socket>,
}

impl Patch {
    #[must_use]
    pub fn valid(&self, positional: bool) -> bool {
        [&self.inputs, &self.outputs].into_iter().all(|wanted| {
            wanted.len() <= EXTRA_PAIRS
                && wanted.iter().enumerate().all(|(i, p)| {
                    p.valid(positional) && wanted[..i].iter().all(|other| p.number != other.number)
                })
        })
    }
}

/// An available input or output, reported in the order used on
/// the wire. Only connected pairs travel in a piece.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bus {
    pub socket: Socket,
    pub connected: bool,
    pub stays_on: bool,
}

impl Bus {
    fn checked(&self, wanted: &[Socket], positional: bool) -> Option<AudioPort> {
        let p = &self.socket;
        if !p.valid(positional)
            || self.connected && !wanted.iter().any(|saved| p.matches(saved, positional))
        {
            return None;
        }
        Some(AudioPort {
            number: p.number,
            name: p.name.clone(),
            channels: p.channels,
            auxiliary: p.auxiliary,
            connected: self.connected,
            stays_on: self.stays_on,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Panel {
    pub inputs: Vec<Bus>,
    pub outputs: Vec<Bus>,
}

impl Panel {
    /// Both panels have already been checked against the same
    /// patch. They must still agree on the order on the wire.
    #[must_use]
    pub fn same_pairs(&self, other: &Self) -> bool {
        fn connected(list: &[Bus]) -> impl Iterator<Item = u32> + '_ {
            list.iter().filter(|p| p.connected).map(|p| p.socket.number)
        }
        connected(&self.inputs).eq(connected(&other.inputs))
            && connected(&self.outputs).eq(connected(&other.outputs))
    }

    /// The worker can leave a route out but cannot add one.
    #[must_use]
    pub fn checked(&self, patch: &Patch, positional: bool) -> Option<AudioPorts> {
        if !patch.valid(positional) || self.inputs.len() > 64 || self.outputs.len() > 64 {
            return None;
        }
        let side = |ports: &[Bus], wanted: &[Socket]| {
            ports
                .iter()
                .map(|bus| bus.checked(wanted, positional))
                .collect::<Option<Vec<_>>>()
        };
        AudioPorts::new(
            side(&self.inputs, &patch.inputs)?,
            side(&self.outputs, &patch.outputs)?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_cannot_choose_another_port_or_change_the_width() {
        let port = Socket {
            number: 3,
            name: "Snare".into(),
            channels: 2,
            auxiliary: true,
        };
        let patch = Patch {
            inputs: vec![port.clone()],
            outputs: vec![],
        };
        let bus = Bus {
            socket: port.clone(),
            connected: true,
            stays_on: false,
        };
        let mut panel = Panel {
            inputs: vec![bus.clone()],
            outputs: vec![],
        };
        assert_eq!(panel.checked(&patch, true).unwrap().extra(), [1, 0]);
        panel.outputs.push(bus.clone());
        assert_eq!(panel.checked(&patch, false), None);
        panel.outputs.clear();
        panel.inputs.push(bus);
        assert_eq!(panel.checked(&patch, false), None);
        panel.inputs.pop();
        let original = panel.clone();
        panel.inputs[0].socket.name = "Hats".into();
        assert!(original.same_pairs(&panel));
        assert_eq!(panel.checked(&patch, true), None);
        assert_eq!(panel.checked(&patch, false).unwrap().extra(), [1, 0]);
        panel.inputs[0].socket = Socket {
            channels: 1,
            ..port.clone()
        };
        assert_eq!(panel.checked(&patch, false), None);
        panel.inputs[0].socket = Socket {
            auxiliary: false,
            ..port.clone()
        };
        assert_eq!(panel.checked(&patch, false), None);
        panel.inputs[0].socket = Socket { number: 4, ..port };
        assert_eq!(panel.checked(&patch, false), None);
        assert!(!original.same_pairs(&panel));
        panel.inputs[0].connected = false;
        assert!(!original.same_pairs(&panel));
        assert_eq!(panel.checked(&patch, true).unwrap().extra(), [0, 0]);
    }
}
