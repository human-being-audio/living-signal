//! The way from the sound card to the disk. The end on the audio thread never allocates,
//! locks or waits. If nobody takes anything for ten seconds, what comes after that is lost,
//! and it can be seen from the moments how much that was.

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::Live;

/// A longer callback is split. Even the shortest gets a timestamp of its own.
const LONGEST: usize = 1024;
const SHORTEST: usize = 32;

/// Ten seconds on the way to disk, plus the second before a tape begins.
const ROOM: usize = 11;

/// What an input is like. It stays that way for as long as it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub rate: u32,
    /// At least one.
    pub channels: u16,
}

/// A slot for each sample, independent of how many arrive at a time.
/// The sender publishes a stretch through the channel after writing it.
/// The recorder gives it back only after the last read, in the same order.
struct Store {
    samples: Box<[AtomicU32]>,
    channels: usize,
    room: u64,
    returned: AtomicU64,
}

impl fmt::Debug for Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Store")
            .field("room", &self.room)
            .finish_non_exhaustive()
    }
}

impl Store {
    fn index(&self, frame: u64) -> usize {
        usize::try_from(frame % self.room).unwrap_or_default() * self.channels
    }
}

/// One input callback, or a part of it. The samples stay where they are.
#[derive(Debug)]
pub(crate) struct Came {
    store: Arc<Store>,
    first: u64,
    pub(crate) frames: usize,
    pub(crate) nanos: u64,
}

impl Came {
    /// An input can have fewer channels than it had when it was chosen.
    pub(crate) fn pair(&self, first: usize) -> impl Iterator<Item = [f32; 2]> + '_ {
        let channels = self.store.channels;
        let (before, after) = self.store.samples.split_at(self.store.index(self.first));
        let read = |sample: &AtomicU32| f32::from_bits(sample.load(Ordering::Relaxed));
        after
            .chunks_exact(channels)
            .chain(before.chunks_exact(channels))
            .take(self.frames)
            .map(move |frame| [0, 1].map(|side| frame.get(first + side).map_or(0.0, read)))
    }

    pub(crate) fn give_back(self) {
        self.store
            .returned
            .store(self.first + self.frames as u64, Ordering::Release);
    }
}

/// How loud each channel has been since anyone looked.
#[derive(Debug)]
pub struct Loudest(Box<[AtomicU32]>);

impl Loudest {
    /// Look, and begin again.
    #[must_use]
    pub fn take(&self) -> Vec<f32> {
        let take = |channel: &AtomicU32| f32::from_bits(channel.swap(0, Ordering::Relaxed));
        self.0.iter().map(take).collect()
    }
}

/// The end for the audio thread.
#[derive(Debug)]
pub struct Ear {
    shape: Shape,
    full: Producer<Came>,
    store: Arc<Store>,
    end: u64,
    loudest: Arc<Loudest>,
    live: Live,
}

/// The other end.
#[derive(Debug)]
pub struct Inlet {
    pub(crate) shape: Shape,
    pub(crate) full: Consumer<Came>,
    loudest: Arc<Loudest>,
    live: Live,
}

/// Both ends for an input.
#[must_use]
pub fn ear(shape: Shape) -> (Ear, Inlet) {
    let channels = usize::from(shape.channels.max(1));
    // At either end of the two spans a callback can straddle the boundary.
    let room = shape.rate as usize * ROOM + 2 * LONGEST;
    let store = Arc::new(Store {
        samples: (0..room * channels).map(|_| AtomicU32::new(0)).collect(),
        channels,
        room: room as u64,
        returned: AtomicU64::new(0),
    });
    let (full, filled) = RingBuffer::new(room.div_ceil(SHORTEST));
    let channels = (0..channels).map(|_| AtomicU32::new(0)).collect();
    let loudest = Arc::new(Loudest(channels));
    let live = Live::new(shape);
    let ear = Ear {
        live: live.clone(),
        shape,
        full,
        store,
        end: 0,
        loudest: Arc::clone(&loudest),
    };
    let inlet = Inlet {
        live,
        shape,
        full: filled,
        loudest,
    };
    (ear, inlet)
}

impl Ear {
    /// Take in what a callback has. The first frame of it was at the edge of the hardware
    /// at `nanos`, by a clock that whoever says what is heard uses too.
    pub fn hear(&mut self, samples: &[f32], nanos: u64) {
        self.live.write(samples, nanos);
        let channels = usize::from(self.shape.channels.max(1));
        for frame in samples.chunks_exact(channels) {
            for (loudest, sample) in self.loudest.0.iter().zip(frame) {
                // As whole numbers they are in the same order, and one that isn't a number
                // counts as none.
                let loud = if sample.is_finite() {
                    sample.abs()
                } else {
                    0.0
                };
                loudest.fetch_max(loud.to_bits(), Ordering::Relaxed);
            }
        }
        if self.full.is_abandoned() {
            return;
        }
        let rate = u64::from(self.shape.rate.max(1));
        for (block, part) in samples.chunks(LONGEST * channels).enumerate() {
            let frames = part.len() / channels;
            let end = self.end + frames as u64;
            if frames == 0 || end - self.store.returned.load(Ordering::Acquire) > self.store.room {
                break;
            }
            let (before, after) = self.store.samples.split_at(self.store.index(self.end));
            for (slot, sample) in after.iter().chain(before).zip(&part[..frames * channels]) {
                slot.store(sample.to_bits(), Ordering::Relaxed);
            }
            let offset = (block * LONGEST) as u64 * 1_000_000_000 / rate;
            let came = Came {
                store: Arc::clone(&self.store),
                first: self.end,
                frames,
                nanos: nanos.saturating_add(offset),
            };
            if self.full.push(came).is_err() {
                break;
            }
            self.end = end;
        }
    }
}

impl Inlet {
    /// Tap the same input for live playback, independently of the recorder.
    #[must_use]
    pub fn live(&self) -> Live {
        self.live.clone()
    }

    #[must_use]
    pub const fn shape(&self) -> Shape {
        self.shape
    }

    /// For whoever shows how loud it is.
    #[must_use]
    pub fn loudest(&self) -> Arc<Loudest> {
        Arc::clone(&self.loudest)
    }
}

#[cfg(test)]
mod tests {
    use super::{Shape, ear};

    #[test]
    fn ten_seconds_fit_while_the_recorder_still_has_the_second_before() {
        const RATE: u32 = 48_000;
        for size in [32, 64, 128, 256, 512, 1024] {
            for channels in [1_u16, 2] {
                let (mut card, mut inlet) = ear(Shape {
                    rate: RATE,
                    channels,
                });
                let frames = (11 * RATE).div_ceil(size) * size;
                for pass in [0, 1] {
                    let level = if pass == 0 { 0.25_f32 } else { -0.75 };
                    let input = vec![level; size as usize * usize::from(channels)];
                    let when =
                        |at: u32| u64::from(pass * frames + at) * 1_000_000_000 / u64::from(RATE);
                    for start in (0..frames).step_by(size as usize) {
                        card.hear(&input, when(start));
                    }
                    let mut kept = 0_u32;
                    while let Ok(some) = inlet.full.pop() {
                        assert_eq!(some.nanos, when(kept));
                        for pair in some.pair(0) {
                            assert_eq!(pair[0].to_bits(), level.to_bits());
                            let right = if channels == 1 { 0.0 } else { level };
                            assert_eq!(pair[1].to_bits(), right.to_bits());
                            kept += 1;
                        }
                        some.give_back();
                    }
                    assert_eq!(kept, frames, "{size} frames, {channels} channels");
                }
            }
        }
    }

    #[test]
    fn a_recorder_that_is_gone_cannot_leave_work_in_the_input_callback() {
        let (mut card, inlet) = ear(Shape {
            rate: 48_000,
            channels: 1,
        });
        let meter = inlet.loudest();
        card.hear(&[0.25; 32], 0);
        assert_eq!(card.end, 32);
        drop(inlet);
        // Once the recorder has closed, there is no point in writing its
        // copy. Monitoring and level measurement still have work to do.
        card.hear(&[0.75; 32], 666_667);
        assert_eq!(card.end, 32);
        assert_eq!(meter.take()[0].to_bits(), 0.75_f32.to_bits());
        assert_eq!(card.store.samples[32].load(super::Ordering::Relaxed), 0);
    }

    #[test]
    fn a_full_queue_preserves_what_the_recorder_already_has() {
        let (mut card, mut inlet) = ear(Shape {
            rate: 48_000,
            channels: 1,
        });
        // Fill twelve seconds without allowing any of it to go back.
        for block in 0..18_000_u16 {
            let nanos = u64::from(block) * 32 * 1_000_000_000 / 48_000;
            card.hear(&[f32::from(block); 32], nanos);
        }
        let mut got = 0_u16;
        while let Ok(some) = inlet.full.pop() {
            assert!(
                some.pair(0)
                    .all(|frame| frame[0].to_bits() == f32::from(got).to_bits())
            );
            some.give_back();
            got += 1;
        }
        assert!((16_500..18_000).contains(&got));
        card.hear(&[0.5; 32], 12_000_000_000);
        let next = inlet.full.pop().unwrap();
        assert_eq!(next.nanos, 12_000_000_000);
        assert!(
            next.pair(0)
                .all(|frame| frame[0].to_bits() == 0.5_f32.to_bits())
        );
    }
}
