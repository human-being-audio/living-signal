use project::Trigger;
use touch::Velocity;

/// Something a controller said. Channels count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Midi {
    NoteOn {
        channel: u8,
        key: u8,
        velocity: Velocity,
    },
    NoteOff {
        channel: u8,
        key: u8,
        velocity: Velocity,
    },
    Control {
        channel: u8,
        number: u8,
        value: u8,
    },
}

impl Midi {
    /// Read one message. `None` for the kinds that nothing here uses, and for
    /// nonsense.
    #[must_use]
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let &[status, first, second] = bytes else {
            return None;
        };
        if first > 127 || second > 127 {
            return None;
        }
        let channel = status & 0x0F;
        match status & 0xF0 {
            // Many keyboards let go of a key by playing it with no force. That says
            // nothing about how fast, and this is the only place that knows of it.
            0x90 if second > 0 => Some(Self::NoteOn {
                channel,
                key: first,
                velocity: Velocity::from_7_bits(second),
            }),
            0x80 | 0x90 => Some(Self::NoteOff {
                channel,
                key: first,
                velocity: Velocity::from_7_bits(second),
            }),
            0xB0 => Some(Self::Control {
                channel,
                number: first,
                value: second,
            }),
            _ => None,
        }
    }

    /// What was touched.
    #[must_use]
    pub const fn trigger(self) -> Trigger {
        match self {
            Self::NoteOn { channel, key, .. } | Self::NoteOff { channel, key, .. } => {
                Trigger::Note { channel, key }
            }
            Self::Control {
                channel, number, ..
            } => Trigger::Control { channel, number },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_and_nonsense_is_not() {
        let on = |channel, key, velocity| Midi::NoteOn {
            channel,
            key,
            velocity: Velocity::from_7_bits(velocity),
        };
        for (bytes, read) in [
            (&[0x90, 60, 100][..], Some(on(0, 60, 100))),
            (&[0x99, 36, 1], Some(on(9, 36, 1))),
            (
                &[0x90, 60, 0],
                Some(Midi::NoteOff {
                    channel: 0,
                    key: 60,
                    velocity: Velocity::NONE,
                }),
            ),
            (
                &[0x83, 60, 64],
                Some(Midi::NoteOff {
                    channel: 3,
                    key: 60,
                    velocity: Velocity::new(32_768),
                }),
            ),
            (
                &[0xB1, 20, 127],
                Some(Midi::Control {
                    channel: 1,
                    number: 20,
                    value: 127,
                }),
            ),
            (&[0xE0, 0, 64], None),
            (&[0xF8], None),
            (&[], None),
            (&[0x90, 60], None),
            (&[0x90, 200, 100], None),
            (&[0x90, 60, 200], None),
            (&[60, 60, 60], None),
        ] {
            assert_eq!(Midi::read(bytes), read, "{bytes:?}");
        }
    }

    #[test]
    fn how_hard_a_key_is_played_is_read_in_16_bits() {
        for (second, expected) in [(1, 512), (64, 32_768), (100, 51_492), (127, 65_535)] {
            let is_it = |velocity: Velocity| velocity.get() == expected;
            let read = [0x90, 0x80].map(|kind| Midi::read(&[kind, 60, second]));
            let [Some(on), Some(off)] = read else {
                panic!("{read:?}");
            };
            assert!(matches!(on, Midi::NoteOn { velocity, .. } if is_it(velocity)));
            assert!(matches!(off, Midi::NoteOff { velocity, .. } if is_it(velocity)));
        }
    }
}
