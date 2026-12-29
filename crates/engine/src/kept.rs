//! A device of our own that plays straight on while others around it change.
//!
//! It is made once. Every engine that has it has a [`Held`] in its place, and it works for
//! the one that is heard. That one writes down what it says for as long as another one
//! needs to hear the same, so nothing is worked out twice and nothing is skipped.

mod slot;

use slot::Slot;
use std::{
    fmt,
    sync::{
        Arc,
        atomic::{
            AtomicBool, AtomicI64,
            Ordering::{Acquire, Relaxed, Release},
        },
    },
};

use timing::Occurrence;

use crate::{
    halves::{REPAIRS, SLIDE, Slide, payload_of, told_of},
    keys::Keys,
    processor::{Eagerness, Event, Inputs, Now, Outputs, Payload, Processor, SILENCE},
    shared::{HEARS, Said, State, Turn},
    turned::Settings,
    wire::Signal,
};

/// The longest block that a device is ever given.
const LONGEST: u32 = 1_024;

/// The device itself, which there is only one of.
pub struct Kept {
    /// Only the engine that is heard works with it, on one thread at a time, so nobody
    /// ever waits for it.
    device: Slot<Box<dyn Processor>>,
    state: Arc<State>,
    /// What to write down in from the next block on. What was used until then is put here
    /// instead, so that the audio thread never frees it.
    next: Slot<Option<Arc<Said>>>,
    is_new: AtomicBool,
    eagerness: Eagerness,
    is_heavy: bool,
    remembers: Option<u32>,
    inputs: usize,
}

impl fmt::Debug for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Kept")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl Kept {
    /// Whether a device that hears so many others can be kept.
    #[must_use]
    pub const fn can(inputs: usize) -> bool {
        inputs <= HEARS
    }

    /// `inputs` is how many others it hears. What it hears of any more than can be kept
    /// jumps from one engine to the next.
    #[must_use]
    pub fn new(device: Box<dyn Processor>, inputs: usize) -> Arc<Self> {
        Arc::new(Self {
            eagerness: device.eagerness(),
            is_heavy: device.is_heavy(),
            remembers: device.remembers(),
            device: Slot::new(device),
            state: Arc::new(State::new()),
            next: Slot::new(None),
            is_new: AtomicBool::new(false),
            inputs,
        })
    }

    /// Its place in the first engine that has it. `shift` is how many frames later than
    /// its track the engine counts.
    #[must_use]
    pub fn place(self: &Arc<Self>, shift: i64) -> (Held, Turn) {
        let (held, share) = self.share(shift, None, &Arc::default());
        (held, share.turn)
    }

    /// Its place in another engine, which can hear it once [`Share::begin`] was called.
    /// Until then `copy` stands in for it, or silence. `unsure` is set to where that ends
    /// in the new engine, as far as it has got.
    #[must_use]
    pub fn share(
        self: &Arc<Self>,
        shift: i64,
        copy: Option<Box<dyn Processor>>,
        unsure: &Arc<AtomicI64>,
    ) -> (Held, Share) {
        let number = self.state.enter();
        let said = Arc::new(Said::later());
        let share = Share {
            kept: Arc::clone(self),
            turn: Turn::new(&self.state, &said, number),
            said: Arc::clone(&said),
        };
        let signal = |_| Signal::new(LONGEST, 0);
        let held = Held {
            kept: Arc::clone(self),
            number,
            shift,
            said: Some(said),
            copy,
            unsure: Arc::clone(unsure),
            is_asking: false,
            is_behind: false,
            keys: Keys::new(),
            settings: Settings::new(),
            cue: Cue::default(),
            told: Vec::new(),
            slides: (0..self.inputs).map(|_| Slide::new()).collect(),
            slid: (0..self.inputs).map(signal).collect(),
        };
        (held, share)
    }

    /// Called only by the editor. It can yield while the player swaps two
    /// pointers. Drop any superseded history after giving back the slot.
    fn write_in(&self, mut said: Option<Arc<Said>>) {
        while self
            .next
            .visit(|next| {
                std::mem::swap(next, &mut said);
                self.is_new.store(true, Release);
            })
            .is_none()
        {
            std::thread::yield_now();
        }
    }

    /// The player leaves the previous history for the editor. An empty
    /// slot means the editor is still working. Try on the next block.
    fn pick_up(&self, said: &mut Option<Arc<Said>>) {
        if self.is_new.load(Acquire) {
            self.next.visit(|next| {
                if self.is_new.swap(false, Relaxed) {
                    std::mem::swap(said, next);
                }
            });
        }
    }
}

/// A device that two engines have.
#[derive(Debug)]
pub struct Share {
    kept: Arc<Kept>,
    said: Arc<Said>,
    /// The way to have the new engine heard.
    pub turn: Turn,
}

impl Share {
    /// Have it write down what it says from a frame of its track on, or as soon after that
    /// as it can. `remembers` is how many frames the one engine can be behind the other.
    pub fn begin(&self, remembers: usize, starts: i64) {
        self.said.begin(remembers, starts);
        self.kept.write_in(Some(Arc::clone(&self.said)));
    }

    /// Nobody else needs to hear it any more.
    pub fn end(&self) {
        self.kept.write_in(None);
    }

    /// Free what it wrote in, once it has let go of that. `false` if it hasn't yet.
    #[must_use]
    pub fn tidy(&self) -> bool {
        // Check the flag while we own the slot. Otherwise a newly
        // published history could be mistaken for a retired one.
        self.kept
            .next
            .visit(|next| {
                if self.kept.is_new.load(Relaxed) {
                    return false;
                }
                drop(next.take());
                true
            })
            .unwrap_or(false)
    }
}

/// A kept device in one engine.
pub struct Held {
    kept: Arc<Kept>,
    number: u64,
    shift: i64,
    said: Option<Arc<Said>>,
    copy: Option<Box<dyn Processor>>,
    unsure: Arc<AtomicI64>,
    /// Whether the device worked for this engine the last time.
    is_asking: bool,
    /// Another engine has got further with it than this one.
    is_behind: bool,
    /// The keys that are down as far as this engine knows, where it has the settings, and
    /// what sounds.
    keys: Keys,
    settings: Settings,
    cue: Cue,
    told: Vec<Event>,
    slides: Box<[Slide]>,
    slid: Box<[Signal]>,
}

/// The sound that is heard as far as an engine knows. Nothing is, until it was told of
/// one.
#[derive(Clone, Copy, Debug, Default)]
struct Cue(Option<Heard>, [Curve; 2]);

/// Where a mapped side of the current reading is on this engine.
/// Keep the origin of the piece, including a seek into it.
#[derive(Clone, Copy, Debug, Default)]
struct Curve {
    start: i64,
    motion: Option<Payload>,
    grain: Option<Payload>,
    pitch: Option<Payload>,
    bend: Option<Payload>,
}

impl Curve {
    fn resume(self, now: Occurrence) -> Option<[Option<Payload>; 4]> {
        let mut bend = self.bend?;
        let Payload::Bend {
            ref mut elapsed, ..
        } = bend
        else {
            return None;
        };
        *elapsed = u16::try_from(now.get().checked_sub(self.start)?).ok()?;
        Some([Some(self.motion?), self.grain, self.pitch, Some(bend)])
    }
}

#[derive(Clone, Copy, Debug)]
enum Heard {
    Single {
        sound: u64,
        /// When its first frame would have been heard, as this engine counts.
        began: i64,
        /// The frame that it was meant to begin on, unless it came in part way.
        begins: Option<Occurrence>,
        continued: Option<Occurrence>,
    },
    Pair {
        pair: u32,
        began: i64,
        earlier: i64,
    },
}

impl Cue {
    /// One more thing has happened. Returns whether it was about this.
    fn hear(&mut self, event: Event) -> bool {
        self.0 = match event.payload {
            Payload::Motion { outgoing, .. } => {
                self.1[usize::from(outgoing)] = Curve {
                    motion: Some(event.payload),
                    ..Curve::default()
                };
                return true;
            }
            Payload::Grain { outgoing, .. } => {
                self.1[usize::from(outgoing)].grain = Some(event.payload);
                return true;
            }
            Payload::Pitch { outgoing, .. } => {
                self.1[usize::from(outgoing)].pitch = Some(event.payload);
                return true;
            }
            Payload::Bend {
                outgoing, elapsed, ..
            } => {
                let curve = &mut self.1[usize::from(outgoing)];
                curve.start = event.occurrence.get().saturating_sub(i64::from(elapsed));
                curve.bend = Some(event.payload);
                return true;
            }
            Payload::Continue { sound, at } => Some(Heard::Single {
                sound,
                began: event.occurrence.get().saturating_sub(at),
                begins: None,
                continued: Some(event.occurrence),
            }),
            Payload::Crossfade { pair, at, other } => Some(Heard::Pair {
                pair,
                began: event.occurrence.get().saturating_sub(at),
                earlier: event.occurrence.get().saturating_sub(other),
            }),
            Payload::Sound { sound, at, begins } => Some(Heard::Single {
                sound,
                began: event.occurrence.get().saturating_sub(at),
                begins: begins.then_some(event.occurrence),
                continued: None,
            }),
            Payload::Silence => None,
            _ => return false,
        };
        self.1 = [Curve::default(); 2];
        true
    }

    fn resume(self, now: Occurrence) -> impl Iterator<Item = Payload> {
        let curves = self
            .1
            .into_iter()
            .filter_map(move |curve| curve.resume(now))
            .flatten()
            .flatten();
        std::iter::once(self.put_right(now)).chain(curves)
    }

    /// What to tell a device for it to be where this engine has it. If it is there
    /// already, it takes no notice.
    fn put_right(self, now: Occurrence) -> Payload {
        let age = |began| now.get().saturating_sub(began);
        match self.0 {
            Some(Heard::Single {
                sound,
                began,
                begins,
                continued,
            }) => {
                if continued == Some(now) {
                    Payload::Continue {
                        sound,
                        at: age(began),
                    }
                } else {
                    Payload::Sound {
                        sound,
                        at: age(began),
                        begins: begins == Some(now),
                    }
                }
            }
            Some(Heard::Pair {
                pair,
                began,
                earlier,
            }) => Payload::Crossfade {
                pair,
                at: age(began),
                other: age(earlier),
            },
            None => Payload::Silence,
        }
    }
}

impl fmt::Debug for Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Held")
            .field("kept", &self.kept)
            .field("number", &self.number)
            .finish_non_exhaustive()
    }
}

impl Held {
    /// Say again what it said, or let its copy stand in where nobody knows that.
    fn repeat(&mut self, from: i64, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let known = self.said.as_ref().map_or(0..0, |said| said.known());
        let end = from.saturating_add(now.block.len().into());
        let settled = known.start.saturating_add(SLIDE.into());
        let is_known = known.start <= from && end <= known.end;
        if let Some(said) = self.said.as_ref().filter(|_| is_known)
            && (self.copy.is_none() || settled <= from)
        {
            said.recall(from, outputs.audio(0));
            return;
        }
        self.unsure.fetch_max(now.block.end().get(), Relaxed);
        let Some(copy) = &mut self.copy else {
            if let Some(said) = &self.said {
                said.recall(from, outputs.audio(0));
            }
            return;
        };
        copy.process(now, inputs, outputs);
        // From where it is known on, that comes in without a jump.
        let Some(said) = &self.said else { return };
        for (frame, out) in (from..).zip(outputs.audio(0)) {
            if known.contains(&frame) {
                let mut own = [SILENCE];
                said.recall(frame, &mut own);
                let along = u16::try_from(frame - known.start + 1).unwrap_or(SLIDE);
                let share = f32::from(along.min(SLIDE)) / f32::from(SLIDE);
                for (out, own) in out.iter_mut().zip(own[0]) {
                    *out += (own - *out) * share;
                }
            }
        }
    }

    /// Have the device itself go on for this engine.
    fn go_on(&mut self, from: i64, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let Self {
            kept,
            said,
            is_asking,
            keys,
            settings,
            cue,
            told,
            slides,
            slid,
            ..
        } = self;
        let state = &*kept.state;
        kept.pick_up(said);
        let starts_over = state.starts_over.swap(false, Relaxed);
        let takes_over = !std::mem::replace(is_asking, true);
        told.clear();
        let mut repairs = 0;
        if takes_over {
            let is_first = |event: &Event| event.at == inputs.from && is_put_right(event);
            let here = || inputs.scheduled.iter().filter(|event| inputs.has(event));
            for &event in here().filter(|event| is_first(event)) {
                cue.hear(event);
                if let Some(one) = told_of(event) {
                    settings.hear(one);
                }
            }
            let put_right = settings.put_right(&state.turned);
            let put_right = put_right.chain(keys.put_right(state));
            let put_right = put_right.map(|one| payload_of(one.what));
            let all = put_right.chain(cue.resume(now.occurrence));
            told.extend(all.map(|payload| Event {
                occurrence: now.occurrence,
                at: inputs.from,
                payload,
            }));
            repairs = told.len();
            told.extend(here().filter(|event| !is_first(event)));
            for (slide, (input, heard)) in slides.iter_mut().zip((0..).zip(&state.heard)) {
                if !starts_over {
                    slide.take_over(heard.get(), inputs.audio(input).first().copied());
                }
            }
        }
        let events = if takes_over {
            &told[..]
        } else {
            inputs.scheduled
        };
        let mut here = events.iter().filter(|event| inputs.has(event)).peekable();
        if here.peek().is_some() {
            for (index, &event) in here.enumerate() {
                cue.hear(event);
                let Some(one) = told_of(event) else { continue };
                // Only real strikes can change our own order of held notes.
                if index >= repairs {
                    keys.hear(one);
                }
                settings.hear(one);
                state.turned.note(one);
            }
            state.set_keys(keys.down);
        }
        let is_sliding = slides.iter().any(Slide::is_on);
        if is_sliding {
            let range = inputs.range();
            for (input, (slide, slid)) in slides.iter_mut().zip(&mut *slid).enumerate() {
                let heard = &inputs.heard[input];
                for (slid, &heard) in slid.audio[range.clone()]
                    .iter_mut()
                    .zip(&heard.audio[range.clone()])
                {
                    *slid = slide.next(heard);
                }
            }
        }
        let heard = if is_sliding { &slid[..] } else { inputs.heard };
        for (last, signal) in state.heard.iter().zip(heard) {
            if let Some(&frame) = signal.audio[inputs.range()].last() {
                last.set(frame);
            }
        }
        let inputs = Inputs {
            heard,
            scheduled: events,
            ..*inputs
        };
        // Nobody else has it, and if they did, a gap is better than waiting.
        kept.device
            .visit(|device| device.process(now, &inputs, outputs));
        if let Some(said) = said {
            said.remember(from, outputs.audio(0));
        }
        let end = from.saturating_add(now.block.len().into());
        state.asked_to.store(end, Release);
    }
}

/// What is set on the frame that a device is taken over on is part of what is put right,
/// and so is what sounds.
const fn is_put_right(event: &Event) -> bool {
    matches!(
        event.payload,
        Payload::Set { .. }
            | Payload::Sound { .. }
            | Payload::Crossfade { .. }
            | Payload::Silence
            | Payload::Continue { .. }
            | Payload::Motion { .. }
            | Payload::Grain { .. }
            | Payload::Pitch { .. }
            | Payload::Bend { .. }
    )
}

impl Processor for Held {
    fn reserve_events(&mut self, count: usize) {
        // One sound or silence plus at most four messages per side.
        self.told.reserve_exact(count + REPAIRS + 9);
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let from = now.occurrence.get().saturating_sub(self.shift);
        let is_heard = self.kept.state.hears(self.number);
        let is_new = is_heard && from >= self.kept.state.asked_to.load(Acquire);
        self.is_behind = !is_new;
        if is_new {
            self.go_on(from, now, inputs, outputs);
        } else {
            self.is_asking &= is_heard;
            for event in inputs.scheduled() {
                self.cue.hear(event);
                let Some(told) = told_of(event) else { continue };
                self.keys.hear(told);
                self.settings.hear(told);
            }
            self.repeat(from, now, inputs, outputs);
        }
        for (input, slide) in self.slides.iter_mut().enumerate() {
            slide.last = inputs.audio(input).last().copied();
        }
    }

    fn remembers(&self) -> Option<u32> {
        self.kept.remembers.filter(|_| !self.is_behind)
    }

    fn eagerness(&self) -> Eagerness {
        self.kept.eagerness
    }

    fn is_heavy(&self) -> bool {
        self.kept.is_heavy
    }

    fn knows(&self, first: Occurrence, frames: u32) -> u32 {
        let state = &self.kept.state;
        if !state.hears(self.number) {
            return frames;
        }
        let from = first.get().saturating_sub(self.shift);
        let known = state.asked_to.load(Acquire).saturating_sub(from);
        u32::try_from(known.max(0)).unwrap_or(u32::MAX).min(frames)
    }
}

#[cfg(test)]
mod tests;
