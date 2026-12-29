//! How a song stops while its engine goes on.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

use timing::{Latency, Occurrence, RenderFrame};

use crate::processor::{Event, Payload};

/// It has not stopped yet.
const NOT_YET: i64 = i64::MAX;

/// When the song stops, for all devices to read. The side that is told only asks
/// for it. The side that plays chooses the frame, just before it plays, so that
/// it is never too late for anyone.
#[derive(Debug)]
pub(crate) struct Stop {
    is_asked: AtomicBool,
    /// Counted like the song, the way a device sees it.
    at: AtomicI64,
    first: RenderFrame,
    /// How far the earliest track is ahead of the others.
    early: Latency,
}

impl Stop {
    pub(crate) fn new(first: RenderFrame, early: Latency) -> Self {
        Self {
            is_asked: AtomicBool::new(false),
            at: AtomicI64::new(NOT_YET),
            first,
            early,
        }
    }

    pub(crate) fn ask(&self) {
        self.is_asked.store(true, Relaxed);
    }

    pub(crate) fn is_asked(&self) -> bool {
        self.is_asked.load(Relaxed)
    }

    /// Choose the frame if somebody has asked for it, just before `next` is
    /// played. An engine that has not played anything yet never rolls. `true` if
    /// it has been chosen now.
    pub(crate) fn settle(&self, next: RenderFrame) -> bool {
        let is_due = self.is_asked() && self.at.load(Relaxed) == NOT_YET;
        if is_due {
            let at = if next == self.first {
                i64::MIN
            } else {
                next.get().saturating_add(self.early.get().into())
            };
            self.at.store(at, Relaxed);
        }
        is_due
    }

    /// Whether any of the song was played before `next`, or will be.
    pub(crate) fn lets_roll(&self, next: RenderFrame) -> bool {
        match self.at.load(Relaxed) {
            i64::MIN => false,
            NOT_YET => !self.is_asked() || next > self.first,
            _ => true,
        }
    }

    /// The first moment of the song that isn't played any more.
    pub(crate) fn at(&self) -> Option<Occurrence> {
        let at = self.at.load(Relaxed);
        (at != NOT_YET).then_some(Occurrence::new(at))
    }
}

/// An event on its way to a device from outside.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sent {
    pub(crate) event: Event,
    /// It was sent before the song was asked to stop, and stops with it.
    pub(crate) is_of_song: bool,
    /// May have arrived after the other events for this frame.
    pub(crate) by_hand: bool,
}

/// What goes on until the song says otherwise, and has to end with it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Going {
    /// The keys that are down, one bit for each.
    keys: [u128; 2],
    has_sound: bool,
}

impl Going {
    /// Take in what happens.
    pub(crate) const fn follow(&mut self, payload: Payload, is_of_song: bool) {
        match payload {
            // One that goes down after the stop is no part of the song.
            Payload::NoteOn { key, .. } => self.put(key, is_of_song),
            Payload::NoteOff { key, .. } => self.put(key, false),
            Payload::Sound { .. } | Payload::Continue { .. } | Payload::Crossfade { .. } => {
                self.has_sound = is_of_song;
            }
            Payload::Silence => self.has_sound = false,
            Payload::Set { .. }
            | Payload::Gains { .. }
            | Payload::Motion { .. }
            | Payload::Grain { .. }
            | Payload::Pitch { .. }
            | Payload::Bend { .. } => {}
        }
    }

    const fn put(&mut self, key: u8, is_down: bool) {
        let (half, bit) = (&mut self.keys[(key >> 7) as usize], 1 << (key & 127));
        if is_down {
            *half |= bit;
        } else {
            *half &= !bit;
        }
    }

    /// All of it ends. Returns what a device has to be told for that.
    pub(crate) fn end(&mut self) -> impl Iterator<Item = Payload> + use<> {
        let Self {
            keys: [low, high],
            has_sound,
        } = std::mem::take(self);
        let down = (0..=u8::MAX).filter(move |key| {
            let half = if *key < 128 { low } else { high };
            half >> (key & 127) & 1 == 1
        });
        let silence = has_sound.then_some(Payload::Silence);
        down.map(Payload::off).chain(silence)
    }
}
