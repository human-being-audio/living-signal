use std::{fmt, sync::Arc, time::Duration};

use timing::{Latency, Meter};
use touch::{Tuning, Velocity};

use crate::{
    halves::{Answer, Ask, halves},
    processor::Frame,
    shared::{Said, State, Turn},
};

/// A device that works somewhere else, such as a plugin in a process of its own.
/// It is asked first and answers later, so that many can work at the same time.
///
/// Everything is called on the audio thread, so it never allocates or locks.
pub trait Remote: fmt::Debug + Send + Sync {
    /// How many frames later than what it hears its sound comes.
    fn latency(&self) -> Latency;

    /// Fixed for the lifetime of this instance. The ordinary way
    /// through a chain always has a pair, even when silent.
    fn ports(&self) -> &crate::AudioPorts {
        static EMPTY: crate::AudioPorts = crate::AudioPorts::EMPTY;
        &EMPTY
    }

    /// Give it something to work on, and don't wait for it. `told` is in time
    /// order. Returns what to ask for the answer with, or `None` if it can't take
    /// any more yet.
    fn ask(&self, piece: &Piece, heard: &[Frame], told: &[Told]) -> Option<u32>;

    /// The main pair followed by the connected inputs, in order.
    fn ask_all(&self, piece: &Piece, heard: &[&[Frame]], told: &[Told]) -> Option<u32> {
        let [main] = heard else { return None };
        self.ask(piece, main, told)
    }

    /// Wait for an answer, but no longer than this. `false` if it is not there in
    /// time, or if all it says is that it failed. Then `out` is left as it was.
    fn answer(&self, ticket: u32, out: &mut [Frame], patience: Duration) -> bool;

    /// Read another pair of a successful reply without waiting.
    /// `index` counts the extra outputs alone, starting at zero.
    fn extra(&self, _ticket: u32, _index: usize, _out: &mut [Frame]) -> bool {
        false
    }

    /// Called once, immediately after a successful answer. Only
    /// changes applied by the processor to this piece belong here.
    fn gestures(&self, _ticket: u32, _reply: &mut crate::Feedback) {}

    /// Whether it needs to be asked for nothing more until it hears something or
    /// is told something, as far as it said with its last answer.
    fn rests(&self) -> bool {
        true
    }
}

/// Where in time a stretch of sound belongs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Piece {
    /// Goes up by one with every frame, unless something is skipped or it wasn't
    /// asked for anything for a while.
    pub steady: u64,
    /// Nothing before this has anything to do with it.
    pub starts_over: bool,
    /// `None` while the song is stopped.
    pub place: Option<Place>,
    /// Quarter notes per minute on the first frame, and what is gained on every one.
    pub speed: f64,
    pub speed_change: f64,
    /// The time signature.
    pub meter: Meter,
}

/// Where in the song the first frame is, in quarter notes unless it says otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub beat: f64,
    /// The start of the bar, and how many bars came before it.
    pub bar: f64,
    pub bars: i32,
    /// When that is if the song is played through from its first beat.
    pub seconds: f64,
}

/// Something that happens on one frame of a piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Told {
    pub at: u32,
    pub what: What,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    NoteOn {
        key: u8,
        velocity: Velocity,
        tuning: Tuning,
    },
    NoteOff {
        key: u8,
        velocity: Velocity,
    },
    /// One of its own settings, by its own number for it.
    Set {
        setting: u32,
        value: f64,
    },
}

impl What {
    /// A key goes down the usual way.
    #[must_use]
    pub const fn on(key: u8) -> Self {
        Self::NoteOn {
            key,
            velocity: Velocity::USUAL,
            tuning: Tuning::NONE,
        }
    }

    /// It goes up, and nobody says how fast.
    #[must_use]
    pub const fn off(key: u8) -> Self {
        let velocity = Velocity::NONE;
        Self::NoteOff { key, velocity }
    }
}

/// A remote device, and what it has said lately.
///
/// There is only one of it, but there can be more than one engine: while devices
/// change, a new one catches up with the one that plays. So whatever it says is
/// written down by the frame that it belongs to. Only the engine that is heard
/// asks it for more, and any other reads what it said. The device never notices.
///
/// Frames count what its track has played, from the start of the song.
#[derive(Debug)]
pub struct Outside {
    pub(crate) remote: Arc<dyn Remote>,
    pub(crate) said: Arc<Said>,
    pub(crate) state: Arc<State>,
    pub(crate) editor: Arc<crate::editor::Inbox>,
}

impl Outside {
    /// `remembers` is how many frames back another engine can start.
    #[must_use]
    pub fn new(remote: Arc<dyn Remote>, remembers: usize) -> Self {
        let [_, outputs] = remote.ports().extra();
        Self {
            remote,
            said: Arc::new(Said::with_outputs(remembers, outputs)),
            state: Arc::new(State::new()),
            editor: Arc::new(crate::editor::Inbox::new()),
        }
    }

    #[must_use]
    pub fn ports(&self) -> &crate::AudioPorts {
        self.remote.ports()
    }

    #[must_use]
    pub fn latency(&self) -> Latency {
        self.remote.latency()
    }

    /// The two halves of the device for a new engine, and the way to have it
    /// heard. `shift` is how many frames later than its track the engine counts.
    #[must_use]
    pub fn split(self: &Arc<Self>, shift: i64) -> (Ask, Answer, Turn) {
        let number = self.state.enter();
        let (ask, answer) = halves(self, number, shift);
        (
            ask,
            answer,
            Turn::new(&self.state, &self.said, number).with_editor(&self.editor),
        )
    }
}
