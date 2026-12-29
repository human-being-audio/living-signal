mod preference;
mod requests;

use std::{
    path::Path,
    sync::{Arc, Mutex, OnceLock, PoisonError},
    thread::{self, JoinHandle},
    time::Duration,
};

use host::{AudioInput, AudioOutput, HostError, Meter, Output};
use requests::Requests;
use studio::{AudioHealth, Buffer, Destination, Input, Listener, Opening, Show, Sounds, Venue};
use tape::{Shape, ear};

/// The longest between two steps while anything sounds. It has 50 ms before a note
/// would be late.
const STEP: Duration = Duration::from_millis(4);

/// How often an open input is asked if it still works.
const LOOK: Duration = Duration::from_millis(100);

/// Until there is a sound card to ask.
const USUAL: u32 = 48_000;

/// Old streams must release the sound card before a different buffer
/// size or output is requested. Only the threads that open devices wait here.
#[derive(Debug, Default)]
struct Streams {
    closing: Arc<Mutex<Vec<JoinHandle<()>>>>,
    open: Vec<JoinHandle<()>>,
}

impl Streams {
    fn next(&mut self) {
        self.closing = Arc::new(Mutex::new(std::mem::take(&mut self.open)));
    }

    fn start(&mut self, work: impl FnOnce() + Send + 'static) {
        self.open.retain(|handle| !handle.is_finished());
        let closing = Arc::clone(&self.closing);
        self.open.push(thread::spawn(move || {
            let mut old = closing.lock().unwrap_or_else(PoisonError::into_inner);
            for handle in old.drain(..) {
                let _ended = handle.join();
            }
            drop(old);
            work();
        }));
    }
}

/// The sound card of this computer, or whichever of them was chosen.
#[derive(Debug)]
pub struct Speakers {
    sample_rate: u32,
    streams: Streams,
    requests: Requests,
    meter: Arc<OnceLock<Arc<Meter>>>,
}

impl Speakers {
    #[must_use]
    pub fn new() -> Self {
        Self::with(Requests::default())
    }

    /// Keep the last working requests in a folder of this computer.
    #[must_use]
    pub fn remembering(folder: &Path) -> Self {
        Self::with(Requests::read(folder))
    }

    fn with(requests: Requests) -> Self {
        let mut speakers = Self {
            sample_rate: USUAL,
            streams: Streams::default(),
            requests,
            meter: Arc::default(),
        };
        speakers.look_again();
        speakers
    }

    /// The next streams wait until those that are open have let go.
    fn close(&mut self) {
        self.requests.confirm(self.audio_health().frames);
        self.meter = Arc::default();
        self.streams.next();
    }
}

impl Drop for Speakers {
    fn drop(&mut self) {
        self.requests.confirm(self.audio_health().frames);
        self.requests.save();
    }
}

/// All there are now. Asking doesn't open any.
fn outputs() -> Vec<studio::Output> {
    let output = |output: AudioOutput| studio::Output {
        id: output.id,
        name: output.name,
        channels: output.channels,
        is_system: output.is_system,
    };
    AudioOutput::all().into_iter().map(output).collect()
}

/// Finding it doesn't make it play.
fn find(to: &Destination, frames: u32) -> Result<Output, HostError> {
    match to {
        Destination::System => Output::with_buffer(frames),
        Destination::Pair(pair) => Output::on(&pair.output, pair.first, frames),
    }
}

impl Default for Speakers {
    fn default() -> Self {
        Self::new()
    }
}

impl Venue for Speakers {
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn buffer(&self) -> Buffer {
        self.requests.buffer.request
    }

    fn set_buffer(&mut self, buffer: Buffer) {
        self.close();
        self.requests.buffer.request = buffer;
    }

    fn audio_health(&self) -> AudioHealth {
        let Some(meter) = self.meter.get() else {
            return AudioHealth::default();
        };
        let (frames, missed, dropouts) = meter.health();
        AudioHealth {
            frames,
            missed,
            dropouts,
        }
    }

    fn look_again(&mut self) {
        self.requests.look(self.audio_health().frames, outputs);
        self.meter = Arc::default();
        let output = find(&self.requests.goes, self.buffer().frames());
        self.sample_rate = output.map_or(USUAL, |output| output.sample_rate());
    }

    fn outputs(&self) -> Vec<studio::Output> {
        outputs()
    }

    fn output(&self) -> Destination {
        self.requests.output.request.clone()
    }

    fn set_output(&mut self, output: Destination) {
        self.close();
        self.requests.output.request = output;
    }

    fn goes_to(&self) -> Destination {
        self.requests.goes.clone()
    }

    fn inputs(&self) -> Vec<Input> {
        let input = |input: AudioInput| Input {
            id: input.id,
            name: input.name,
            channels: input.channels,
        };
        AudioInput::all().into_iter().map(input).collect()
    }

    fn listen(&mut self, input: &str) -> Listener {
        let (listener, opening) = Listener::new();
        let (input, rate) = (input.to_owned(), self.sample_rate);
        let frames = self.buffer().frames();
        // The system can ask somebody first whether it may.
        self.streams.start(move || {
            if opening.is_wanted_after(Duration::ZERO)
                && let Err(error) = listen(&input, rate, frames, &opening)
            {
                opening.fail(error.to_string());
            }
        });
        listener
    }

    fn room(&self) -> fn(&Path) -> Option<u64> {
        host::room
    }

    fn begin(&mut self, mut show: Show, sounds: Sounds) {
        let ready_for = self.sample_rate;
        let meter = Arc::clone(&self.meter);
        let (to, frames) = (self.goes_to(), self.buffer().frames());
        self.streams.start(move || {
            let output = find(&to, frames);
            let played =
                output.and_then(|output| play(&mut show, sounds, ready_for, output, &meter));
            match played {
                Ok(()) => {}
                Err(HostError::Gone) => show.fail(gone(&to)),
                Err(error) => show.fail(error.to_string()),
            }
        });
    }
}

/// Listen for as long as anyone wants it.
fn listen(input: &str, rate: u32, frames: u32, opening: &Opening) -> Result<(), HostError> {
    let begin = |rate, channels| {
        let (mut ear, inlet) = ear(Shape { rate, channels });
        opening.open(inlet);
        move |samples: &[f32], nanos| ear.hear(samples, nanos)
    };
    let listening = AudioInput::open_with_buffer(input, rate, frames, begin)?;
    while opening.is_wanted_after(LOOK) {
        if let Some(error) = listening.failed() {
            return Err(error);
        }
    }
    Ok(())
}

/// Say which one it was. By then nobody can ask it for its name.
fn gone(to: &Destination) -> String {
    format!("{} isn't there any more", to.name())
}

/// Play a show to its end.
fn play(
    show: &mut Show,
    mut sounds: Sounds,
    rate: u32,
    output: Output,
    meter: &OnceLock<Arc<Meter>>,
) -> Result<(), HostError> {
    if output.sample_rate() != rate {
        return Err(HostError::Changed);
    }
    let playing = output.play(move |out, request| {
        sounds.fill_part(
            out,
            request.heard,
            request.began,
            request.frames,
            request.offset,
        );
    })?;
    let _first = meter.set(playing.meter());
    while show.step() {
        if let Some(error) = playing.failed() {
            return Err(error);
        }
        show.rest(STEP);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
