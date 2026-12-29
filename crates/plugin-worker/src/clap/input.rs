//! A block of CLAP events. Each strike gets its own address. A release
//! can keep sounding even after the next strike of the same pitch.

use clack_extensions::note_ports::NoteDialect;
use clack_host::{
    events::{
        Pckn, UnknownEvent,
        event_types::{
            MidiEvent, NoteExpressionEvent, NoteExpressionType, NoteOffEvent, NoteOnEvent,
            ParamValueEvent,
        },
        io::{InputEventBuffer, InputEvents},
    },
    utils::ClapId,
};
use engine::{MOST_TOLD, Told, What};
use touch::{KEYS, Tuning, Velocity};

/// The ids that fit a CLAP address, reserving zero for a key that is up.
const LAST: u32 = i32::MAX as u32 - 1;

/// The numbers belong to the instance across blocks and processing restarts.
/// Only resetting the plugin silences every tail and frees all its numbers.
pub(super) struct Notes {
    last: u32,
    down: [u32; KEYS as usize],
}

impl Default for Notes {
    fn default() -> Self {
        Self {
            last: 0,
            down: [0; KEYS as usize],
        }
    }
}

impl Notes {
    pub(super) fn held(&self) -> bool {
        self.down.iter().any(|&id| id != 0)
    }
}

#[derive(Debug)]
pub(super) struct OutOfNumbers;

/// The five kinds we send. Reserve one slot per event of these sizes,
/// independent of the largest event a plugin could send back.
enum Message {
    On(NoteOnEvent),
    Off(NoteOffEvent),
    Tuning(NoteExpressionEvent),
    Midi(MidiEvent),
    Value(ParamValueEvent),
}

pub(super) struct Input {
    dialect: Option<NoteDialect>,
    pub(super) notes: Box<Notes>,
    events: Vec<Message>,
}

impl InputEventBuffer for Input {
    fn len(&self) -> u32 {
        u32::try_from(self.events.len()).unwrap_or(u32::MAX)
    }

    fn get(&self, index: u32) -> Option<&UnknownEvent> {
        Some(match self.events.get(usize::try_from(index).ok()?)? {
            Message::On(e) => e.as_ref(),
            Message::Off(e) => e.as_ref(),
            Message::Tuning(e) => e.as_ref(),
            Message::Midi(e) => e.as_ref(),
            Message::Value(e) => e.as_ref(),
        })
    }
}

fn address(key: u8, id: u32) -> Pckn {
    Pckn::new(0_u16, 0_u16, u16::from(key), id)
}

impl Input {
    pub(super) fn new(dialect: Option<NoteDialect>, notes: Box<Notes>) -> Self {
        // Each strike may replace another and have a tuning of its own.
        let per = match dialect {
            Some(NoteDialect::Clap) => 3,
            Some(_) => 2,
            None => 1,
        };
        Self {
            dialect,
            notes,
            events: Vec::with_capacity(per * MOST_TOLD),
        }
    }

    pub(super) fn as_input(&self) -> InputEvents<'_> {
        InputEvents::from_buffer(self)
    }

    pub(super) fn clear(&mut self) {
        self.events.clear();
    }

    pub(super) fn reset(&mut self) {
        *self.notes = Notes::default();
    }

    fn release(&mut self, at: u32, key: u8, velocity: Velocity) {
        let id = std::mem::take(&mut self.notes.down[usize::from(key)]);
        match self.dialect {
            Some(NoteDialect::Clap) => {
                // The first release ends a key. A later one must not change a tail.
                if id != 0 {
                    let off = NoteOffEvent::new(at, address(key, id), velocity.share());
                    self.events.push(Message::Off(off));
                }
            }
            Some(_) => {
                let bytes = [0x80, key, velocity.to_7_bits()];
                self.events
                    .push(Message::Midi(MidiEvent::new(at, 0, bytes)));
            }
            None => {}
        }
    }

    pub(super) fn tell(&mut self, told: Told) -> Result<(), OutOfNumbers> {
        let at = told.at;
        match told.what {
            What::NoteOn {
                key,
                velocity,
                tuning,
            } if key < KEYS => {
                let Some(dialect) = self.dialect else {
                    return Ok(());
                };
                if dialect == NoteDialect::Clap && self.notes.last == LAST {
                    return Err(OutOfNumbers);
                }
                if self.notes.down[usize::from(key)] != 0 {
                    self.release(at, key, Velocity::NONE);
                }
                if dialect == NoteDialect::Clap {
                    self.notes.last += 1;
                    self.notes.down[usize::from(key)] = self.notes.last;
                    let note = address(key, self.notes.last);
                    let on = NoteOnEvent::new(at, note, velocity.share());
                    self.events.push(Message::On(on));
                    if tuning != Tuning::NONE {
                        let kind = NoteExpressionType::Tuning;
                        let tune = NoteExpressionEvent::new(at, note, kind, tuning.semitones());
                        self.events.push(Message::Tuning(tune));
                    }
                } else {
                    // Our one-channel fallback leaves out tuning.
                    // A velocity of zero would release the key.
                    self.notes.down[usize::from(key)] = 1;
                    let bytes = [0x90, key, velocity.to_7_bits().max(1)];
                    self.events
                        .push(Message::Midi(MidiEvent::new(at, 0, bytes)));
                }
            }
            What::NoteOff { key, velocity } if key < KEYS => self.release(at, key, velocity),
            What::NoteOn { .. } | What::NoteOff { .. } => {}
            What::Set { setting, value } => {
                if let Some(id) = ClapId::from_raw(setting) {
                    let all = Pckn::match_all();
                    let turn = ParamValueEvent::new(at, id, all, value);
                    self.events.push(Message::Value(turn));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(parts: i32) -> Told {
        Told {
            at: 0,
            what: What::NoteOn {
                key: 127,
                velocity: Velocity::FULL,
                tuning: Tuning::new(parts),
            },
        }
    }

    #[test]
    fn the_address_lasts_across_blocks_and_processing_restarts() {
        let native = Some(NoteDialect::Clap);
        let mut input = Input::new(native, Box::default());
        assert!(!input.notes.held());
        input.tell(on(i32::MIN)).unwrap();
        assert!(input.notes.held());
        let first = Pckn::new(0_u16, 0_u16, 127_u16, 1_u32);
        let second = Pckn::new(0_u16, 0_u16, 127_u16, 2_u32);
        let tune = |note, by| NoteExpressionEvent::new(0, note, NoteExpressionType::Tuning, by);
        let events = input.as_input();
        assert_eq!(events.len(), 2);
        assert_eq!(&events[0], &NoteOnEvent::new(0, first, 1.0));
        assert_eq!(&events[1], &tune(first, -64.0));

        // The same instance after processing has stopped and started again.
        let mut input = Input::new(native, input.notes);
        input.tell(on(i32::MAX)).unwrap();
        let events = input.as_input();
        assert_eq!(events.len(), 3);
        assert_eq!(&events[0], &NoteOffEvent::new(0, first, 0.0));
        assert_eq!(&events[1], &NoteOnEvent::new(0, second, 1.0));
        assert_eq!(&events[2], &tune(second, 63.999_999_970_197_68));

        input.clear();
        let release = Told {
            at: 63,
            what: What::off(127),
        };
        input.tell(release).unwrap();
        assert!(!input.notes.held());
        input.tell(release).unwrap();
        let events = input.as_input();
        assert_eq!(events.len(), 1);
        assert_eq!(&events[0], &NoteOffEvent::new(63, second, 0.0));
    }

    #[test]
    fn no_number_wraps_onto_a_tail() {
        let mut input = Input::new(Some(NoteDialect::Clap), Box::default());
        input.notes.last = 2_147_483_645;
        input.tell(on(0)).unwrap();
        let last = Pckn::new(0_u16, 0_u16, 127_u16, 2_147_483_646_u32);
        assert_eq!(&input.as_input()[0], &NoteOnEvent::new(0, last, 1.0));
        input.clear();
        input.tell(on(0)).unwrap_err();
        assert_eq!(input.as_input().len(), 0);
        // Only an actual plugin reset frees those voices.
        input.reset();
        input.tell(on(0)).unwrap();
        let first = Pckn::new(0_u16, 0_u16, 127_u16, 1_u32);
        assert_eq!(input.as_input().len(), 1);
        assert_eq!(&input.as_input()[0], &NoteOnEvent::new(0, first, 1.0));
    }

    #[test]
    fn a_full_block_of_replacements_never_grows_the_buffer() {
        for (dialect, per) in [
            (Some(NoteDialect::Clap), 3),
            (Some(NoteDialect::Midi), 2),
            (None, 1),
        ] {
            let mut input = Input::new(dialect, Box::default());
            input.tell(on(1)).unwrap();
            input.clear();
            let room = input.events.capacity();
            let message = if dialect.is_some() {
                on(1)
            } else {
                Told {
                    at: 0,
                    what: What::Set {
                        setting: 7,
                        value: 0.25,
                    },
                }
            };
            let touched = crate::allocation::heap(|| {
                for _ in 0..MOST_TOLD {
                    input.tell(message).unwrap();
                }
                assert_eq!(input.as_input().iter().count(), 4_480 * per);
            });
            assert_eq!(touched, (0, 0));
            assert_eq!(input.events.capacity(), room);
            assert_eq!(input.events.len(), 4_480 * per);
        }
    }
}
