//! The two halves of a remote device in one engine: one asks and one waits.

use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use timing::{ProjectFrame, Pulse, Quarters};
use touch::KEYS;

use crate::{
    keys::Keys,
    processor::{Eagerness, Event, Frame, Inputs, Now, Outputs, Payload, Processor, SILENCE},
    remote::{Outside, Piece, Place, Told, What},
    turned::{SETTINGS, Settings},
};

/// How long to wait when nobody is listening.
const AS_LONG_AS_IT_TAKES: Duration = Duration::from_secs(60);

/// The most that can happen in one piece, apart from what is put right.
pub const EVENTS: usize = 4_096;

/// All keys can need both a release and a new strike, plus all the settings.
pub(crate) const REPAIRS: usize = 2 * KEYS as usize + SETTINGS;

/// The most that a device is told of at once.
pub const MOST_TOLD: usize = EVENTS + REPAIRS;

/// The longest block.
const MOST: usize = 1_024;

/// Frames over which what a device hears slides from one engine to the next.
pub(crate) const SLIDE: u16 = 256;

/// How many pieces can be on their way.
const PIECES: usize = 16;

/// A piece that has been asked for.
#[derive(Debug, Default)]
struct Entry {
    frame: AtomicI64,
    /// One more than the ticket. 0 if it wouldn't take it.
    ticket: AtomicU64,
}

/// What one half tells the other, on the same thread.
#[derive(Debug, Default)]
struct Pending {
    entries: [Entry; PIECES],
    asked: AtomicUsize,
    answered: AtomicUsize,
}

impl Pending {
    fn push(&self, frame: i64, ticket: Option<u32>) {
        let asked = self.asked.load(Relaxed);
        let entry = &self.entries[asked % PIECES];
        entry.frame.store(frame, Relaxed);
        let ticket = ticket.map_or(0, |ticket| u64::from(ticket) + 1);
        entry.ticket.store(ticket, Relaxed);
        self.asked.store(asked.wrapping_add(1), Relaxed);
    }

    /// The next one, if it belongs to these frames.
    fn pop(&self, frames: &Range<i64>) -> Option<(i64, Option<u32>)> {
        let answered = self.answered.load(Relaxed);
        if answered == self.asked.load(Relaxed) {
            return None;
        }
        let entry = &self.entries[answered % PIECES];
        let frame = entry.frame.load(Relaxed);
        if !frames.contains(&frame) {
            return None;
        }
        self.answered.store(answered.wrapping_add(1), Relaxed);
        let ticket = entry.ticket.load(Relaxed).checked_sub(1);
        Some((frame, ticket.and_then(|ticket| u32::try_from(ticket).ok())))
    }
}

/// What both halves need to know.
#[derive(Clone, Debug)]
struct Part {
    outside: Arc<Outside>,
    number: u64,
    shift: i64,
    pending: Arc<Pending>,
}

impl Part {
    fn frames(&self, now: &Now) -> Range<i64> {
        let from = now.occurrence.get().saturating_sub(self.shift);
        from..from.saturating_add(now.block.len().into())
    }
}

/// The two halves of a remote device in one engine.
pub(crate) fn halves(outside: &Arc<Outside>, number: u64, shift: i64) -> (Ask, Answer) {
    let part = Part {
        outside: Arc::clone(outside),
        number,
        shift,
        pending: Arc::default(),
    };
    let ask = Ask {
        part: part.clone(),
        is_asking: false,
        is_behind: false,
        told: Vec::with_capacity(MOST_TOLD),
        keys: Keys::new(),
        settings: Settings::new(),
        input: (0..=outside.ports().extra()[0])
            .map(|_| Input {
                slide: Slide::new(),
                slid: vec![SILENCE; MOST].into(),
            })
            .collect(),
    };
    (ask, Answer(part, crate::Feedback::default()))
}

/// The half that gives a remote device something to do. It runs as early as it
/// can, and has nothing to say.
///
/// An engine that isn't heard follows along, so that it knows what the device
/// has to know when it takes over.
#[derive(Debug)]
pub struct Ask {
    part: Part,
    /// Whether it asked last time. It takes over if it did not.
    is_asking: bool,
    /// Another engine is ahead, or the device couldn't take the last piece.
    is_behind: bool,
    told: Vec<Told>,
    /// The keys that are down as far as this engine knows, and where it has the
    /// settings that the song turns.
    keys: Keys,
    settings: Settings,
    input: Vec<Input>,
}

/// What a device hears, on its way from one engine to another.
#[derive(Debug)]
pub(crate) struct Slide {
    /// What came last in this engine, whether or not the device heard it.
    pub(crate) last: Option<Frame>,
    /// How far that was from what the device did hear, and for how many frames
    /// more it shows.
    apart: Frame,
    left: u16,
}

impl Slide {
    pub(crate) const fn new() -> Self {
        Self {
            last: None,
            apart: SILENCE,
            left: 0,
        }
    }

    /// Go on from what the device heard last, where this engine had something
    /// else. If it had nothing yet, that is what comes `next`.
    pub(crate) fn take_over(&mut self, device: Frame, next: Option<Frame>) {
        let engine = self.last.or(next).unwrap_or(device);
        self.apart = [device[0] - engine[0], device[1] - engine[1]];
        self.left = if self.apart == SILENCE { 0 } else { SLIDE };
    }

    pub(crate) const fn is_on(&self) -> bool {
        self.left > 0
    }

    /// The same sound, without a jump where another engine took over.
    pub(crate) fn next(&mut self, heard: Frame) -> Frame {
        self.left = self.left.saturating_sub(1);
        let share = f32::from(self.left) / f32::from(SLIDE);
        let slide = |side: usize| heard[side] + self.apart[side] * share;
        [slide(0), slide(1)]
    }
}

/// What a remote device hears.
#[derive(Debug)]
struct Input {
    slide: Slide,
    slid: Box<[Frame]>,
}

/// Which pair is heard in each place. An instrument can have a
/// side input without any main path coming into it.
fn pairs<'a>(
    inputs: &'a Inputs<'_>,
    count: usize,
    frames: usize,
) -> [&'a [Frame]; crate::EXTRA_PAIRS + 1] {
    let silence = &[SILENCE; MOST][..frames];
    let mut pairs = [silence; crate::EXTRA_PAIRS + 1];
    let first = usize::from(inputs.count() + 1 == count);
    for (to, at) in pairs[first..].iter_mut().zip(0..inputs.count()) {
        *to = inputs.audio(at);
    }
    pairs
}

impl Input {
    /// Slide from what the device was actually given, independently
    /// for each pair. The skipped prefix belongs to the old engine.
    fn next<'a>(&'a mut self, heard: &'a [Frame], skip: usize, last: Option<Frame>) -> &'a [Frame] {
        let new = &heard[skip..];
        if let Some(last) = last {
            if skip > 0 {
                self.slide.last = Some(heard[skip - 1]);
            }
            self.slide.take_over(last, new.first().copied());
        }
        self.slide.last = heard.last().copied();
        self.smooth(new)
    }

    fn smooth<'a>(&'a mut self, heard: &'a [Frame]) -> &'a [Frame] {
        if !self.slide.is_on() {
            return heard;
        }
        for (slid, &heard) in self.slid.iter_mut().zip(heard) {
            *slid = self.slide.next(heard);
        }
        &self.slid[..heard.len().min(MOST)]
    }
}

fn piece_at(now: &Now, skipped: u32, steady: u64, starts_over: bool) -> Piece {
    let place = now.block.offset(skipped);
    let place = place.and_then(|at| now.position_at(at));
    let speed = now.tempo.speed_at(ProjectFrame::new(skipped.into()));
    Piece {
        steady,
        starts_over,
        place: place.map(|beat| place_at(now, beat)),
        speed: speed.map_or(0.0, number),
        speed_change: now.tempo.speed_change(),
        meter: now.meter(),
    }
}

impl Processor for Ask {
    fn fits(&self, inputs: usize, outputs: usize, block: u32) -> bool {
        let pairs = self.input.len();
        outputs == 1 && (inputs == pairs || inputs + 1 == pairs) && block as usize <= MOST
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        // No part of a request can be lost, especially the releases at the end.
        // Count this piece alone, before changing either side's idea of the keys.
        if inputs.scheduled.len() > EVENTS
            && inputs.scheduled().filter_map(told_of).nth(EVENTS).is_some()
        {
            outputs.events_full = true;
            return;
        }
        let Self {
            part,
            is_asking,
            is_behind,
            told,
            keys,
            settings,
            input,
        } = self;
        let (outside, frames) = (&*part.outside, part.frames(now));
        let state = &*outside.state;
        let len = now.block.len() as usize;
        let heard = pairs(inputs, input.len(), len);
        // What it has been asked already is written down.
        let from = state.asked_to.load(Relaxed).max(frames.start);
        let is_heard = state.hears(part.number);
        let skip = usize::try_from(from - frames.start).unwrap_or(usize::MAX);
        let skipped = u32::try_from(skip).unwrap_or(u32::MAX);
        *is_behind = skip > 0;
        let events = || inputs.scheduled().filter_map(told_of);
        let events_before = events().filter(|told| !is_heard || told.at < skipped);
        for told in events_before {
            keys.hear(told);
            settings.hear(told);
        }
        *is_asking &= is_heard;
        if !is_heard || skip >= len {
            for (input, pair) in input.iter_mut().zip(heard) {
                input.slide.last = pair.last().copied();
            }
            return;
        }

        let starts_over = state.starts_over.swap(false, Relaxed);
        if starts_over {
            state.began.store(from, Relaxed);
        }
        told.clear();
        let takes_over = !std::mem::replace(is_asking, true);
        // What is set on this very frame is part of what is put right.
        let is_first =
            |told: &Told| takes_over && told.at == skipped && matches!(told.what, What::Set { .. });
        if takes_over {
            events()
                .filter(is_first)
                .for_each(|told| settings.hear(told));
            told.extend(settings.put_right(&state.turned));
            told.extend(keys.put_right(state));
        }
        let repairs = told.len();
        let new_ones = |told: &Told| told.at >= skipped && !is_first(told);
        for event in events().filter(new_ones) {
            keys.hear(event);
            settings.hear(event);
            let at = event.at - skipped;
            told.push(Told { at, ..event });
        }
        let steady = from.abs_diff(state.began.load(Relaxed));
        let piece = piece_at(now, skipped, steady, starts_over);
        let mut new: [&[Frame]; crate::EXTRA_PAIRS + 1] = [&[]; crate::EXTRA_PAIRS + 1];
        let new = &mut new[..input.len()];
        for (i, pair) in input.iter_mut().enumerate() {
            let last = (takes_over && !starts_over).then(|| state.heard[i].get());
            new[i] = pair.next(heard[i], skip, last);
        }
        let repairs = outside.editor.filter(from, told, repairs);
        let ticket = outside.remote.ask_all(&piece, new, told);
        if ticket.is_some() {
            state.set_keys(keys.down);
            for &told in &*told {
                state.turned.note(told);
            }
            for (last, pair) in state.heard.iter().zip(new) {
                last.set(pair.last().copied().unwrap_or(SILENCE));
            }
        } else {
            // Time goes on, but it heard none of this. Put its keys and settings
            // right before the next piece, even if the song has stopped.
            state.missed.refuse(&told[repairs..]);
            *is_asking = false;
            *is_behind = true;
            if starts_over {
                state.starts_over.store(true, Relaxed);
            }
        }
        state.asked_to.store(frames.end, Relaxed);
        part.pending.push(from, ticket);
    }

    /// A key could only be heard once the device is where this engine is. So that
    /// has to happen before it falls asleep.
    fn remembers(&self) -> Option<u32> {
        (!self.is_behind).then_some(0)
    }

    fn eagerness(&self) -> Eagerness {
        Eagerness::First
    }
}

pub(crate) const fn told_of(event: Event) -> Option<Told> {
    let what = match event.payload {
        Payload::NoteOn {
            key,
            velocity,
            tuning,
        } => What::NoteOn {
            key,
            velocity,
            tuning,
        },
        Payload::NoteOff { key, velocity } => What::NoteOff { key, velocity },
        Payload::Set { setting, value } => What::Set { setting, value },
        // No plugin knows what those are.
        Payload::Gains { .. }
        | Payload::Motion { .. }
        | Payload::Grain { .. }
        | Payload::Pitch { .. }
        | Payload::Bend { .. }
        | Payload::Continue { .. }
        | Payload::Sound { .. }
        | Payload::Crossfade { .. }
        | Payload::Silence => return None,
    };
    let at = event.at.get();
    Some(Told { at, what })
}

/// The same the other way round.
pub(crate) const fn payload_of(what: What) -> Payload {
    match what {
        What::NoteOn {
            key,
            velocity,
            tuning,
        } => Payload::NoteOn {
            key,
            velocity,
            tuning,
        },
        What::NoteOff { key, velocity } => Payload::NoteOff { key, velocity },
        What::Set { setting, value } => Payload::Set { setting, value },
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "plugins count in floating point"
)]
fn number(beats: Quarters) -> f64 {
    let (top, bottom) = beats.ratio();
    top as f64 / bottom as f64
}

fn place_at(now: &Now, beat: Quarters) -> Place {
    let Pulse { tempo, meters } = now.pulse;
    let bars = meters.bar_at(beat).unwrap_or(0);
    Place {
        beat: number(beat),
        bar: meters.bar_start(bars).map_or(0.0, number),
        bars: i32::try_from(bars).unwrap_or(0),
        seconds: tempo.seconds_at(beat),
    }
}

/// The half that waits for what a remote device says. It runs as late as it can.
/// One that is too late or that failed is silent, or stops a render that nobody
/// listens to.
#[derive(Debug)]
pub struct Answer(Part, crate::Feedback);

impl Processor for Answer {
    fn fits(&self, inputs: usize, outputs: usize, block: u32) -> bool {
        inputs == 1 && outputs == 1 + self.0.outside.said.extra.len() && block as usize <= MOST
    }

    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let (outside, frames) = (&self.0.outside, self.0.frames(now));
        let asked = self.0.pending.pop(&frames);
        let asked = asked.filter(|_| outside.state.hears(self.0.number));
        let known = asked.map_or(frames.end, |(from, _)| from) - frames.start;
        let known = usize::try_from(known)
            .unwrap_or(0)
            .min(outputs.audio(0).len());
        let extra = &outside.said.extra;
        outside
            .said
            .recall(frames.start, &mut outputs.audio(0)[..known]);
        for (i, pair) in extra.iter().enumerate() {
            pair.recall(frames.start, &mut outputs.audio(i + 1)[..known]);
        }
        let Some((from, ticket)) = asked else { return };
        let began = Instant::now();
        let patience = outside.state.patience(now.tempo.sample_rate(), began);
        let (is_render, patience) = (patience.is_none(), patience.unwrap_or(AS_LONG_AS_IT_TAKES));
        let received = ticket.filter(|&ticket| {
            let out = &mut outputs.audio(0)[known..];
            outside.remote.answer(ticket, out, patience)
                && (0..extra.len()).all(|i| {
                    outside
                        .remote
                        .extra(ticket, i, &mut outputs.audio(i + 1)[known..])
                })
        });
        if !is_render {
            outside.state.charged(began.elapsed());
        }
        if let Some(ticket) = received {
            self.1.clear();
            outside.remote.gestures(ticket, &mut self.1);
            let count = outputs.audio(0).len() - known;
            outside
                .editor
                .receive(from, count, &self.1, &outside.state.turned);
        } else {
            outside.editor.missed();
            // Only a render that nobody waits for has to be complete.
            let empty = if is_render { [f32::NAN; 2] } else { SILENCE };
            for pair in 0..=extra.len() {
                outputs.audio(pair)[known..].fill(empty);
            }
        }
        // Publish the main clock last. All other pairs must be ready
        // before another engine sees how far the device got.
        for (i, pair) in extra.iter().enumerate() {
            pair.remember(from, &outputs.audio(i + 1)[known..]);
        }
        outside.said.remember(from, &outputs.audio(0)[known..]);
    }

    fn remembers(&self) -> Option<u32> {
        self.0.outside.remote.rests().then_some(0)
    }

    fn eagerness(&self) -> Eagerness {
        Eagerness::Last
    }
}
