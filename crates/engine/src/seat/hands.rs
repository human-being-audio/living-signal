//! A hand can arrive after the song's messages for this frame were
//! queued. Only exchange places belonging to the same key.

use touch::{Tuning, Velocity};

use super::{Event, Payload};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Strike {
    key: u8,
    down: bool,
    velocity: Velocity,
    tuning: Tuning,
}

impl Strike {
    fn of(event: &Event) -> Option<Self> {
        match event.payload {
            Payload::NoteOn {
                key,
                velocity,
                tuning,
            } => Some(Self {
                key,
                down: true,
                velocity,
                tuning,
            }),
            Payload::NoteOff { key, velocity } => Some(Self {
                key,
                down: false,
                velocity,
                tuning: Tuning::NONE,
            }),
            _ => None,
        }
    }

    const fn payload(self) -> Payload {
        if self.down {
            Payload::NoteOn {
                key: self.key,
                velocity: self.velocity,
                tuning: self.tuning,
            }
        } else {
            Payload::NoteOff {
                key: self.key,
                velocity: self.velocity,
            }
        }
    }
}

pub(super) struct Hands(Vec<Strike>);

impl Hands {
    pub(super) fn new(room: usize) -> Self {
        Self(Vec::with_capacity(room))
    }

    /// Same frame, same occurrence and same side of the stop.
    pub(super) fn order(&mut self, frame: &mut [Event]) {
        match frame {
            [] | [_] => (),
            [a, b] => {
                if let (Some(x), Some(y)) = (Strike::of(a), Strike::of(b))
                    && x.key == y.key
                    && x > y
                {
                    std::mem::swap(&mut a.payload, &mut b.payload);
                }
            }
            _ => self.chord(frame),
        }
    }

    fn chord(&mut self, frame: &mut [Event]) {
        let mut seen = [0_u128; 2];
        let mut repeated = false;
        self.0.clear();
        for note in frame.iter().filter_map(Strike::of) {
            let word = &mut seen[usize::from(note.key >> 7)];
            let bit = 1_u128 << (note.key & 127);
            repeated |= *word & bit != 0;
            *word |= bit;
            self.0.push(note);
        }
        if repeated {
            self.place(frame);
        }
    }

    /// At most one slot per incoming message. Sort in place, then
    /// consume each pitch's run in its original places in the chord.
    fn place(&mut self, frame: &mut [Event]) {
        self.0.sort_unstable();
        let mut next = [0_usize; 256];
        for (i, note) in self.0.iter().enumerate().rev() {
            next[usize::from(note.key)] = i;
        }
        for event in frame {
            if let Some(note) = Strike::of(event) {
                let i = &mut next[usize::from(note.key)];
                event.payload = self.0[*i].payload();
                *i += 1;
            }
        }
    }
}
