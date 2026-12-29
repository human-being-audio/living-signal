//! A native bus keeps its index in the plugin's buffers. Only
//! connected pairs get a place on the wire, in port number order.

use plugins::{Block, Bus, Panel, Patch, Socket};

/// The first main bus is implicit. An auxiliary at index zero
/// can be the only input of an instrument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Port {
    pub(crate) socket: Socket,
    pub(crate) playable: bool,
}

/// How the native list and the pairs on the wire correspond.
/// Pair zero is always reserved for the main path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Side {
    pub(crate) ports: Vec<Port>,
    pub(crate) pairs: Vec<Option<usize>>,
    pub(crate) extra: Vec<Bus>,
}

impl Side {
    pub(crate) fn new(
        ports: Vec<Port>,
        wanted: &[Socket],
        positional: bool,
    ) -> Result<Self, &'static str> {
        if ports.len() > 64 {
            return Err("it has too many audio ports");
        }
        let mut pairs = vec![None; ports.len()];
        let mut candidates = vec![];
        for (i, port) in ports.iter().enumerate() {
            let socket = &port.socket;
            if socket.number == u32::MAX
                || ports[..i].iter().any(|p| p.socket.number == socket.number)
            {
                return Err("it has ambiguous audio ports");
            }
            if !(1..=64).contains(&socket.channels) {
                return Err("its audio channel count is out of range");
            }
            let main = i == 0 && !socket.auxiliary;
            let supported = port.playable && socket.channels <= 2;
            if main {
                if !supported {
                    return Err("its main audio port needs mono or stereo sound");
                }
                pairs[i] = Some(0);
            } else if supported {
                candidates.push((i, socket));
            }
        }
        candidates.sort_by_key(|(_, socket)| socket.number);
        let mut extra = Vec::with_capacity(candidates.len());
        let mut active = 0;
        for (i, socket) in candidates {
            let connected = wanted.iter().any(|p| socket.matches(p, positional));
            if connected {
                active += 1;
                pairs[i] = Some(active);
            }
            extra.push(Bus {
                socket: socket.clone(),
                connected,
                stays_on: false,
            });
        }
        Ok(Self {
            ports,
            pairs,
            extra,
        })
    }

    /// Used by a format with optional activation. Even a port
    /// that stays active must receive zeroes when disconnected.
    pub(crate) fn stays_on(&mut self, index: usize) {
        let number = self.ports[index].socket.number;
        if let Some(bus) = self
            .extra
            .iter_mut()
            .find(|bus| bus.socket.number == number)
        {
            bus.stays_on = true;
        }
    }

    pub(crate) fn channels(&self) -> Vec<usize> {
        self.ports
            .iter()
            .map(|p| usize::from(p.socket.channels))
            .collect()
    }

    pub(crate) fn hear(&self, buses: &mut [Vec<Vec<f32>>], block: &Block, frames: usize) {
        for (pair, bus) in self.pairs.iter().zip(buses) {
            let from = match *pair {
                Some(0) => Some(&block.heard),
                Some(n) => block.keys.get(n - 1),
                None => None,
            };
            let Some([left, right]) = from else {
                for side in bus {
                    side[..frames].fill(0.0);
                }
                continue;
            };
            match bus.as_mut_slice() {
                [one] => {
                    for (out, (&a, &b)) in one[..frames].iter_mut().zip(left.iter().zip(right)) {
                        *out = f32::midpoint(a, b);
                    }
                }
                [a, b] => {
                    a[..frames].copy_from_slice(&left[..frames]);
                    b[..frames].copy_from_slice(&right[..frames]);
                }
                _ => {}
            }
        }
    }

    pub(crate) fn say(&self, buses: &[Vec<Vec<f32>>], block: &mut Block, frames: usize) {
        // A plugin without a main output can still have other outputs.
        if self.pairs.first() != Some(&Some(0)) {
            for side in &mut block.said {
                side[..frames].fill(0.0);
            }
        }
        for (pair, bus) in self.pairs.iter().zip(buses) {
            let to = match *pair {
                Some(0) => Some(&mut block.said),
                Some(n) => block.outputs.get_mut(n - 1),
                None => None,
            };
            if let (Some([left, right]), [a, rest @ ..]) = (to, bus.as_slice()) {
                left[..frames].copy_from_slice(&a[..frames]);
                right[..frames].copy_from_slice(&rest.first().unwrap_or(a)[..frames]);
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Layout {
    pub(crate) inputs: Side,
    pub(crate) outputs: Side,
}

impl Layout {
    pub(crate) fn new(
        [inputs, outputs]: [Vec<Port>; 2],
        patch: &Patch,
        positional: bool,
    ) -> Result<Self, &'static str> {
        Ok(Self {
            inputs: Side::new(inputs, &patch.inputs, positional)?,
            outputs: Side::new(outputs, &patch.outputs, positional)?,
        })
    }

    pub(crate) fn panel(&self) -> Panel {
        Panel {
            inputs: self.inputs.extra.clone(),
            outputs: self.outputs.extra.clone(),
        }
    }
}

/// CLAP constant bits and VST3 silence bits both count channels.
pub(crate) fn mask(channels: usize) -> u64 {
    if channels == 0 {
        0
    } else {
        u64::MAX >> (64 - channels.min(64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(number: u32, channels: u8) -> Port {
        Port {
            socket: Socket {
                number,
                name: format!("Bus {number}"),
                channels,
                auxiliary: true,
            },
            playable: true,
        }
    }

    #[test]
    fn only_the_actual_audio_pairs_are_selectable() {
        let mut main = port(0, 1);
        main.socket.auxiliary = false;
        let mut other = port(1, 2);
        other.socket.auxiliary = false;
        let mut cv = port(2, 2);
        cv.playable = false;
        let surround = port(3, 6);
        let all = vec![main, other, cv, surround];
        let wanted = all.iter().map(|p| p.socket.clone()).collect::<Vec<_>>();
        let side = Side::new(all.clone(), &wanted, true).unwrap();
        assert_eq!(side.pairs, [Some(0), Some(1), None, None]);
        assert_eq!(side.extra.len(), 1);
        assert_eq!(side.extra[0].socket.number, 1);
        let mut buses = all;
        buses[0].playable = false;
        assert_eq!(
            Side::new(buses, &wanted, true),
            Err("its main audio port needs mono or stereo sound")
        );
    }

    #[test]
    fn the_limit_is_sixty_four_ports_and_sixty_four_bits_per_port() {
        assert_eq!([0, 1, 2, 6, 64].map(mask), [0, 1, 3, 63, u64::MAX]);
        let list = |n| (0..n).map(|i| port(i, 64)).collect();
        let side = Side::new(list(64), &[], false).unwrap();
        assert_eq!(side.extra, []);
        assert_eq!(side.channels(), vec![64; 64]);
        let width = "its audio channel count is out of range";
        let duplicate = "it has ambiguous audio ports";
        for (invalid, why) in [
            (list(65), "it has too many audio ports"),
            (vec![port(0, 0)], width),
            (vec![port(0, 65)], width),
            (vec![port(2, 2), port(2, 1)], duplicate),
            (vec![port(u32::MAX, 2)], duplicate),
        ] {
            assert_eq!(Side::new(invalid, &[], false), Err(why));
        }
    }

    #[test]
    fn activity_on_an_extra_pair_counts_towards_the_tail() {
        let mut block = Block::default();
        block.outputs.push([vec![0.25], vec![0.0]]);
        assert!(!crate::plugin::is_quiet(1, &block));
        crate::plugin::silence(1, &mut block);
        assert!(crate::plugin::is_quiet(1, &block));
        block.keys.push([vec![0.0], vec![-0.25]]);
        assert!(!crate::plugin::is_quiet(1, &block));
    }
}
