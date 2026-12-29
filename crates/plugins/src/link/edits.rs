//! What changed inside a piece. Published with the samples. The
//! host must be able to reject the entire list on one bad entry.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

use engine::{EDITS, Feedback, Gesture, Movement, Origin, Told, What};

use super::SLOTS;

#[repr(C)]
pub(super) struct Edits {
    count: AtomicU32,
    entries: [Entry; EDITS],
}

#[repr(C)]
struct Entry {
    at: AtomicU32,
    setting: AtomicU32,
    source: AtomicU32,
    part: AtomicU32,
    bits: AtomicU64,
}

impl Entry {
    fn write(&self, gesture: Gesture) {
        self.at.store(gesture.at, Relaxed);
        self.setting.store(gesture.setting, Relaxed);
        self.source.store(
            match gesture.origin {
                Origin::Process => 0,
                Origin::Flush => 1,
                Origin::Controller => 2,
            },
            Relaxed,
        );
        self.part.store(
            match gesture.movement {
                Movement::Begin => 0,
                Movement::Value(value) => {
                    self.bits.store(value.to_bits(), Relaxed);
                    1
                }
                Movement::End => 2,
            },
            Relaxed,
        );
    }

    fn read(&self) -> Option<Gesture> {
        let at = self.at.load(Relaxed);
        let setting = self.setting.load(Relaxed);
        let origin = match self.source.load(Relaxed) {
            0 => Origin::Process,
            1 => Origin::Flush,
            2 => Origin::Controller,
            _ => return None,
        };
        let movement = match self.part.load(Relaxed) {
            0 => Movement::Begin,
            1 => Movement::Value(f64::from_bits(self.bits.load(Relaxed))),
            2 => Movement::End,
            _ => return None,
        };
        Some(Gesture {
            at,
            setting,
            origin,
            movement,
        })
    }
}

impl Edits {
    pub(super) fn write(&self, reply: &Feedback) {
        let Some(events) = reply.events() else {
            self.count.store(u32::MAX, Relaxed);
            return;
        };
        for (slot, &gesture) in self.entries.iter().zip(events) {
            slot.write(gesture);
        }
        self.count
            .store(u32::try_from(events.len()).unwrap_or(u32::MAX), Relaxed);
    }

    pub(super) fn read(&self, reply: &mut Feedback, frames: u32) {
        let len = self.count.load(Relaxed) as usize;
        let Some(entries) = self.entries.get(..len) else {
            return reply.lose();
        };
        for entry in entries {
            if let Some(event) = entry
                .read()
                .filter(|event| event.valid(frames) && event.setting != u32::MAX)
            {
                reply.push(event);
            } else {
                return reply.lose();
            }
        }
    }
}

/// At a loop or tempo change several pieces may be sent together
/// before the host sees the first answer. For these alone keep back
/// any lane that has just given way to the editor. Thereafter the
/// player knows and can choose a precise frame to send it again.
pub(super) struct Pending([Vec<u32>; SLOTS as usize]);

impl Pending {
    pub(super) fn new() -> Self {
        Self(std::array::from_fn(|_| Vec::with_capacity(EDITS)))
    }

    pub(super) fn remember(&mut self, ticket: u32, reply: Option<&Feedback>) {
        let settings = &mut self.0[(ticket % SLOTS) as usize];
        settings.clear();
        let Some(events) = reply.and_then(Feedback::events) else {
            return;
        };
        for &event in events {
            if matches!(event.movement, Movement::Value(_)) {
                settings.push(event.setting);
            }
        }
        settings.sort_unstable();
    }

    pub(super) fn withhold(&self, ticket: u32, seen: u32, told: &mut Vec<Told>) {
        let ahead = ticket.wrapping_sub(seen).min(SLOTS - 1);
        for n in 1..=ahead {
            let held = &self.0[(ticket.wrapping_sub(n) % SLOTS) as usize];
            if !held.is_empty() {
                told.retain(|event| match event.what {
                    What::Set { setting, .. } => held.binary_search(&setting).is_err(),
                    _ => true,
                });
            }
        }
    }
}
