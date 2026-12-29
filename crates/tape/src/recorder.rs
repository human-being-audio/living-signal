//! The thread that writes down what comes in.

use std::{
    collections::{BTreeMap, VecDeque},
    fmt,
    fs::File,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use sound::{Writer, make_last};

use crate::{Gap, Gaps, Inlet, Live, Moment, Shape, ear::Came, private, reel};

/// How often it looks for something to write.
const LOOKS: Duration = Duration::from_millis(50);

/// So much of what came in before somebody said that a tape begins is on it too, in
/// nanoseconds. People come in a little before the first beat.
const BEFORE: u64 = 1_000_000_000;

/// How far apart the moments are that are written down, in nanoseconds.
const NOTES: i64 = 100_000_000;

/// How often a file says how long it is, and how often it is certain to outlive the power.
const SETTLES: Duration = Duration::from_millis(500);
const LASTS: Duration = Duration::from_secs(5);

/// For how much longer it writes once the song has stopped. The last of what was played to
/// it is still on its way, and a clip can be pulled a little longer afterwards.
const AFTER: Duration = Duration::from_secs(2);

/// Nothing comes in for so many seconds: the device is gone, or the computer slept.
const GONE: f64 = 10.0;

/// So many seconds of room on the disk are said, and so few are the end.
const LITTLE: u64 = 600;
const NOTHING: u64 = 60;

/// What of an input goes onto a tape, and where that is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub path: PathBuf,
    /// Its first channel, and whether the one after it is the other side.
    pub first: u16,
    pub is_stereo: bool,
}

/// How a recording is going.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// How long it has been, while it goes on.
    pub seconds: Option<f64>,
    /// How many frames never got here, and in how many places. There is silence for them.
    /// Tapes that listen together miss the same ones, so those count once.
    pub lost: u64,
    pub places: u64,
    /// The same for all recordings that are over. It only ever goes up. One can end and the
    /// next one begin before anybody looks, and what was lost is still seen.
    pub lost_until_now: u64,
    pub places_until_now: u64,
    /// Where that is on each tape that misses any.
    pub gaps: BTreeMap<PathBuf, Arc<Gaps>>,
    /// So little room is left on the disk, in seconds.
    pub room: Option<u64>,
    /// Why it stopped by itself. What was written until then is there.
    pub problem: Option<String>,
}

enum Say {
    Start {
        track: Track,
        /// What came in last when it was said, in nanoseconds.
        since: u64,
        writing: Arc<()>,
    },
    Heard(Moment),
    /// Nothing more goes onto this one.
    End(PathBuf),
    /// The song has stopped.
    Stop,
    /// Tell when everything until now is on the disk.
    Settle(Sender<()>),
    /// Finish everything, and go. Others can still have a line then.
    Over,
}

/// How many bytes can still be written to where a file is, if that is known.
type Room = Box<dyn Fn(&Path) -> Option<u64> + Send>;

/// Writes down an input while the song plays. It goes on until this is dropped, and before
/// that everything is on the disk.
pub struct Recorder {
    say: Sender<Say>,
    state: Arc<Mutex<State>>,
    rate: u32,
    live: Live,
    thread: Option<JoinHandle<()>>,
    /// Each tape holds a copy from the request to the last write.
    writing: Arc<()>,
}

impl fmt::Debug for Recorder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recorder")
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

impl Recorder {
    #[must_use]
    pub fn new(inlet: Inlet, room: impl Fn(&Path) -> Option<u64> + Send + 'static) -> Self {
        let (say, said) = channel();
        let state = Arc::<Mutex<State>>::default();
        let rate = inlet.shape.rate;
        let live = inlet.live();
        let work = Work {
            inlet,
            said,
            waiting: VecDeque::new(),
            recent: VecDeque::new(),
            room: Box::new(room),
            state: Arc::clone(&state),
            on: vec![],
        };
        Self {
            say,
            state,
            rate,
            live,
            thread: Some(thread::spawn(move || work.go_on())),
            writing: Arc::default(),
        }
    }

    fn say(&self, say: Say) {
        let _it_has_ended = self.say.send(say);
    }

    /// Begin a tape, a second before this is said. Others that are being recorded go on.
    pub fn start(&self, track: Track) {
        self.say(Say::Start {
            track,
            since: self.live.last_came(),
            writing: Arc::clone(&self.writing),
        });
    }

    /// Including a request on its way in and the two seconds after a stop.
    #[must_use]
    pub fn is_writing(&self) -> bool {
        Arc::strong_count(&self.writing) > 1
    }

    /// Nothing more goes onto the tape in this file.
    pub fn end(&self, path: &Path) {
        self.say(Say::End(path.into()));
    }

    /// For whoever knows what is heard.
    #[must_use]
    pub fn line(&self) -> Line {
        Line(self.say.clone())
    }

    /// The song has stopped, so this is nearly over.
    pub fn stop(&self) {
        self.say(Say::Stop);
    }

    /// Wait until everything that has come in is on the disk.
    pub fn settle(&self) {
        self.line().settle();
    }

    /// How many frames of what is recorded are a second.
    #[must_use]
    pub const fn rate(&self) -> u32 {
        self.rate
    }

    #[must_use]
    pub fn state(&self) -> State {
        let state = self.state.lock();
        state.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Tells a recorder what is heard.
#[derive(Clone)]
pub struct Line(Sender<Say>);

impl fmt::Debug for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Line")
    }
}

impl Line {
    /// Wait until everything that has come in is on the disk.
    pub fn settle(&self) {
        let (tell, told) = channel();
        if self.0.send(Say::Settle(tell)).is_ok() {
            let _it_has_ended = told.recv();
        }
    }

    /// This frame of the song was at the edge of the hardware at this moment, by the clock
    /// that the [`Ear`](crate::Ear) is told. A few in a second are enough.
    pub fn heard(&self, frame: i64, nanos: u64) {
        if let Ok(nanos) = i64::try_from(nanos) {
            let _it_has_ended = self.0.send(Say::Heard(Moment { frame, nanos }));
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.say(Say::Over);
        if let Some(thread) = self.thread.take() {
            let _panicked = thread.join();
        }
    }
}

/// A tape that is being recorded: a file with sound and one with moments.
struct On {
    track: Track,
    file: Writer<File>,
    beside: BufWriter<File>,
    /// What all moments are counted from.
    began: i64,
    /// Frames until now, and when the next is due.
    frames: u64,
    due: Option<f64>,
    /// Which moment of what comes in was last written down.
    noted: Option<i64>,
    /// How long it goes on.
    until: Option<Instant>,
    /// When the files last said how long they are, and when that was safe.
    settled: Instant,
    lasting: Instant,
    _writing: Arc<()>,
}

struct Work {
    inlet: Inlet,
    said: Receiver<Say>,
    /// What was said and has no answer yet.
    waiting: VecDeque<Say>,
    /// What came in last, the oldest first.
    recent: VecDeque<Came>,
    room: Room,
    state: Arc<Mutex<State>>,
    on: Vec<On>,
}

impl Work {
    fn go_on(mut self) {
        loop {
            // The audio thread never wakes anyone, so this looks by itself.
            match self.said.recv_timeout(LOOKS) {
                Ok(say) => self.waiting.push_back(say),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let mut is_over = false;
            loop {
                // Whatever was there before it was said counts as before. A start has to wait
                // in the meantime, or the second before it would go.
                self.take_in();
                let Some(say) = self.waiting.pop_front() else {
                    break;
                };
                is_over |= matches!(say, Say::Over);
                self.answer(say);
            }
            if is_over {
                break;
            }
            self.end(|on| on.until.is_some_and(|until| Instant::now() >= until));
            self.keep();
        }
        self.take_in();
        self.end(|_| true);
    }

    fn answer(&mut self, say: Say) {
        match say {
            Say::Start { track, writing, .. } => {
                self.end(|on| on.track.path == track.path);
                let is_first = self.on.is_empty();
                self.tell(|state| {
                    if is_first {
                        *state = State {
                            lost_until_now: state.lost_until_now,
                            places_until_now: state.places_until_now,
                            ..State::default()
                        };
                    }
                    state.gaps.remove(&track.path);
                });
                match self.begin(track, writing, is_first) {
                    Ok(on) => self.on.push(on),
                    Err(error) => self.fail(&error),
                }
                self.is_there_room();
            }
            Say::Heard(moment) => self.each(|on| on.note("out", moment)),
            Say::End(path) => self.end(|on| on.track.path == path),
            Say::Stop => {
                let until = Instant::now() + AFTER;
                self.on.iter_mut().for_each(|on| on.until = Some(until));
            }
            Say::Settle(tell) => {
                self.each(|on| on.settle(false));
                let _nobody_waits = tell.send(());
            }
            Say::Over => {}
        }
    }

    /// A tape with what came in right before it. What is missing there has been counted if
    /// another one is on.
    fn begin(&self, track: Track, writing: Arc<()>, is_first: bool) -> io::Result<On> {
        let mut on = On::new(track, self.inlet.shape, writing)?;
        for some in &self.recent {
            if let Some(gap) = on.hear(some, self.inlet.shape)? {
                self.miss(&on.track.path, gap, is_first);
            }
        }
        Ok(on)
    }

    /// Say where something is missing on a tape.
    fn miss(&self, path: &Path, gap: Gap, counts: bool) {
        self.tell(|state| {
            Arc::make_mut(state.gaps.entry(path.into()).or_default()).add(gap);
            if counts {
                state.lost += gap.frames;
                state.places += 1;
            }
        });
    }

    /// Write down what has come, and give back what it came in once it is old.
    fn take_in(&mut self) {
        let shape = self.inlet.shape;
        while let Ok(some) = self.inlet.full.pop() {
            // This looks after it has come, and not before. So whatever is said later has its
            // second before it, even if this thread is held up right here.
            self.waiting.extend(self.said.try_iter());
            let mut missing = vec![];
            self.each(|on| {
                let gap = on.hear(&some, shape)?;
                missing.extend(gap.map(|gap| (on.track.path.clone(), gap)));
                Ok(())
            });
            for (at, (path, gap)) in missing.iter().enumerate() {
                self.miss(path, *gap, at == 0);
            }
            self.recent.push_back(some);
            self.let_go();
        }
        // One that waited may have its answer now.
        self.let_go();
        #[expect(clippy::cast_precision_loss, reason = "it is only shown")]
        let seconds = |on: &On| on.frames as f64 / f64::from(shape.rate.max(1));
        let seconds = self.on.iter().map(seconds).reduce(f64::max);
        self.tell(|state| state.seconds = seconds);
    }

    /// Give back what is more than a second older than the newest, and than any start that
    /// waits. So the newest always stays, even if it is much older than the start. Only from
    /// there can anybody tell what is missing after it.
    fn let_go(&mut self) {
        let newest = self.recent.back().map(|some| some.nanos);
        let starts = self.waiting.iter().filter_map(|say| match say {
            Say::Start { since, .. } => Some(*since),
            _ => None,
        });
        let since = starts.chain(newest).min().unwrap_or_default();
        let old = since.saturating_sub(BEFORE);
        while let Some(some) = self.recent.pop_front_if(|some| some.nanos < old) {
            some.give_back();
        }
    }

    /// Now and then have the files say how long they are.
    fn keep(&mut self) {
        let mut lasts = false;
        self.each(|on| {
            if on.settled.elapsed() < SETTLES {
                return Ok(());
            }
            let now = on.lasting.elapsed() >= LASTS;
            lasts |= now;
            on.settle(now)
        });
        if lasts {
            self.is_there_room();
        }
    }

    fn is_there_room(&mut self) {
        let Some(on) = self.on.first() else { return };
        let Some(room) = (self.room)(&on.track.path) else {
            return;
        };
        let sides: u64 = self.on.iter().map(|on| on.track.sides() as u64).sum();
        let seconds = room / (sides * 4 * u64::from(self.inlet.shape.rate)).max(1);
        self.tell(|state| state.room = (seconds < LITTLE).then_some(seconds));
        if seconds < NOTHING {
            self.end(|_| true);
            let why = "the disk is full. What was recorded until now is kept";
            self.tell(|state| state.problem = Some(why.into()));
        }
    }

    /// Finish some of them.
    fn end(&mut self, which: impl Fn(&On) -> bool) {
        let ending: Vec<_> = self.on.extract_if(.., |on| which(on)).collect();
        let is_last = !ending.is_empty() && self.on.is_empty();
        for mut on in ending {
            if let Err(error) = on.settle(true) {
                self.fail(&error);
            }
        }
        if is_last {
            self.is_over();
        }
    }

    /// Nothing is recorded any more. What was lost is known now.
    fn is_over(&self) {
        self.tell(|state| {
            state.seconds = None;
            state.lost_until_now += state.lost;
            state.places_until_now += state.places;
        });
    }

    /// What goes wrong with one ends it. What is on the disk stays there.
    fn each(&mut self, mut what: impl FnMut(&mut On) -> io::Result<()>) {
        let mut failed = None;
        self.on.retain_mut(|on| {
            let done = what(on);
            done.map_err(|error| failed = Some(error)).is_ok()
        });
        if let Some(error) = failed {
            self.fail(&error);
            if self.on.is_empty() {
                self.is_over();
            }
        }
    }

    fn fail(&self, error: &io::Error) {
        self.tell(|state| state.problem = Some(error.to_string()));
    }

    fn tell(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

impl Track {
    const fn sides(&self) -> usize {
        if self.is_stereo { 2 } else { 1 }
    }
}

impl On {
    fn new(track: Track, shape: Shape, writing: Arc<()>) -> io::Result<Self> {
        // A new one with the name of an old one begins again.
        reel::Tape::forget(&track.path)?;
        let sides = if track.is_stereo { 2 } else { 1 };
        let now = Instant::now();
        Ok(Self {
            file: Writer::new(private::create(&track.path)?, shape.rate, sides)?,
            beside: BufWriter::new(private::create(&reel::beside(&track.path))?),
            track,
            began: 0,
            frames: 0,
            due: None,
            noted: None,
            until: None,
            settled: now,
            lasting: now,
            _writing: writing,
        })
    }

    /// Write some down, and say what never came before it.
    fn hear(&mut self, some: &Came, shape: Shape) -> io::Result<Option<Gap>> {
        let rate = f64::from(shape.rate.max(1));
        let nanos = i64::try_from(some.nanos).unwrap_or(i64::MAX);
        if self.due.is_none() {
            self.began = nanos;
        }
        #[expect(clippy::cast_precision_loss, reason = "a day fits exactly")]
        let now = nanos.saturating_sub(self.began) as f64;
        let late = self.due.map_or(0.0, |due| (now - due) * rate / 1e9);
        let frames = some.frames;
        #[expect(clippy::cast_precision_loss, reason = "it is at most 1024")]
        let count = frames as f64;
        // The missing buffer can be shorter than the one that follows it.
        // Even 32 frames are well clear of the uncertainty of the clocks.
        let lost = if late > 24.0 { late.round() } else { 0.0 };
        if lost > GONE * rate {
            return Err(io::Error::other(
                "nothing came in for a while. What was recorded until then is kept",
            ));
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is a few seconds"
        )]
        let lost = lost as usize;
        let sides = self.track.sides();
        let gap = (lost > 0).then(|| Gap {
            first: i64::try_from(self.frames).unwrap_or(i64::MAX),
            frames: lost as u64,
        });
        if let Some(Gap { first, frames }) = gap {
            // This is there first. If the program stops in between, the tape ends before
            // it. The other way round nobody could tell this silence from what was played.
            writeln!(self.beside, "lost {first} {frames}")?;
            self.beside.flush()?;
            self.file
                .write_samples(std::iter::repeat_n(0.0, lost * sides))?;
            self.frames += frames;
        }
        if self
            .noted
            .is_none_or(|noted| nanos.saturating_sub(noted) >= NOTES)
        {
            self.noted = Some(nanos);
            let frame = i64::try_from(self.frames).unwrap_or(i64::MAX);
            self.note("in", Moment { frame, nanos })?;
        }
        let first = usize::from(self.track.first);
        let pairs = some.pair(first);
        if self.track.is_stereo {
            self.file.write_samples(pairs.flatten())?;
        } else {
            self.file.write_samples(pairs.map(|[left, _]| left))?;
        }
        self.frames += frames as u64;
        self.due = Some(now + count * 1e9 / rate);
        Ok(gap)
    }

    fn note(&mut self, what: &str, Moment { frame, nanos }: Moment) -> io::Result<()> {
        writeln!(self.beside, "{what} {frame} {nanos}")
    }

    fn settle(&mut self, lasts: bool) -> io::Result<()> {
        self.settled = Instant::now();
        self.file.settle()?;
        self.beside.flush()?;
        if lasts {
            self.lasting = self.settled;
            make_last(self.file.get())?;
            make_last(self.beside.get_ref())?;
        }
        Ok(())
    }
}
