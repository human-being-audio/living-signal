//! Which notes an engine wants, and which strikes the device missed.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};

use touch::{KEYS, Tuning, Velocity};

use crate::{
    remote::{Told, What},
    shared::State,
};

fn pitch(what: What) -> Option<u8> {
    match what {
        What::NoteOn { key, .. } | What::NoteOff { key, .. } if key < KEYS => Some(key),
        _ => None,
    }
}

/// Indices in the keyboard keep strike order. Slot 128 is the
/// boundary between the newest and oldest key. Releasing even
/// the oldest of 128 keys changes just its two neighbours.
#[derive(Debug, Clone, Copy)]
struct Neighbours {
    before: u8,
    after: u8,
}

const EDGE: usize = KEYS as usize;
const EMPTY: Neighbours = Neighbours {
    before: KEYS,
    after: KEYS,
};

#[derive(Debug)]
struct Order([Neighbours; EDGE + 1]);

impl Order {
    fn release(&mut self, key: u8) {
        let Neighbours { before, after } = self.0[usize::from(key)];
        self.0[usize::from(before)].after = after;
        self.0[usize::from(after)].before = before;
    }

    fn strike(&mut self, key: u8) {
        let before = self.0[EDGE].before;
        self.0[usize::from(key)] = Neighbours {
            before,
            after: KEYS,
        };
        self.0[usize::from(before)].after = key;
        self.0[EDGE].before = key;
    }

    fn iter(&self) -> impl Iterator<Item = u8> {
        let mut key = self.0[EDGE].after;
        std::iter::from_fn(move || {
            if key == KEYS {
                return None;
            }
            let here = key;
            key = self.0[usize::from(here)].after;
            Some(here)
        })
        .take(EDGE)
    }
}

/// The last strike on each key, and the keys still held in strike order.
#[derive(Debug)]
pub(crate) struct Keys {
    pub(crate) down: u128,
    last: Box<[What; KEYS as usize]>,
    order: Box<Order>,
}

impl Keys {
    pub(crate) fn new() -> Self {
        Self {
            down: 0,
            last: Box::new([What::on(0); KEYS as usize]),
            order: Box::new(Order([EMPTY; EDGE + 1])),
        }
    }

    pub(crate) fn hear(&mut self, told: Told) {
        let Some(key) = pitch(told.what) else { return };
        let bit = 1 << key;
        if self.down & bit != 0 {
            self.order.release(key);
            self.down &= !bit;
        }
        if matches!(told.what, What::NoteOn { .. }) {
            // Each key can appear at most once.
            self.order.strike(key);
            self.down |= bit;
            self.last[usize::from(key)] = told.what;
        }
    }

    /// An edited score may give a held note a different velocity or tuning.
    /// It still ends as it began. Only a missed strike replaces it.
    pub(crate) fn put_right(&self, state: &State) -> impl Iterator<Item = Told> {
        let held = state.keys();
        let missed = state
            .missed
            .strikes()
            .fold(0_u128, |bits, (key, _)| bits | (1 << key));
        let ended = held & (!self.down | missed);
        let release = (0..KEYS)
            .filter(move |key| ended >> key & 1 != 0)
            .map(What::off);
        // Pick up older notes first, then the actual strikes from refused
        // requests, in their original order even if the score changed.
        let pickup = self
            .order
            .iter()
            .filter(move |key| (held | missed) >> key & 1 == 0);
        let pickup = pickup.map(|key| self.last[usize::from(key)]);
        let replay = state
            .missed
            .strikes()
            .filter_map(|(key, what)| (self.down >> key & 1 != 0).then_some(what));
        release
            .chain(pickup)
            .chain(replay)
            .map(|what| Told { at: 0, what })
    }
}

/// Only the engine that is heard writes these. Each strike fits one atomic
/// word with 8 bits for the key, 16 for velocity and 32 for tuning.
#[derive(Debug)]
pub(crate) struct Missed {
    count: AtomicU8,
    notes: Box<[AtomicU64]>,
}

impl Missed {
    pub(crate) fn new() -> Self {
        Self {
            count: AtomicU8::new(0),
            notes: (0..KEYS).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    pub(crate) fn clear(&self) {
        self.count.store(0, Relaxed);
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "each field has its own bits"
    )]
    fn strikes(&self) -> impl DoubleEndedIterator<Item = (u8, What)> {
        let count = usize::from(self.count.load(Relaxed));
        self.notes.iter().take(count).map(|note| {
            let word = note.load(Relaxed);
            let key = (word >> 48) as u8;
            let velocity = Velocity::new((word >> 32) as u16);
            let tuning = Tuning::new((word as u32).cast_signed());
            (
                key,
                What::NoteOn {
                    key,
                    velocity,
                    tuning,
                },
            )
        })
    }

    /// Work backwards through this request and any earlier refusals.
    /// Only the last gesture on each key counts, at most 128 strikes.
    pub(crate) fn refuse(&self, refused: &[Told]) {
        let earlier = self.strikes().map(|(_, what)| what);
        let latest = refused.iter().map(|told| told.what);
        let mut reverse = [0; KEYS as usize];
        let (mut seen, mut count) = (0_u128, 0_u8);
        for what in latest.rev().chain(earlier.rev()) {
            let Some(key) = pitch(what) else { continue };
            if seen >> key & 1 != 0 {
                continue;
            }
            seen |= 1 << key;
            if let What::NoteOn {
                velocity, tuning, ..
            } = what
            {
                reverse[usize::from(count)] = (u64::from(key) << 48)
                    | (u64::from(velocity.get()) << 32)
                    | u64::from(tuning.get().cast_unsigned());
                count += 1;
            }
        }
        let strikes = reverse[..usize::from(count)].iter().rev();
        for (note, &word) in self.notes.iter().zip(strikes) {
            note.store(word, Relaxed);
        }
        self.count.store(count, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_release_and_restrike_matches_a_list_in_time_order() {
        let mut keys = Keys::new();
        let empty = State::new();
        let mut expected = Vec::new();
        let mut hear = |key, pressed| {
            let what = if pressed {
                What::on(key)
            } else {
                What::off(key)
            };
            keys.hear(Told { at: 0, what });
            if key < 128 {
                expected.retain(|held| *held != What::on(key));
                if pressed {
                    expected.push(what);
                }
            }
            assert!(
                keys.put_right(&empty)
                    .map(|t| t.what)
                    .eq(expected.iter().copied())
            );
        };
        for key in 0..=255 {
            hear(key, true);
        }
        for round in 1..=32u8 {
            for step in 0..128u8 {
                let key = step.wrapping_mul(73).wrapping_add(round) % 128;
                hear(key, step % 3 != 1);
            }
        }
        for key in (0..=255).rev() {
            hear(key, false);
        }
        hear(127, true);
        hear(0, true);
    }
}
