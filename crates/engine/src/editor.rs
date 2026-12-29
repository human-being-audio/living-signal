//! What a processor says its editor did, on the clock of the input
//! it just played. The audio thread is the sole writer of the inbox
//! and of each hold. The player reads it and sets the return frames.

use std::sync::atomic::{
    AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use crate::{SETTINGS, Told, What, turned::LastTold};

/// How many editor events can come back with one answer.
pub const EDITS: usize = 128;
const WAITING: usize = 1_024;

/// What establishes the time of a movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// An offset from the start of the piece.
    Process,
    /// First frame after an untimed change.
    Flush,
    /// First frame delivered to a separate processor.
    Controller,
}

/// One part of a gesture in a plugin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Movement {
    Begin,
    Value(f64),
    End,
}

/// An editor event in a piece the processor played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gesture {
    pub at: u32,
    pub setting: u32,
    pub origin: Origin,
    pub movement: Movement,
}

impl Gesture {
    /// A time the processor could have reported, and a usable number.
    #[must_use]
    pub fn valid(self, frames: u32) -> bool {
        self.at < frames
            && (self.origin == Origin::Process || self.at == 0)
            && !matches!(self.movement, Movement::Value(value) if !value.is_finite())
    }
}

/// Filled once per piece, without growing. A partial account of a
/// gesture is not safe to play back.
#[derive(Debug)]
pub struct Feedback {
    events: Vec<Gesture>,
    lost: bool,
}

impl Default for Feedback {
    fn default() -> Self {
        Self {
            events: Vec::with_capacity(EDITS),
            lost: false,
        }
    }
}

impl Feedback {
    pub fn clear(&mut self) {
        self.events.clear();
        self.lost = false;
    }

    pub const fn lose(&mut self) {
        self.lost = true;
    }

    pub fn push(&mut self, event: Gesture) {
        if self.events.len() == EDITS || self.events.last().is_some_and(|last| last.at > event.at) {
            self.lose();
        } else {
            self.events.push(event);
        }
    }

    #[must_use]
    pub fn events(&self) -> Option<&[Gesture]> {
        (!self.lost).then_some(self.events.as_slice())
    }
}

/// At the processor's input, already adjusted for latency and nudge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Performed {
    pub frame: i64,
    pub setting: u32,
    pub origin: Origin,
    pub movement: Movement,
    /// Only this turn can give the setting back.
    number: u64,
}

#[derive(Debug, Default)]
struct Entry {
    frame: AtomicI64,
    setting: AtomicU32,
    kind: AtomicU32,
    value: AtomicU64,
    number: AtomicU64,
}

impl Entry {
    fn write(&self, event: Performed) {
        self.frame.store(event.frame, Relaxed);
        self.setting.store(event.setting, Relaxed);
        self.number.store(event.number, Relaxed);
        let source = match event.origin {
            Origin::Process => 0,
            Origin::Flush => 3,
            Origin::Controller => 6,
        };
        let part = match event.movement {
            Movement::Begin => 0,
            Movement::Value(value) => {
                self.value.store(value.to_bits(), Relaxed);
                1
            }
            Movement::End => 2,
        };
        self.kind.store(source + part, Relaxed);
    }

    fn read(&self) -> Performed {
        let kind = self.kind.load(Relaxed);
        let origin = match kind / 3 {
            0 => Origin::Process,
            1 => Origin::Flush,
            _ => Origin::Controller,
        };
        let movement = match kind % 3 {
            0 => Movement::Begin,
            1 => Movement::Value(f64::from_bits(self.value.load(Relaxed))),
            _ => Movement::End,
        };
        Performed {
            origin,
            movement,
            frame: self.frame.load(Relaxed),
            setting: self.setting.load(Relaxed),
            number: self.number.load(Relaxed),
        }
    }
}

/// The editor owns it until the player knows what it has done and
/// can schedule the next change in every rig. A later value has its
/// own number. Returning the earlier one cannot release it.
#[derive(Debug, Default)]
struct Hold {
    down: AtomicBool,
    setting: AtomicU32,
    value: AtomicU64,
    number: AtomicU64,
    returned: AtomicU64,
    from: AtomicI64,
}

impl Hold {
    fn active(&self, at: i64) -> bool {
        self.returned.load(Acquire) != self.number.load(Relaxed) || at < self.from.load(Relaxed)
    }
}

#[derive(Debug)]
pub(crate) struct Inbox {
    queue: Box<[Entry]>,
    read: AtomicUsize,
    written: AtomicUsize,
    serial: AtomicU64,
    lost: AtomicBool,
    holds: Box<[Hold]>,
    used: AtomicUsize,
}

impl Inbox {
    pub(crate) fn new() -> Self {
        Self {
            queue: (0..WAITING).map(|_| Entry::default()).collect(),
            read: AtomicUsize::new(0),
            written: AtomicUsize::new(0),
            serial: AtomicU64::new(1),
            lost: AtomicBool::new(false),
            holds: (0..SETTINGS).map(|_| Hold::default()).collect(),
            used: AtomicUsize::new(0),
        }
    }

    pub(crate) fn begin(&self) {
        self.used.store(0, Release);
        self.read.store(self.written.load(Relaxed), Release);
        self.lost.store(false, Release);
    }

    fn lose(&self) {
        self.used.store(0, Release);
        self.read.store(self.written.load(Relaxed), Release);
        self.lost.store(true, Release);
    }

    fn holds(&self) -> &[Hold] {
        &self.holds[..self.used.load(Acquire)]
    }

    fn hold(&self, event: Performed, value: f64) -> bool {
        let used = self.holds();
        let same = used
            .iter()
            .find(|hold| hold.setting.load(Relaxed) == event.setting);
        let free = || {
            used.iter()
                .find(|hold| !hold.down.load(Relaxed) && !hold.active(event.frame))
        };
        let hold = if let Some(hold) = same.or_else(free) {
            hold
        } else if let Some(next) = self.holds.get(used.len()) {
            self.used.store(used.len() + 1, Release);
            next
        } else {
            return false;
        };
        hold.down.store(true, Relaxed);
        hold.setting.store(event.setting, Relaxed);
        hold.value.store(value.to_bits(), Relaxed);
        hold.number.store(event.number, Release);
        true
    }

    /// Even a single missed reply may contain the only lift.
    pub(crate) fn missed(&self) {
        if self.holds().iter().any(|hold| hold.down.load(Relaxed)) {
            self.lose();
        }
    }

    pub(crate) fn receive(&self, from: i64, frames: usize, reply: &Feedback, sent: &LastTold) {
        let Some(events) = reply.events() else {
            return self.lose();
        };
        if events.is_empty() || self.lost.load(Acquire) {
            return;
        }
        let mut next = self.written.load(Relaxed);
        let count = next.wrapping_sub(self.read.load(Acquire));
        if count > WAITING - events.len() {
            return self.lose();
        }
        let frames = u32::try_from(frames).unwrap_or(0);
        for &event in events {
            if !event.valid(frames) {
                return self.lose();
            }
            let Some(frame) = from.checked_add(i64::from(event.at)) else {
                return self.lose();
            };
            let number = self.serial.fetch_add(1, Relaxed);
            let Gesture {
                setting,
                origin,
                movement,
                ..
            } = event;
            let played = Performed {
                frame,
                setting,
                origin,
                movement,
                number,
            };
            if let Movement::Value(value) = movement {
                if !self.hold(played, value) {
                    return self.lose();
                }
                sent.note(Told {
                    at: 0,
                    what: What::Set { setting, value },
                });
            }
            if movement == Movement::End
                && let Some(hold) = self
                    .holds()
                    .iter()
                    .find(|h| h.setting.load(Relaxed) == setting)
            {
                hold.down.store(false, Relaxed);
            }
            self.queue[next % WAITING].write(played);
            next = next.wrapping_add(1);
        }
        self.written.store(next, Release);
    }

    /// Keep repairs separate so that a refusal still counts the
    /// original events alone.
    pub(crate) fn filter(&self, from: i64, list: &mut Vec<Told>, repairs: usize) -> usize {
        let holds = self.holds();
        if holds.is_empty() {
            return repairs;
        }
        let mut index = 0;
        let mut kept = 0;
        list.retain(|event| {
            let send = match event.what {
                What::Set { setting, value } => !holds.iter().any(|hold| {
                    let at = from.saturating_add(i64::from(event.at));
                    hold.setting.load(Relaxed) == setting
                        && (hold.active(at)
                            || (at == hold.from.load(Relaxed)
                                && value.to_bits() == hold.value.load(Relaxed)))
                }),
                _ => true,
            };
            kept += usize::from(send && index < repairs);
            index += 1;
            send
        });
        kept
    }

    pub(crate) fn permit(&self, event: Performed, from: i64) {
        let same = |h: &&Hold| h.number.load(Acquire) == event.number;
        if let Some(hold) = self.holds().iter().find(same) {
            hold.from.store(from, Relaxed);
            hold.returned.store(event.number, Release);
        }
    }

    pub(crate) fn collect(&self, into: &mut Vec<Performed>) -> bool {
        if self.lost.swap(false, Acquire) {
            return false;
        }
        let first = self.read.load(Acquire);
        let end = self.written.load(Acquire);
        let count = end.wrapping_sub(first);
        if count == 0 {
            return true;
        }
        if count > WAITING {
            return false;
        }
        let keep = into.len();
        into.extend((0..count).map(|i| self.queue[first.wrapping_add(i) % WAITING].read()));
        // A new run could have started during the copy.
        if self
            .read
            .compare_exchange(first, end, Release, Relaxed)
            .is_err()
        {
            into.truncate(keep);
            return false;
        }
        true
    }
}
