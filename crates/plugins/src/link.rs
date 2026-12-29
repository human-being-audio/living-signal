mod edits;

use std::{
    array, fmt, io,
    sync::atomic::{
        AtomicBool, AtomicU32, AtomicU64,
        Ordering::{Acquire, Relaxed, Release},
    },
    time::{Duration, Instant},
};

use engine::{
    AudioPorts, EXTRA_PAIRS, Feedback, Frame, MOST_TOLD, Piece, Place, Remote, Told, What,
};
use timing::{Latency, Meter};
use touch::{KEYS, Tuning, Velocity};

use crate::system::{Memory, Shared, sleep, wake};

/// The most frames that can be asked for at once.
pub const LONGEST: usize = 1_024;

/// How many pieces can wait for an answer. A buffer is cut where the song jumps,
/// so there can be a few for one.
const SLOTS: u32 = 8;

/// How long to wait at a time for somebody who may be gone.
const GLANCE: Duration = Duration::from_millis(50);

/// Everything that both processes see. The other side can put anything here at
/// any time, so a number is checked every time it is used.
#[repr(C)]
struct Wire {
    /// How many pieces have been asked for, and how many are done. They start
    /// over after four thousand million, which only takes a different number.
    asked: AtomicU32,
    answered: AtomicU32,
    slots: [Slot; SLOTS as usize],
}

type Pair = [[AtomicU32; LONGEST]; 2];

#[repr(C)]
struct Slot {
    seen: AtomicU32,
    edits: edits::Edits,
    frames: AtomicU32,
    events: AtomicU32,
    /// 1 if it starts over, and 2 if the song plays.
    flags: AtomicU32,
    bars: AtomicU32,
    /// The upper number of the time signature, and 256 times the lower one.
    meter: AtomicU32,
    steady: AtomicU64,
    /// Numbers with a fraction, as bits.
    speed: AtomicU64,
    speed_change: AtomicU64,
    beat: AtomicU64,
    bar: AtomicU64,
    seconds: AtomicU64,
    told: [Entry; MOST_TOLD],
    heard: Pair,
    said: Pair,
    /// How it went. 1 if the plugin can be left alone after this, and 2 if it failed,
    /// so that nothing in `said` means anything.
    went: AtomicU32,
    // Only the connected pairs of these pages are touched.
    keys: [Pair; EXTRA_PAIRS],
    outputs: [Pair; EXTRA_PAIRS],
}

#[repr(C)]
struct Entry {
    at: AtomicU32,
    kind: AtomicU32,
    /// A key, or a setting.
    number: AtomicU32,
    /// Of a note, in 16 bits.
    velocity: AtomicU32,
    /// How far a note is from its key, as a whole number with its sign. For a
    /// setting it is a number with a fraction, as bits.
    value: AtomicU64,
}

#[expect(unsafe_code, reason = "it promises what its fields are")]
// SAFETY: it has nothing but atomic integers in it.
unsafe impl Shared for Wire {}

const STARTS_OVER: u32 = 1;
const PLAYS: u32 = 2;

const RESTS: u32 = 1;
const FAILED: u32 = 2;

impl Entry {
    fn write(&self, told: Told) {
        let (kind, number, velocity, value) = match told.what {
            What::NoteOn {
                key,
                velocity,
                tuning,
            } => {
                let parts = i64::from(tuning.get()).cast_unsigned();
                (0, key.into(), velocity, parts)
            }
            What::NoteOff { key, velocity } => (1, key.into(), velocity, 0),
            What::Set { setting, value } => (2, setting, Velocity::NONE, value.to_bits()),
        };
        self.at.store(told.at, Relaxed);
        self.kind.store(kind, Relaxed);
        self.number.store(number, Relaxed);
        self.velocity.store(velocity.get().into(), Relaxed);
        self.value.store(value, Relaxed);
    }

    /// `None` if it makes no sense.
    fn read(&self) -> Option<Told> {
        let number = self.number.load(Relaxed);
        let value = self.value.load(Relaxed);
        let key = || u8::try_from(number).ok().filter(|&key| key < KEYS);
        let velocity = || {
            let velocity = u16::try_from(self.velocity.load(Relaxed));
            velocity.ok().map(Velocity::new)
        };
        let what = match self.kind.load(Relaxed) {
            0 => What::NoteOn {
                key: key()?,
                velocity: velocity()?,
                tuning: Tuning::new(i32::try_from(value.cast_signed()).ok()?),
            },
            1 => What::NoteOff {
                key: key()?,
                velocity: velocity()?,
            },
            2 => What::Set {
                setting: number,
                value: f64::from_bits(value),
            },
            _ => return None,
        };
        let at = self.at.load(Relaxed);
        Some(Told { at, what })
    }
}

/// The next ticket still has 32 bits on the wire. Only the host
/// needs to know when the control thread is restoring a plugin.
const RESTORING: u64 = 1 << 32;
const OVER: u64 = 1 << 33;

/// Our end. Asking and answering is for one thread at a time.
pub struct Link {
    wire: Memory<Wire>,
    ports: AudioPorts,
    extra: [usize; 2],
    /// In frames. It can change while the plugin runs.
    latency: AtomicU32,
    /// Published pieces plus the restore and stop flags. Never trust the wire for this.
    asked: AtomicU64,
    /// Answers the host has already seen when asking.
    seen: AtomicU32,
    /// It was too late once, so it is not waited for until it has caught up.
    late: AtomicBool,
    /// How often it was.
    missed: AtomicU32,
    /// It said with its last answer that it can be left alone.
    rests: AtomicBool,
}

impl fmt::Debug for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Link")
            .field("latency", &self.latency)
            .field("asked", &self.asked)
            .field("late", &self.late)
            .field("missed", &self.missed)
            .finish_non_exhaustive()
    }
}

impl Link {
    /// # Errors
    /// The system has no memory to share.
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            wire: Memory::new()?,
            ports: AudioPorts::default(),
            extra: [0, 0],
            latency: AtomicU32::new(0),
            asked: AtomicU64::new(0),
            seen: AtomicU32::new(0),
            late: AtomicBool::new(false),
            missed: AtomicU32::new(0),
            rests: AtomicBool::new(false),
        })
    }

    /// What the other process opens it by.
    pub(crate) fn name(&self) -> Option<&str> {
        self.wire.name()
    }

    pub(crate) fn connect(&mut self, ports: AudioPorts) {
        self.extra = ports.extra();
        self.ports = ports;
    }

    /// The other process has opened it, and knows how late it is.
    pub(crate) fn settle(&mut self, latency: Latency) {
        self.wire.hide();
        self.delay(latency);
    }

    /// From now on it is this late.
    pub(crate) fn delay(&self, latency: Latency) {
        self.latency.store(latency.get(), Relaxed);
    }

    /// The plugin has stopped for good, so nobody has to wait for it any more. An export
    /// would, for as long as a slow one may take.
    pub fn give_up(&self) {
        // The same compare-and-exchange that starts a piece must
        // observe this, even if a restore is unwinding at the time.
        self.asked.fetch_or(OVER, Release);
    }

    /// Whether it was too late, and still hasn't done what it was asked for.
    #[must_use]
    pub fn is_stuck(&self) -> bool {
        self.late.load(Relaxed) && self.behind() > 0
    }

    /// How often it didn't answer in time.
    #[must_use]
    pub fn missed(&self) -> u32 {
        self.missed.load(Relaxed)
    }

    /// Either publish the next block or start a restore, never both.
    /// Every accepted block has to be finished first.
    pub(crate) fn pause(&self) -> bool {
        let ticket = self.asked.load(Relaxed);
        ticket == u64::from(self.wire.answered.load(Acquire))
            && self
                .asked
                .compare_exchange(ticket, ticket | RESTORING, Acquire, Relaxed)
                .is_ok()
    }

    pub(crate) fn resume(&self) {
        if self.asked.load(Relaxed) & RESTORING != 0 {
            self.asked.fetch_and(!RESTORING, Release);
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "ignore the host-only flag above the ticket"
    )]
    fn behind(&self) -> u32 {
        let answered = self.wire.answered.load(Acquire);
        (self.asked.load(Relaxed) as u32).wrapping_sub(answered)
    }

    fn slot(&self, ticket: u32) -> &Slot {
        &self.wire.slots[(ticket % SLOTS) as usize]
    }
}

impl Remote for Link {
    fn latency(&self) -> Latency {
        Latency::new(self.latency.load(Relaxed))
    }

    fn ports(&self) -> &AudioPorts {
        &self.ports
    }

    fn ask(&self, piece: &Piece, heard: &[Frame], told: &[Told]) -> Option<u32> {
        self.ask_all(piece, &[heard], told)
    }

    fn ask_all(&self, piece: &Piece, pairs: &[&[Frame]], told: &[Told]) -> Option<u32> {
        let [heard, keys @ ..] = pairs else {
            return None;
        };
        if keys.len() != self.extra[0] || keys.iter().any(|input| input.len() != heard.len()) {
            return None;
        }
        let behind = self.behind();
        if self.late.load(Relaxed) {
            if behind > 0 {
                return None;
            }
            self.late.store(false, Relaxed);
        }
        if behind >= SLOTS || heard.len() > LONGEST || told.len() > MOST_TOLD {
            return None;
        }
        let ticket = u32::try_from(self.asked.load(Relaxed)).ok()?;
        let slot = self.slot(ticket);
        let count = |count| u32::try_from(count).unwrap_or(0);
        slot.frames.store(count(heard.len()), Relaxed);
        slot.seen.store(self.seen.load(Relaxed), Relaxed);
        slot.events.store(count(told.len()), Relaxed);
        let mut flags = if piece.starts_over { STARTS_OVER } else { 0 };
        let place = piece.place.unwrap_or_default();
        if piece.place.is_some() {
            flags |= PLAYS;
        }
        slot.flags.store(flags, Relaxed);
        slot.bars.store(place.bars.cast_unsigned(), Relaxed);
        slot.steady.store(piece.steady, Relaxed);
        let [beats, unit] = [piece.meter.beats(), piece.meter.unit()].map(u32::from);
        slot.meter.store(unit << 8 | beats, Relaxed);
        for (number, wire) in [
            (piece.speed, &slot.speed),
            (piece.speed_change, &slot.speed_change),
            (place.beat, &slot.beat),
            (place.bar, &slot.bar),
            (place.seconds, &slot.seconds),
        ] {
            wire.store(number.to_bits(), Relaxed);
        }
        for (entry, told) in slot.told.iter().zip(told) {
            entry.write(*told);
        }
        let wires = std::iter::once(&slot.heard).chain(&slot.keys);
        for (pair, [left, right]) in pairs.iter().zip(wires) {
            for ((frame, left), right) in pair.iter().zip(left).zip(right) {
                left.store(frame[0].to_bits(), Relaxed);
                right.store(frame[1].to_bits(), Relaxed);
            }
        }
        let asked = ticket.wrapping_add(1);
        // The control thread may have taken the processor while the
        // slot was filled. A refused piece is never visible to the worker.
        self.asked
            .compare_exchange(u64::from(ticket), u64::from(asked), Acquire, Relaxed)
            .ok()?;
        self.wire.asked.store(asked, Release);
        wake(&self.wire.asked);
        Some(ticket)
    }

    fn answer(&self, ticket: u32, out: &mut [Frame], patience: Duration) -> bool {
        self.seen.store(ticket.wrapping_add(1), Relaxed);
        // How far it is past the ticket. Anything else is still to come, or is
        // nonsense.
        let is_done = |answered: u32| (1..=SLOTS).contains(&answered.wrapping_sub(ticket));
        let began = Instant::now();
        let done = loop {
            let left = patience.saturating_sub(began.elapsed());
            if until(&self.wire.answered, is_done, left.min(GLANCE)) {
                break true;
            }
            if left <= GLANCE || self.asked.load(Relaxed) & OVER != 0 {
                break false;
            }
        };
        if !done {
            self.late.store(true, Relaxed);
            self.rests.store(false, Relaxed);
            let missed = self.missed.load(Relaxed);
            self.missed.store(missed.saturating_add(1), Relaxed);
            return false;
        }
        let slot = self.slot(ticket);
        let went = slot.went.load(Relaxed);
        self.rests.store(went == RESTS, Relaxed);
        if went == FAILED || slot.frames.load(Relaxed) as usize != out.len() || out.len() > LONGEST
        {
            return false;
        }
        read_pair(&slot.said, out);
        true
    }

    fn extra(&self, ticket: u32, index: usize, out: &mut [Frame]) -> bool {
        let slot = self.slot(ticket);
        if index >= self.extra[1]
            || self.seen.load(Relaxed) != ticket.wrapping_add(1)
            || slot.frames.load(Relaxed) as usize != out.len()
            || out.len() > LONGEST
            || slot.went.load(Relaxed) == FAILED
            || self.late.load(Relaxed)
        {
            return false;
        }
        read_pair(&slot.outputs[index], out);
        true
    }

    fn gestures(&self, ticket: u32, reply: &mut Feedback) {
        let slot = self.slot(ticket);
        slot.edits.read(reply, slot.frames.load(Relaxed));
    }

    fn rests(&self) -> bool {
        self.rests.load(Relaxed)
    }
}

fn read_pair([left, right]: &Pair, out: &mut [Frame]) {
    for ((frame, left), right) in out.iter_mut().zip(left).zip(right) {
        *frame = [left, right].map(|side| f32::from_bits(side.load(Relaxed)));
    }
}

/// Wait until a word is what it should be, but no longer than this.
fn until(word: &AtomicU32, wanted: impl Fn(u32) -> bool, longest: Duration) -> bool {
    let mut now = word.load(Acquire);
    if wanted(now) {
        return true;
    }
    let began = Instant::now();
    while let Some(left) = longest.checked_sub(began.elapsed()) {
        if left.is_zero() {
            break;
        }
        sleep(word, now, left);
        now = word.load(Acquire);
        if wanted(now) {
            return true;
        }
    }
    false
}

/// The plugin's end.
pub struct Work {
    pending: edits::Pending,
    wire: Memory<Wire>,
    done: u32,
}

impl fmt::Debug for Work {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Work")
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

/// Room for one piece at a time, so that nothing is allocated while it plays.
#[derive(Debug)]
pub struct Block {
    pub edits: Feedback,
    pub heard: [Vec<f32>; 2],
    pub said: [Vec<f32>; 2],
    pub keys: Vec<[Vec<f32>; 2]>,
    pub outputs: Vec<[Vec<f32>; 2]>,
    pub told: Vec<Told>,
    /// Whether the plugin can be left alone from here on, until it hears something
    /// or is told something.
    pub rests: bool,
    /// The plugin could not do it. That is no silence, and nobody uses what is in
    /// `said`.
    pub failed: bool,
}

impl Default for Block {
    fn default() -> Self {
        Self {
            edits: Feedback::default(),
            keys: vec![],
            outputs: vec![],
            heard: array::from_fn(|_| vec![0.0; LONGEST]),
            said: array::from_fn(|_| vec![0.0; LONGEST]),
            told: Vec::with_capacity(MOST_TOLD),
            rests: false,
            failed: false,
        }
    }
}

impl Block {
    /// Storage is made once, before the first piece is requested.
    #[must_use]
    pub fn for_ports(ports: &AudioPorts) -> Self {
        let [inputs, outputs] = ports.extra();
        let pair = |_: usize| array::from_fn(|_| vec![0.0; LONGEST]);
        Self {
            keys: (0..inputs).map(pair).collect(),
            outputs: (0..outputs).map(pair).collect(),
            ..Self::default()
        }
    }
}

/// What there is to do.
#[derive(Clone, Copy, Debug)]
pub struct Job {
    pub frames: usize,
    pub piece: Piece,
}

impl Work {
    /// # Errors
    /// There is no such memory.
    pub fn open(name: &str) -> io::Result<Self> {
        let wire = Memory::open(name)?;
        Ok(Self {
            wire,
            done: 0,
            pending: edits::Pending::new(),
        })
    }

    /// Wait for something to do, but no longer than this.
    pub fn next(&self, block: &mut Block, longest: Duration) -> Option<Job> {
        let done = self.done;
        if !until(&self.wire.asked, |asked| asked != done, longest) {
            return None;
        }
        let slot = &self.wire.slots[(done % SLOTS) as usize];
        let frames = (slot.frames.load(Relaxed) as usize).min(LONGEST);
        let events = (slot.events.load(Relaxed) as usize).min(MOST_TOLD);
        let pairs = std::iter::once(&mut block.heard).chain(&mut block.keys);
        let wires = std::iter::once(&slot.heard).chain(&slot.keys);
        for (pair, wire) in pairs.zip(wires) {
            for (side, wire) in pair.iter_mut().zip(wire) {
                for (sample, wire) in side[..frames].iter_mut().zip(wire) {
                    *sample = f32::from_bits(wire.load(Relaxed));
                }
            }
        }
        block.failed = false;
        block.edits.clear();
        block.told.clear();
        let told = slot.told[..events].iter().filter_map(Entry::read);
        let mut last = 0;
        for mut told in told {
            // A plugin may fall over anything out of order or out of the block.
            told.at = told.at.max(last);
            if told.at as usize >= frames {
                break;
            }
            last = told.at;
            block.told.push(told);
        }
        let number = |bits: &AtomicU64| f64::from_bits(bits.load(Relaxed));
        let flags = slot.flags.load(Relaxed);
        if flags & STARTS_OVER == 0 {
            self.pending
                .withhold(done, slot.seen.load(Relaxed), &mut block.told);
        }
        let place = Place {
            beat: number(&slot.beat),
            bar: number(&slot.bar),
            bars: slot.bars.load(Relaxed).cast_signed(),
            seconds: number(&slot.seconds),
        };
        let [beats, unit, ..] = slot.meter.load(Relaxed).to_le_bytes();
        let piece = Piece {
            steady: slot.steady.load(Relaxed),
            starts_over: flags & STARTS_OVER != 0,
            place: (flags & PLAYS != 0).then_some(place),
            speed: number(&slot.speed),
            speed_change: number(&slot.speed_change),
            meter: Meter::new(beats, unit).unwrap_or_default(),
        };
        Some(Job { frames, piece })
    }

    /// Hand in what [`Block::said`] holds now.
    pub fn done(&mut self, job: Job, block: &Block) {
        let slot = &self.wire.slots[(self.done % SLOTS) as usize];
        let pairs = std::iter::once(&block.said).chain(&block.outputs);
        let wires = std::iter::once(&slot.said).chain(&slot.outputs);
        for (pair, wire) in pairs.zip(wires) {
            for (side, wire) in pair.iter().zip(wire) {
                for (sample, wire) in side[..job.frames].iter().zip(wire) {
                    wire.store(sample.to_bits(), Relaxed);
                }
            }
        }
        slot.edits.write(&block.edits);
        self.pending
            .remember(self.done, (!block.failed).then_some(&block.edits));
        let went = match block {
            Block { failed: true, .. } => FAILED,
            Block { rests: true, .. } => RESTS,
            Block { .. } => 0,
        };
        slot.went.store(went, Relaxed);
        self.done = self.done.wrapping_add(1);
        self.wire.answered.store(self.done, Release);
        wake(&self.wire.answered);
    }
}

#[cfg(all(test, unix))]
mod tests;
