//! What a sound looked like over the last bar, for whoever wants to see it.
//!
//! It is drawn over itself bar after bar, so what repeats stands still. Every device knows
//! which beat the sound belongs to that it hears, so the traces of two of them are in time
//! with each other, however late one of them is.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
};

use engine::{Eagerness, Frame, Inputs, Now, Outputs, Processor};
use timing::{Occurrence, ProjectFrame, Quarters, Transport};

use crate::{Ear, Levels};

/// How many columns a bar has. In 4/4 that is 48 for a beat.
pub const COLUMNS: usize = 192;

/// The lowest and the highest that a sound was in each column of a bar. One thread draws,
/// others look, and nobody waits.
#[derive(Debug)]
pub struct Trace {
    columns: [AtomicU64; COLUMNS],
    /// How many columns have been begun, and in the lowest byte which is the last.
    head: AtomicU64,
}

/// Every column has a number in one byte.
const PLACE: u64 = 0xff;

const fn packed([low, high]: [f32; 2]) -> u64 {
    (low.to_bits() as u64) << 32 | high.to_bits() as u64
}

fn unpacked(column: u64) -> [f32; 2] {
    let part = |bits: u64| f32::from_bits(u32::try_from(bits & 0xffff_ffff).unwrap_or(0));
    [part(column >> 32), part(column)]
}

impl Default for Trace {
    fn default() -> Self {
        Self {
            columns: [const { AtomicU64::new(0) }; COLUMNS],
            head: AtomicU64::new(0),
        }
    }
}

/// The lowest and the highest of each side. Silence is always in between.
///
/// It is worked out for eight at a time, because every track goes through here on the
/// audio thread.
pub(crate) fn ends(sound: &[Frame]) -> [[f32; 2]; 2] {
    let (mut low, mut high) = ([0.0_f32; 8], [0.0_f32; 8]);
    let (eights, rest) = sound.as_flattened().as_chunks::<8>();
    let mut see = |sides: &[f32]| {
        for ((low, high), &side) in low.iter_mut().zip(&mut high).zip(sides) {
            *low = if side < *low { side } else { *low };
            *high = if side > *high { side } else { *high };
        }
    };
    for eight in eights {
        see(eight);
    }
    see(rest);
    [0, 1].map(|side| {
        let own = (side..8).step_by(2);
        own.fold([0.0, 0.0], |[lowest, highest]: [f32; 2], at| {
            [lowest.min(low[at]), highest.max(high[at])]
        })
    })
}

/// Where a trace is being drawn.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pen {
    column: Option<usize>,
    ends: [f32; 2],
    begun: u64,
}

/// The columns of a bar.
#[expect(clippy::cast_precision_loss, reason = "there are not that many")]
const BAR: f64 = COLUMNS as f64;

#[expect(clippy::cast_precision_loss, reason = "it is only shown")]
fn beats(beats: Quarters) -> f64 {
    let (top, bottom) = beats.ratio();
    top as f64 / bottom as f64
}

#[expect(clippy::cast_precision_loss, reason = "it is only shown")]
const fn frames(frames: i64) -> f64 {
    frames as f64
}

/// Where in its bar a sound is, in columns: how far it is on its first frame, and how much
/// further on each frame after that. In a ramp that grows by twice the `bend` every time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Along {
    from: f64,
    speed: f64,
    bend: f64,
}

impl Along {
    /// While the song is stopped it goes on at its speed, so there is always a bar.
    pub(crate) fn of(now: &Now) -> Option<Self> {
        let (start, tempo) = (ProjectFrame::new(0), now.tempo);
        let (first, meters) = (tempo.quarters_at(start).ok()?, &now.pulse.meters);
        let bar = meters.bar_at(first).ok()?;
        let into = first.minus(meters.bar_start(bar).ok()?).ok()?;
        let columns = BAR / beats(meters.meter_in(bar).bar());
        // From quarter notes in a minute to columns in a frame.
        let scale = columns / 60.0 / f64::from(tempo.sample_rate());
        let speed = beats(tempo.speed_at(start).ok()?) * scale;
        let bend = tempo.speed_change() / 2.0 * scale;
        // A beat is rounded down, and that must not put its frame a column too early.
        let from = beats(into) * columns + speed / 4.0;
        let from = match now.transport {
            Transport::Rolling(_) => from,
            Transport::Stopped => from + speed * frames(now.occurrence.get()),
        };
        Some(Self { from, speed, bend })
    }

    /// The same from so many frames later on.
    fn after(self, frames: f64) -> Self {
        let from = self.from + (self.speed + self.bend * frames) * frames;
        let speed = self.speed + 2.0 * self.bend * frames;
        Self {
            from,
            speed,
            ..self
        }
    }

    /// How many frames it takes to get so many columns further.
    fn until(self, columns: f64) -> f64 {
        let gained = 4.0 * self.bend * columns;
        let arrives = (self.speed * self.speed + gained).max(0.0).sqrt();
        2.0 * columns / (self.speed + arrives).max(1e-9)
    }

    /// Whether both are the same for this many frames, as far as anybody can see.
    fn is_like(self, other: Self, frames: f64) -> bool {
        let apart = (self.from - other.from).rem_euclid(BAR);
        let faster = (self.speed - other.speed).abs() * frames;
        let bent = (self.bend - other.bend).abs() * frames * frames;
        apart.min(BAR - apart) + faster + bent < 1e-3
    }
}

/// How many changes of the tempo, the time signature or the place in the song a device
/// remembers until what it heard by then comes out. Before the oldest of them it goes on
/// backwards at one speed.
const CHANGES: usize = 64;

/// From this frame on a sound was somewhere in its bar, up to the next one.
#[derive(Clone, Copy, Debug)]
struct Line {
    first: i64,
    /// The frame that `along` counts from. It is the newest, so that nothing adds up.
    at: i64,
    along: Along,
}

/// Where the sound was that a device has heard, for as long as it takes to come out.
#[derive(Debug)]
struct Past {
    late: u32,
    lines: VecDeque<Line>,
}

impl Past {
    fn new(late: u32) -> Self {
        let lines = VecDeque::with_capacity(CHANGES);
        Self { late, lines }
    }

    /// It hears so many frames, from this one on. There is always room for that.
    fn hear(&mut self, at: i64, along: Along, count: u32) {
        if self.lines.back().is_some_and(|last| at < last.at) {
            self.lines.clear();
        }
        let oldest = at.saturating_sub(self.late.into());
        while self.lines.get(1).is_some_and(|line| line.first <= oldest) {
            self.lines.pop_front();
        }
        let needed = f64::from(self.late) + f64::from(count);
        if let Some(last) = self.lines.back_mut()
            && last.along(at).is_like(along, needed)
        {
            (last.at, last.along) = (at, along);
            return;
        }
        if self.lines.len() == CHANGES {
            self.lines.pop_front();
        }
        let first = at;
        self.lines.push_back(Line { first, at, along });
    }

    /// Where the sound of a frame was, and for how many frames that holds.
    fn at(&self, frame: i64) -> Option<(Along, i64)> {
        let next = self.lines.partition_point(|line| line.first <= frame);
        let holds = self.lines.get(next).map(|line| line.first - frame);
        let own = next.checked_sub(1).and_then(|line| self.lines.get(line));
        let along = if let Some(line) = own {
            line.along(frame)
        } else {
            let oldest = self.lines.front()?;
            let along = oldest.along(oldest.first);
            Along { bend: 0.0, ..along }.after(frames(frame - oldest.first))
        };
        Some((along, holds.unwrap_or(i64::MAX)))
    }
}

impl Line {
    fn along(&self, frame: i64) -> Along {
        self.along.after(frames(frame - self.at))
    }
}

/// The sound behind a device, which is only drawn while somebody looks.
#[derive(Debug, Default)]
pub struct Tap {
    trace: Trace,
    is_watched: AtomicBool,
}

impl Tap {
    #[must_use]
    pub const fn trace(&self) -> &Trace {
        &self.trace
    }

    pub fn watch(&self, is_watched: bool) {
        self.is_watched.store(is_watched, Relaxed);
    }

    #[must_use]
    pub fn is_watched(&self) -> bool {
        self.is_watched.load(Relaxed)
    }
}

/// A device with a tap behind it. It is the same in everything else.
pub(crate) struct Tapped {
    device: Box<dyn Processor>,
    tap: Arc<Tap>,
    pen: Pen,
    /// A sound comes out some frames after it was heard.
    past: Past,
}

impl Tapped {
    pub(crate) fn new(device: Box<dyn Processor>, tap: Arc<Tap>, late: u32) -> Self {
        let pen = Pen::default();
        Self {
            device,
            tap,
            pen,
            past: Past::new(late),
        }
    }
}

impl Processor for Tapped {
    fn sends_keys(&self) -> bool {
        self.device.sends_keys()
    }

    fn fits(&self, inputs: usize, outputs: usize, block: u32) -> bool {
        self.device.fits(inputs, outputs, block)
    }

    fn reserve_events(&mut self, count: usize) {
        self.device.reserve_events(count);
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        self.device.process(now, inputs, outputs);
        let is_watched = self.tap.is_watched();
        if !is_watched && self.past.late == 0 {
            return;
        }
        let Some(along) = Along::of(now) else { return };
        let mut at = now.occurrence.get();
        self.past.hear(at, along, now.block.len());
        // What comes out is what went in so much earlier.
        at -= i64::from(self.past.late);
        let mut sound: &[Frame] = outputs.audio(0);
        while is_watched && let Some((along, holds)) = self.past.at(at) {
            let count = usize::try_from(holds).unwrap_or(usize::MAX);
            let (now, after) = sound.split_at(count.min(sound.len()));
            self.tap.trace.draw(&mut self.pen, along, now);
            if after.is_empty() {
                break;
            }
            (at, sound) = (at + holds, after);
        }
    }

    fn warm_up(&self) -> Option<u32> {
        self.device.warm_up()
    }

    fn remembers(&self) -> Option<u32> {
        self.device.remembers()
    }

    fn eagerness(&self) -> Eagerness {
        self.device.eagerness()
    }

    fn is_heavy(&self) -> bool {
        self.device.is_heavy()
    }

    fn knows(&self, first: Occurrence, frames: u32) -> u32 {
        self.device.knows(first, frames)
    }
}

impl Trace {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a place in a bar"
    )]
    pub(crate) fn draw(&self, pen: &mut Pen, along: Along, sound: &[Frame]) {
        let mut done = 0;
        while done < sound.len() {
            // What is late can still be in the bar before.
            let along = along.after(done as f64);
            let at = along.from.rem_euclid(BAR);
            let whole = at.floor();
            let left = along.until(whole + 1.0 - at).ceil();
            let next = done.saturating_add((left as usize).max(1)).min(sound.len());
            let column = whole as usize % COLUMNS;
            if pen.column != Some(column) {
                pen.column = Some(column);
                pen.ends = [0.0; 2];
                pen.begun += 1;
            }
            let [left, right] = ends(&sound[done..next]);
            let [low, high] = pen.ends;
            pen.ends = [
                low.min(left[0]).min(right[0]),
                high.max(left[1]).max(right[1]),
            ];
            self.columns[column].store(packed(pen.ends), Relaxed);
            self.head.store(pen.begun << 8 | column as u64, Relaxed);
            done = next;
        }
    }
}

/// The traces of whatever devices are heard right now.
#[derive(Clone, Debug, Default)]
pub struct Traces {
    levels: Arc<Levels>,
    /// By the id of each track, and by none for the mix.
    places: Arc<HashMap<Option<u64>, usize>>,
}

impl Traces {
    pub(crate) fn new(levels: &Arc<Levels>, strips: impl Iterator<Item = Option<u64>>) -> Self {
        Self {
            levels: Arc::clone(levels),
            places: Arc::new(strips.zip(0..).collect()),
        }
    }

    #[must_use]
    pub fn of(&self, strip: Option<u64>) -> Option<&Trace> {
        self.levels.trace(*self.places.get(&strip)?)
    }

    /// Listen to the mix, and to a track as well, or stop that.
    pub fn listen(&self, is_on: bool, track: Option<u64>) {
        let place = |strip| self.places.get(&strip).copied().filter(|_| is_on);
        let [mix, own] = &self.levels.ears;
        mix.listen_to(place(None));
        own.listen_to(track.and_then(|track| place(Some(track))));
    }

    #[must_use]
    pub fn mix_ear(&self) -> Option<&Ear> {
        self.places
            .contains_key(&None)
            .then(|| &self.levels.ears[0])
    }

    /// The one for the track that was chosen last.
    #[must_use]
    pub fn track_ear(&self) -> Option<&Ear> {
        self.places
            .contains_key(&None)
            .then(|| &self.levels.ears[1])
    }

    /// What is behind a device, by its id.
    #[must_use]
    pub fn behind(&self, device: u64) -> Option<&Tap> {
        self.levels.tap(device).map(Arc::as_ref)
    }

    /// Whether these are the traces of the same devices.
    #[must_use]
    pub fn are_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.levels, &other.levels)
    }
}

/// What somebody has seen of a trace. It stays when the devices behind it change, because
/// only what is new is taken over.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub columns: [[f32; 2]; COLUMNS],
    /// The column that was drawn last.
    pub head: usize,
    begun: u64,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            columns: [[0.0; 2]; COLUMNS],
            head: 0,
            begun: 0,
        }
    }
}

impl Seen {
    /// The loudest in the whole bar, which stands still while the bar repeats.
    #[must_use]
    pub fn loudest(&self) -> f32 {
        let ends = self.columns.iter().flatten();
        ends.fold(0.0, |loudest, end| loudest.max(end.abs()))
    }

    /// Another trace is looked at from now on. What it had drawn before is not new.
    pub fn switch(&mut self, to: &Trace) {
        self.begun = to.head.load(Relaxed) >> 8;
    }

    /// Take over what has been drawn since. `false` if that is nothing.
    pub fn look(&mut self, trace: &Trace) -> bool {
        let head = trace.head.load(Relaxed);
        let begun = head >> 8;
        let place = usize::try_from(head & PLACE).unwrap_or(0) % COLUMNS;
        let new = usize::try_from(begun.saturating_sub(self.begun)).unwrap_or(COLUMNS);
        // The last one of before has gone on since.
        for back in 0..=new.min(COLUMNS - 1) {
            let column = (place + COLUMNS - back) % COLUMNS;
            self.columns[column] = unpacked(trace.columns[column].load(Relaxed));
        }
        let has_moved = (self.head, self.begun) != (place, begun);
        (self.head, self.begun) = (place, begun);
        has_moved
    }
}
