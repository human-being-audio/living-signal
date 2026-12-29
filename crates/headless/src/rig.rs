use std::{
    error::Error,
    fmt,
    sync::atomic::AtomicBool,
    sync::{Arc, Mutex},
};

use crate::{Levels, ReelInfo, part::LIMITS, reel::Groove};
use engine::{
    CompileError, Frame, PrepareError, Processor, RenderError, ScheduleError, Turn, compile_for,
};
use model::{CannotFollow, SceneError};
use project::Strip;
use sound::Sound;
use timing::{
    AcceptedPlan, Connection, Graph, Latency, Loop, Node, NodeId, Nudge, OutOfRange, Port,
    Quarters, Rejection,
};

/// Everything that reached the speakers.
pub type Tape = Arc<Mutex<Vec<Frame>>>;

/// The devices a song plays through.
pub struct Rig {
    pub graph: Graph,
    pub devices: Vec<Box<dyn Processor>>,
    /// What each track plays.
    pub tracks: Vec<Instrument>,
    /// The largest named delay on each track's path, by track id.
    pub(crate) delays: std::collections::HashMap<u64, (Arc<str>, Latency)>,
    pub(crate) paths: std::collections::HashMap<u64, usize>,
    pub(crate) splits: std::collections::HashMap<u64, Arc<crate::racks::Strikes>>,
    /// Devices with an extra input for notes from their chain.
    pub(crate) receivers: std::collections::HashMap<NodeId, u64>,
    /// What plays the sounds of each track that has any.
    pub reels: Vec<ReelInfo>,
    pub(crate) launches: crate::launches::Launches,
    /// The controls that have a setting to turn in this rig.
    pub controls: Vec<Turned>,
    pub(crate) macros: crate::macros::Bindings,
    pub(crate) free: crate::bases::Free,
    /// Where each track goes into the master.
    pub stems: Vec<Port>,
    /// What turns each track up and down, and then the whole mix. A rig without a
    /// mixer has none.
    pub strips: Vec<(Strip, Port)>,
    /// How loud each track is, and then the whole mix.
    pub levels: Arc<Levels>,
    pub speakers: NodeId,
    pub tape: Tape,
    /// The last node of each device, by the id of that, and how many frames late it is.
    pub outlets: Vec<(u64, NodeId, u32)>,
    /// The devices that work somewhere else.
    pub remotes: Vec<Elsewhere>,
    /// Those of our own that play on if the next rig has the same.
    pub owns: Vec<Own>,
    /// The slowest that a song can go, in quarter notes per minute, if any of its
    /// devices has only so much room for a length in beats.
    pub slowest: Option<Quarters>,
}

/// A device of our own.
#[derive(Clone, Debug)]
pub struct Own {
    pub node: NodeId,
    /// How many frames later than its track that counts.
    pub shift: i64,
    pub like: Likeness,
    /// A live source can play only once this engine has reached the stage.
    pub on_stage: Option<Arc<AtomicBool>>,
}

/// Two devices that are alike in this are the same one, and there is no need to make it
/// again.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Likeness {
    /// The id that the song has for it.
    pub id: u64,
    /// Everything that it was made from.
    pub made_from: String,
}

/// What a track plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instrument {
    /// The id that the song has for the track.
    pub track: u64,
    pub node: NodeId,
}

/// What a control turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turned {
    /// The id that the song has for the control.
    pub control: u64,
    pub node: NodeId,
    /// The device's own number for what about it.
    pub setting: u32,
}

/// A device of a rig that works somewhere else.
#[derive(Clone, Debug)]
pub struct Elsewhere {
    /// The way to have this rig heard, as far as it goes.
    pub turn: Turn,
    /// The node that asks it, and how many frames later than its track that
    /// counts.
    pub node: NodeId,
    pub shift: i64,
}

impl Rig {
    /// Remember the first cause on each compiled path, even if
    /// another graph has been requested by the time it is heard.
    pub(crate) fn note_delays(&mut self, latencies: &[Vec<(String, Latency)>]) {
        for (on, path) in self.tracks.iter().zip(latencies) {
            if let Some((name, delay)) = path.first() {
                self.delays.insert(on.track, (name.as_str().into(), *delay));
            }
        }
    }

    /// Where a selection starts on disk, with the filter margin and
    /// direction. A launch can begin elsewhere. Use [`crate::LaunchPages`]
    /// to include its actual offset and the tempo of the launch.
    pub fn begins(&self) -> impl Iterator<Item = (Sound, usize, bool)> + '_ {
        let grooves = self.reels.iter().flat_map(|reel| reel.grooves.iter());
        grooves.flatten().filter_map(Groove::begins)
    }

    /// Whether it can be played at all.
    ///
    /// # Errors
    /// Its devices hear each other in a circle, or there is too much of it.
    pub fn check(&self) -> Result<(), SessionError> {
        let mut graph = self.graph.clone();
        let plan = compile_for(&mut graph, self.speakers)?;
        AcceptedPlan::check(graph, plan, LIMITS)?;
        Ok(())
    }
}

impl fmt::Debug for Rig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rig")
            .field("graph", &self.graph)
            .finish_non_exhaustive()
    }
}

/// Add a device that hears some others, and return its number. One without a
/// latency has no output.
pub(crate) fn add(
    graph: &mut Graph,
    devices: &mut Vec<Box<dyn Processor>>,
    nudge: Nudge,
    hears: &[u32],
    made: (Option<u32>, Box<dyn Processor>),
) -> u32 {
    add_ports(
        graph,
        devices,
        nudge,
        hears.iter().copied().map(output),
        made,
    )
}

pub(crate) fn add_ports(
    graph: &mut Graph,
    devices: &mut Vec<Box<dyn Processor>>,
    nudge: Nudge,
    hears: impl Iterator<Item = Port>,
    (latency, device): (Option<u32>, Box<dyn Processor>),
) -> u32 {
    let hear = |from| Connection {
        from,
        transfer: Latency::ZERO,
    };
    let node = u32::try_from(graph.nodes.len()).unwrap_or(u32::MAX);
    graph.nodes.push(Node {
        waits: Latency::ZERO,
        inputs: hears.map(hear).collect(),
        outputs: latency.map(Latency::new).into_iter().collect(),
        nudge,
    });
    devices.push(device);
    node
}

pub(crate) const fn output(node: u32) -> Port {
    Port {
        node: NodeId::new(node),
        output: 0,
    }
}

/// How a song is played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    /// How many frames earlier than needed notes are handed to the engine.
    pub ahead: u32,
    /// The beat it starts from. Everything still counts from the song's own
    /// start.
    pub from: Quarters,
    /// Only a song that starts before the end of the loop comes back to it.
    pub looping: Option<Loop>,
    /// At most this many frames of warm-up. A song edit can shorten
    /// it to the available note history. `None` requires the full past.
    /// If that is gone, the current devices keep playing.
    pub warm_up: Option<u32>,
    pub engine: Which,
}

impl Setup {
    /// Leave out what will never be reached.
    pub(crate) fn settled(self) -> Self {
        let looping = self.looping.filter(|looping| self.from < looping.end());
        Self { looping, ..self }
    }
}

/// What plays the graph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Which {
    #[default]
    Live,
    /// Slower, plainer, and what the live engine is judged against.
    Reference,
}

/// Which moments a launch may land on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantize {
    /// As soon as every track can.
    Off,
    Beats(u32),
    Bar,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionError {
    Compile(CompileError),
    Rejected(Rejection),
    Prepare(PrepareError),
    Render(RenderError),
    /// A device put out nothing that can be used, and an export can't do without it.
    /// This is about where in the song that was.
    Failed {
        node: NodeId,
        at: Quarters,
    },
    Schedule(ScheduleError),
    /// The file id of a recording that would be silent at this tempo.
    TooFast(u64),
    /// The rig and the song have different tracks or controls, or one is never
    /// heard.
    WrongTracks,
    /// The devices are already being changed.
    Busy,
    /// An edited song has another tempo, or more or fewer tracks.
    CannotFollow,
    OutOfRange,
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compile(error) => error.fmt(f),
            Self::Rejected(error) => error.fmt(f),
            Self::Prepare(error) => error.fmt(f),
            Self::Render(error) => error.fmt(f),
            Self::Failed { node, .. } => write!(f, "node {} failed", node.get()),
            Self::Schedule(error) => error.fmt(f),
            Self::TooFast(_) => f.write_str(
                "the beat anchors move faster than eight recording frames per output frame",
            ),
            Self::WrongTracks => f.write_str("the devices do not fit the song's tracks"),
            Self::Busy => f.write_str("the devices are already being changed"),
            Self::CannotFollow => CannotFollow.fmt(f),
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl Error for SessionError {}

macro_rules! from {
    ($error:ident: $($source:ident => $variant:ident),*) => {
        $(impl From<$source> for $error {
            fn from(error: $source) -> Self {
                Self::$variant(error)
            }
        })*

        impl From<OutOfRange> for $error {
            fn from(OutOfRange: OutOfRange) -> Self {
                Self::OutOfRange
            }
        }
    };
}

from!(SessionError: CompileError => Compile, Rejection => Rejected, PrepareError => Prepare,
    RenderError => Render, ScheduleError => Schedule);

impl From<CannotFollow> for SessionError {
    fn from(CannotFollow: CannotFollow) -> Self {
        Self::CannotFollow
    }
}

/// Why a scene was not launched. Every track carries on as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchError {
    Scene(SceneError),
    OutOfRange,
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scene(error) => error.fmt(f),
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl Error for LaunchError {}

from!(LaunchError: SceneError => Scene);
