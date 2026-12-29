//! One writer and any number of readers. Reading a slow input must never hold
//! up the output, and reading an old frame must never slow down the input.

use sound::Frame;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicU32, AtomicU64, Ordering},
};

use crate::{Reader, Shape, reader::Filter};

/// The last second or so of an input. Independent of what is being recorded.
#[derive(Clone)]
pub struct Live(Arc<Ring>);

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Live").field(&self.0.shape).finish()
    }
}

struct Ring {
    shape: Shape,
    filter: OnceLock<(u32, Arc<Filter>)>,
    samples: Box<[AtomicU32]>,
    /// The writer might already be reusing everything a turn before this.
    writing: AtomicU64,
    /// Odd only during publication of the four numbers below.
    turn: AtomicU64,
    first: AtomicU64,
    end: AtomicU64,
    nanos: AtomicU64,
    count: AtomicU64,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Stamp {
    /// First frame after the last gap, and first frame that hasn't come in yet.
    pub first: u64,
    pub end: u64,
    /// When that next frame is due.
    pub nanos: u64,
    pub count: u64,
}

impl Live {
    pub(crate) fn new(shape: Shape) -> Self {
        let length = shape.rate.max(1) as usize * usize::from(shape.channels.max(1));
        Self(Arc::new(Ring {
            shape,
            filter: OnceLock::new(),
            samples: (0..length).map(|_| AtomicU32::new(0)).collect(),
            writing: AtomicU64::default(),
            turn: AtomicU64::default(),
            first: AtomicU64::default(),
            end: AtomicU64::default(),
            nanos: AtomicU64::default(),
            count: AtomicU64::default(),
        }))
    }

    /// Prepare a reader away from the audio thread. Channels count from zero.
    /// A missing channel gives silence.
    #[must_use]
    pub fn reader(&self, first: u16, is_stereo: bool, output_rate: u32) -> Reader {
        Reader::new(self.clone(), self.0.shape, first, is_stereo, output_rate)
    }

    /// Readers on this output share the table, also across edits.
    pub(crate) fn filter(&self, output: u32) -> Arc<Filter> {
        let make = || Arc::new(Filter::new(self.0.shape.rate.max(1), output));
        let (for_rate, filter) = self.0.filter.get_or_init(|| (output, make()));
        if output == *for_rate {
            Arc::clone(filter)
        } else {
            make()
        }
    }

    /// Only the ear writes. Announce reuse before touching the first sample.
    pub(crate) fn write(&self, samples: &[f32], nanos: u64) {
        let ring = &self.0;
        let channels = usize::from(ring.shape.channels.max(1));
        let count = (samples.len() / channels) as u64;
        if count == 0 {
            return;
        }
        let rate = u64::from(ring.shape.rate.max(1));
        let start = ring.end.load(Ordering::Relaxed);
        let end = start + count;
        ring.writing.store(end, Ordering::Relaxed);
        let mut index = usize::try_from(start % rate).unwrap_or_default() * channels;
        for sample in &samples[..samples.len() / channels * channels] {
            let value = if sample.is_finite() { *sample } else { 0.0 };
            ring.samples[index].store(value.to_bits(), Ordering::Release);
            index += 1;
            if index == ring.samples.len() {
                index = 0;
            }
        }
        let turn = ring.turn.load(Ordering::Relaxed);
        ring.turn.store(turn.wrapping_add(1), Ordering::SeqCst);
        let gap = nanos.abs_diff(ring.nanos.load(Ordering::Relaxed));
        if gap > 3_000_000_000 / rate {
            ring.first.store(start, Ordering::SeqCst);
        }
        ring.count.store(count, Ordering::SeqCst);
        ring.end.store(end, Ordering::SeqCst);
        let due = nanos.saturating_add(count * 1_000_000_000 / rate);
        ring.nanos.store(due, Ordering::SeqCst);
        ring.turn.store(turn.wrapping_add(2), Ordering::SeqCst);
    }

    pub(crate) fn latest(&self) -> Option<Stamp> {
        let ring = &self.0;
        (0..4).find_map(|_| {
            let turn = ring.turn.load(Ordering::SeqCst);
            let stamp = Stamp {
                first: ring.first.load(Ordering::SeqCst),
                end: ring.end.load(Ordering::SeqCst),
                nanos: ring.nanos.load(Ordering::SeqCst),
                count: ring.count.load(Ordering::SeqCst),
            };
            (turn.is_multiple_of(2) && turn == ring.turn.load(Ordering::SeqCst)).then_some(stamp)
        })
    }

    /// The moment of the callback that came last, or zero if none has or if they come faster
    /// than anybody can look.
    pub(crate) fn last_came(&self) -> u64 {
        let rate = u64::from(self.0.shape.rate.max(1));
        self.latest().map_or(0, |stamp| {
            let lasts = stamp.count * 1_000_000_000 / rate;
            stamp.nanos.saturating_sub(lasts)
        })
    }

    /// The caller has checked the far end against the published stamp. If any
    /// sample came from a later turn its acquire sees the announcement above,
    /// so the test at the other end rejects the entire copy.
    pub(crate) fn read(&self, start: u64, sides: [usize; 2], out: &mut [Frame]) -> bool {
        let ring = &self.0;
        let channels = usize::from(ring.shape.channels);
        if sides[1] >= channels {
            return false;
        }
        let length = u64::from(ring.shape.rate.max(1));
        let mut index = usize::try_from(start % length).unwrap_or_default() * channels;
        for frame in out {
            *frame = sides
                .map(|side| f32::from_bits(ring.samples[index + side].load(Ordering::Acquire)));
            index += channels;
            if index == ring.samples.len() {
                index = 0;
            }
        }
        ring.writing.load(Ordering::Relaxed) <= start + length
    }
}
