//! A source that plays an input at the moment a track needs it. Only stages listen.
//! An offline session and a new engine warming up have no live past to play.

mod feedback;

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
};

use engine::{Frame, Inputs, Now, Outputs, Processor};
use tape::{Live, Reader};

use crate::Likeness;
use feedback::Guard;

/// The sound card's next request. It tells this on the same audio thread that
/// reads it, before entering the stage. A stage may split one request many times.
#[derive(Debug, Default)]
pub struct Callback {
    heard: AtomicU64,
    frames: AtomicUsize,
    number: AtomicU64,
}

impl Callback {
    /// When the first frame will be heard, in nanoseconds, and how many to play.
    pub fn tell(&self, heard: u64, frames: usize) {
        self.heard.store(heard, Relaxed);
        self.frames.store(frames, Relaxed);
        self.number.fetch_add(1, Relaxed);
    }
}

#[derive(Debug, Default)]
struct Status {
    delay: AtomicU64,
    devices: AtomicU32,
    stopped: AtomicBool,
    tripped: AtomicBool,
}

type Path = (u32, Option<(String, u32)>);

/// One way from an input into a track. Keep it across edits until it is turned off.
#[derive(Clone, Debug)]
pub struct Monitor {
    live: Live,
    first: u16,
    is_stereo: bool,
    rate: u32,
    callback: Arc<Callback>,
    status: Arc<Status>,
    /// Set while building the rig and read by the studio. The processor has no
    /// reference to this.
    path: Arc<Mutex<Path>>,
}

impl Monitor {
    /// The channels to hear, the output rate and the clock of its sound card.
    #[must_use]
    pub fn new(
        live: Live,
        first: u16,
        is_stereo: bool,
        rate: u32,
        callback: Arc<Callback>,
    ) -> Self {
        Self {
            live,
            first,
            is_stereo,
            rate,
            callback,
            status: Arc::default(),
            path: Arc::default(),
        }
    }

    /// The delay from input to engine in milliseconds, once it is playing.
    #[must_use]
    pub fn delay(&self) -> Option<f64> {
        let delay = self.status.delay.load(Relaxed);
        (delay != 0).then(|| f64::from_bits(delay))
    }

    /// The rest of the way through the latest rig, in frames. Includes the largest
    /// contribution by a single device along that way, if any.
    #[must_use]
    pub fn path(&self) -> (u32, Option<(String, u32)>) {
        self.path
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn set_path(&self, frames: u32, largest: Option<(u32, &str)>) {
        let slow = largest.map(|(count, name)| (name.to_owned(), count));
        let mut path = self
            .path
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *path = (frames, slow);
        self.status.devices.store(frames, Relaxed);
    }

    /// Whether feedback was suspected and monitoring has stopped.
    #[must_use]
    pub fn tripped(&self) -> bool {
        self.status.tripped.load(Relaxed)
    }

    /// Fade out in every engine using this source, even during a handover.
    pub fn stop(&self) {
        self.status.stopped.store(true, Relaxed);
    }

    pub(crate) fn likeness(&self, track: u64) -> Likeness {
        // The old source keeps its status alive as long as it could be shared.
        Likeness {
            id: track,
            made_from: format!("monitor {:p}", Arc::as_ptr(&self.status)),
        }
    }

    pub(crate) fn source(&self, on_stage: Arc<AtomicBool>) -> Source {
        Source {
            reader: self.live.reader(self.first, self.is_stereo, self.rate),
            status: Arc::clone(&self.status),
            callback: Arc::clone(&self.callback),
            on_stage,
            guard: Guard::new(self.rate),
            number: 0,
            used: 0,
            frames: 0,
            catching_up: false,
            fade: Fade::default(),
        }
    }
}

pub(crate) type Monitors = BTreeMap<u64, Monitor>;

const FADE: u16 = 64;

#[derive(Default)]
struct Fade {
    last: Frame,
    from: Frame,
    left: u16,
    open: bool,
}

impl Fade {
    fn start(&mut self) {
        self.from = self.last;
        self.left = FADE;
    }

    fn play(&mut self, sample: Option<Frame>) -> Frame {
        if self.open != sample.is_some() {
            self.open = sample.is_some();
            self.start();
        }
        let mut frame = sample.unwrap_or_default();
        if self.left > 0 {
            self.left -= 1;
            let old = f32::from(self.left) / f32::from(FADE);
            for (out, from) in frame.iter_mut().zip(self.from) {
                *out = (1.0 - old) * *out + old * from;
            }
        }
        self.last = frame;
        frame
    }
}

pub(crate) struct Source {
    reader: Reader,
    status: Arc<Status>,
    callback: Arc<Callback>,
    on_stage: Arc<AtomicBool>,
    guard: Guard,
    number: u64,
    used: usize,
    frames: usize,
    catching_up: bool,
    fade: Fade,
}

impl Source {
    fn begin(&mut self, number: u64) {
        let rushed = self.used > self.frames;
        if self.used != self.frames || self.catching_up || number != self.number.wrapping_add(1) {
            self.reader.reset();
            self.fade.start();
        }
        self.catching_up = rushed;
        self.number = number;
        self.frames = self.callback.frames.load(Relaxed);
        self.used = 0;
        if !rushed {
            self.reader
                .begin(self.callback.heard.load(Relaxed), self.frames);
            if let Some(delay) = self.reader.delay() {
                self.guard
                    .wait_for(delay, self.status.devices.load(Relaxed));
            }
            let delay = self.reader.delay().map_or(0, f64::to_bits);
            self.status.delay.store(delay, Relaxed);
        }
    }

    fn fill(&mut self, out: &mut [Frame]) {
        if !self.on_stage.load(Relaxed) {
            out.fill([0.0; 2]);
            return;
        }
        let number = self.callback.number.load(Relaxed);
        let stopped = self.status.stopped.load(Relaxed) || self.status.tripped.load(Relaxed);
        if !stopped && number != self.number {
            self.begin(number);
        }
        // A second engine can ask for more than a whole callback while catching up.
        // Wait until one request fits again before returning to the live sound.
        let room = self.frames.saturating_sub(self.used);
        let play = if stopped || self.catching_up {
            0
        } else {
            room.min(out.len())
        };
        self.used = self.used.saturating_add(out.len());
        let (live, extra) = out.split_at_mut(play);
        for frame in live {
            let sample = self.reader.next_frame();
            *frame = self.fade.play(self.guard.allows(sample).then_some(sample));
        }
        if self.guard.tripped() {
            self.status.tripped.store(true, Relaxed);
        }
        for frame in extra {
            *frame = self.fade.play(None);
        }
    }
}

impl Processor for Source {
    fn process(&mut self, _: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        self.fill(outputs.audio(0));
    }

    fn remembers(&self) -> Option<u32> {
        // The next input can arrive even when the song is at rest.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tape::{Shape, ear};

    #[test]
    fn when_an_engine_runs_fast_the_input_fades_until_the_engine_is_back_in_time() {
        let (mut ear, inlet) = ear(Shape {
            rate: 48_000,
            channels: 1,
        });
        let callback = Arc::default();
        let monitor = Monitor::new(inlet.live(), 0, false, 48_000, Arc::clone(&callback));
        let mut source = monitor.source(Arc::new(AtomicBool::new(true)));
        let mut number = 0;
        let mut tell = |level| {
            ear.hear(&[level; 240], number * 5_000_000);
            number += 1;
            callback.tell(number * 5_000_000, 240);
        };
        for _ in 0..6 {
            tell(0.125);
            source.fill(&mut [[0.0; 2]; 240]);
        }
        let mut out = [[0.0; 2]; 240];
        source.fill(&mut out);
        assert!(out[0][0] > 0.12);
        assert_eq!(out.last(), Some(&[0.0; 2]));
        for _ in 0..5 {
            tell(-0.125);
            for _ in 0..2 {
                source.fill(&mut out);
                assert_eq!(out, [[0.0; 2]; 240]);
            }
        }
        tell(-0.125);
        source.fill(&mut out);
        assert_eq!(out, [[0.0; 2]; 240]);
        tell(-0.125);
        source.fill(&mut out);
        assert!(out[0][0].abs() < 0.003);
        assert_eq!(out.last(), Some(&[-0.125; 2]));
        // It was asked for too few frames. Resume with a fade to the new position.
        tell(-0.125);
        source.fill(&mut out[..80]);
        tell(0.125);
        source.fill(&mut out);
        assert!(out[0][0] < -0.12);
        assert_eq!(out.last(), Some(&[0.125; 2]));
    }
}
