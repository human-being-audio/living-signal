use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use headless::Frame;

use tape::{Ear, Shape, ear};

use crate::{
    AudioHealth, Buffer, Controller, Destination, Input, Listener, Midi, Opening, Output, Show,
    Sounds, Venue,
};

/// How many frames pass at a time.
const BLOCK: usize = 480;

/// The controller clock rounds down to a whole frame. Round up to
/// the first nanosecond of the next one, even for a short buffer.
fn buffer_time(frames: usize) -> Duration {
    let nanos = (frames as u64 * 1_000_000_000).div_ceil(u64::from(Rehearsal::SAMPLE_RATE));
    Duration::from_nanos(nanos)
}

/// What the inputs hear while a block passes.
enum Heard<'a> {
    Speakers,
    These(&'a [Frame]),
    /// It never gets here.
    Nothing,
}

/// Somewhere to play with nobody listening, where time only passes when it is
/// told to. For tests and pictures.
#[derive(Clone, Default)]
pub struct Rehearsal {
    /// One can still be fading out while the next project is open.
    on: Rc<RefCell<Vec<(Show, Sounds)>>>,
    heard: Rc<RefCell<Vec<Frame>>>,
    /// Microphones in front of the speakers.
    ears: Rc<RefCell<Vec<(Ear, Opening)>>>,
    buffer: Rc<Cell<Option<Buffer>>>,
    health: Rc<Cell<AudioHealth>>,
    outputs: Rc<RefCell<Outputs>>,
    /// How many frames have passed.
    passed: Rc<Cell<u64>>,
    /// End of the last buffer on the clock used for controller receipt.
    boundary: Rc<Cell<Option<Instant>>>,
    files: Arc<Mutex<()>>,
}

/// Outputs that only exist here.
struct Outputs {
    there: Vec<Output>,
    asked: Destination,
    /// Where it went the last time that anybody looked.
    goes: Destination,
}

impl Default for Outputs {
    fn default() -> Self {
        let output = |id: &str, name: &str, channels| Output {
            id: id.into(),
            name: name.into(),
            channels,
            is_system: id == "speakers",
        };
        Self {
            there: vec![
                output("speakers", "Speakers", 2),
                output("interface", "Interface", 8),
            ],
            asked: Destination::System,
            goes: Destination::System,
        }
    }
}

impl fmt::Debug for Rehearsal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rehearsal").finish_non_exhaustive()
    }
}

impl Rehearsal {
    pub const SAMPLE_RATE: u32 = 48_000;

    fn frames(&self) -> usize {
        self.buffer
            .get()
            .map_or(BLOCK, |buffer| buffer.frames() as usize)
    }

    /// Let the output report trouble, without a real dropout.
    pub fn faults(&self, missed: u32, dropouts: u32) {
        self.health.set(AudioHealth {
            missed,
            dropouts,
            ..self.health.get()
        });
    }

    /// Let time pass in whole buffers. Until a size is chosen each takes 10 ms.
    pub fn wait(&self, frames: usize) {
        for _ in 0..frames / self.frames() {
            self.block(&Heard::Speakers);
        }
    }

    /// Receive a message at the end of the last buffer, however long drawing took.
    pub fn say(&self, controller: &Controller, midi: Midi) {
        controller.say_at(midi, self.boundary.get().unwrap_or_else(Instant::now));
    }

    /// Let the same time pass, but what the inputs hear meanwhile is lost.
    pub fn lose(&self, frames: usize) {
        for _ in 0..frames / self.frames() {
            self.block(&Heard::Nothing);
        }
    }

    /// Let the same time pass, but feed the inputs these samples instead
    /// of the output. As with [`Self::wait`], only whole blocks count.
    pub fn feed(&self, frames: &[Frame]) {
        for block in frames.chunks_exact(self.frames()) {
            self.block(&Heard::These(block));
        }
    }

    fn block(&self, input: &Heard<'_>) {
        const MAX: usize = Buffer::Frames1024.frames() as usize;
        let mut on = self.on.borrow_mut();
        let now = self.passed.get();
        let frames = self.frames();
        self.passed.set(now + frames as u64);
        if !on.is_empty() {
            self.health.set(AudioHealth {
                frames: u32::try_from(frames).unwrap_or_default(),
                ..self.health.get()
            });
        }
        let nanos = 1_000 + now * 1_000_000_000 / u64::from(Self::SAMPLE_RATE);
        let span = buffer_time(frames);
        let whole = &mut [[0.0; 2]; MAX][..frames];
        on.retain_mut(|(show, sounds)| {
            let more = show.step();
            let block = &mut [[0.0; 2]; MAX][..frames];
            let began = Instant::now();
            sounds.fill_part(block, nanos, began, frames, 0);
            self.boundary.set(Some(began + span));
            for (whole, part) in whole.iter_mut().zip(block) {
                *whole = [whole[0] + part[0], whole[1] + part[1]];
            }
            more
        });
        match input {
            Heard::Speakers => self.listen_in(whole, nanos),
            Heard::These(frames) => self.listen_in(frames, nanos),
            Heard::Nothing => {}
        }
        self.heard.borrow_mut().extend_from_slice(whole);
    }

    /// Whoever listens hears what comes out of the speakers, on every channel, at the very
    /// moment that it does.
    fn listen_in(&self, whole: &[Frame], nanos: u64) {
        let mut ears = self.ears.borrow_mut();
        ears.retain(|(_, opening)| opening.is_wanted_after(Duration::ZERO));
        for (ear, _) in ears.iter_mut() {
            let sides = whole.iter().flat_map(|&[left, right]| [left, right]);
            ear.hear(&sides.collect::<Vec<_>>(), nanos);
        }
        // Who writes it down goes by the clock on the wall.
        let every_second = nanos / 1_000_000_000
            != (1_000 + self.passed.get() * 1_000_000_000 / u64::from(Self::SAMPLE_RATE))
                / 1_000_000_000;
        if every_second && !ears.is_empty() {
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// No files are made for a take or an export until what this returns is dropped, however
    /// fast the computer is.
    pub fn hold_files(&self) -> MutexGuard<'_, ()> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every input stops for some reason.
    pub fn unplug(&self, why: &str) {
        for (_, opening) in self.ears.borrow_mut().drain(..) {
            opening.fail(why.into());
        }
    }

    /// There are other outputs from now on. What plays goes on.
    pub fn has_outputs(&self, outputs: Vec<Output>) {
        self.outputs.borrow_mut().there = outputs;
    }

    /// The output that plays is gone, for some reason.
    pub fn pull_out(&self, why: &str) {
        for (mut show, _) in self.on.borrow_mut().drain(..) {
            show.fail(why.into());
        }
    }

    /// The old stream plays the closing fade with its own buffer size.
    fn close(&self) {
        for _ in 0..=(headless::FADE as usize).div_ceil(self.frames()) {
            if !self.is_on() {
                break;
            }
            self.block(&Heard::Speakers);
        }
        self.health.set(AudioHealth::default());
    }

    /// How many inputs are open.
    #[must_use]
    pub fn open_inputs(&self) -> usize {
        let mut ears = self.ears.borrow_mut();
        ears.retain(|(_, opening)| opening.is_wanted_after(Duration::ZERO));
        ears.len()
    }

    /// Everything that has been heard since the last time.
    #[must_use]
    pub fn heard(&self) -> Vec<Frame> {
        std::mem::take(&mut *self.heard.borrow_mut())
    }

    /// Whether the sound card is open, for a song or for whoever plays by hand.
    #[must_use]
    pub fn is_on(&self) -> bool {
        !self.on.borrow().is_empty()
    }
}

impl Venue for Rehearsal {
    fn sample_rate(&self) -> u32 {
        Self::SAMPLE_RATE
    }

    fn buffer(&self) -> Buffer {
        self.buffer.get().unwrap_or_default()
    }

    fn set_buffer(&mut self, buffer: Buffer) {
        self.close();
        self.buffer.set(Some(buffer));
    }

    fn audio_health(&self) -> AudioHealth {
        self.health.get()
    }

    fn look_again(&mut self) {
        let mut outputs = self.outputs.borrow_mut();
        let goes = outputs.asked.among(&outputs.there);
        outputs.goes = goes.unwrap_or_default();
    }

    fn outputs(&self) -> Vec<Output> {
        self.outputs.borrow().there.clone()
    }

    fn output(&self) -> Destination {
        self.outputs.borrow().asked.clone()
    }

    fn set_output(&mut self, output: Destination) {
        self.close();
        self.outputs.borrow_mut().asked = output;
    }

    fn goes_to(&self) -> Destination {
        self.outputs.borrow().goes.clone()
    }

    fn inputs(&self) -> Vec<Input> {
        let input = |id: &str, name: &str| Input {
            id: id.into(),
            name: name.into(),
            channels: 2,
        };
        vec![input("room", "Room"), input("line", "Line in")]
    }

    fn listen(&mut self, input: &str) -> Listener {
        if self.inputs().iter().all(|there| there.id != input) {
            return Listener::never("the input isn't there any more");
        }
        let (listener, opening) = Listener::new();
        let (ear, inlet) = ear(Shape {
            rate: Self::SAMPLE_RATE,
            channels: 2,
        });
        opening.open(inlet);
        self.ears.borrow_mut().push((ear, opening));
        listener
    }

    fn files(&self) -> Option<Arc<Mutex<()>>> {
        Some(self.files.clone())
    }

    fn begin(&mut self, show: Show, sounds: Sounds) {
        self.health.set(AudioHealth::default());
        self.on.borrow_mut().push((show, sounds));
    }
}

#[test]
fn a_rehearsed_press_is_at_the_first_nanosecond_of_the_next_buffer() {
    let clock = crate::clock::Clock::new();
    let start = Instant::now();
    for buffer in Buffer::ALL {
        let frames = buffer.frames();
        clock.tell(0, frames, start, 0);
        let end = start + buffer_time(frames as usize);
        let frame = |when| clock.at(when, 48_000).expect("a buffer is playing").sound;
        assert_eq!(frame(end), i64::from(frames));
        let before = end.checked_sub(Duration::from_nanos(1)).unwrap();
        assert_eq!(frame(before), i64::from(frames) - 1);
    }
}
