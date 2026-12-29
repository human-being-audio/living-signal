//! The last moment of a sound as it is, for whoever wants to take it apart.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use engine::Frame;

/// How many frames it holds. At 48 kHz that is a twelfth of a second.
pub const MOMENT: usize = 4_096;

/// Both sides of the last frames of one strip, added up. One thread writes, others read,
/// and nobody waits. Whoever reads while it is written gets a few frames of the next
/// moment, which can't be seen.
#[derive(Debug)]
pub struct Ear {
    ring: Box<[AtomicU32]>,
    next: AtomicUsize,
    /// The number of the strip that it listens to.
    strip: AtomicUsize,
}

impl Default for Ear {
    fn default() -> Self {
        Self {
            ring: (0..MOMENT).map(|_| AtomicU32::new(0)).collect(),
            next: AtomicUsize::new(0),
            strip: AtomicUsize::new(usize::MAX),
        }
    }
}

impl Ear {
    /// Listen to a strip from now on, or to none.
    pub(crate) fn listen_to(&self, strip: Option<usize>) {
        self.strip.store(strip.unwrap_or(usize::MAX), Relaxed);
    }

    pub(crate) fn hear(&self, strip: usize, sound: &[Frame]) {
        if self.strip.load(Relaxed) != strip {
            return;
        }
        let mut next = self.next.load(Relaxed);
        for [left, right] in sound {
            let both = f32::midpoint(*left, *right);
            self.ring[next % MOMENT].store(both.to_bits(), Relaxed);
            next = next.wrapping_add(1);
        }
        self.next.store(next, Relaxed);
    }

    /// The last moment, oldest first.
    #[must_use]
    pub fn moment(&self) -> Vec<f32> {
        let next = self.next.load(Relaxed);
        let all = (0..MOMENT).map(|at| &self.ring[next.wrapping_add(at) % MOMENT]);
        all.map(|side| f32::from_bits(side.load(Relaxed))).collect()
    }
}
