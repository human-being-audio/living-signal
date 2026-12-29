use std::{error::Error, fmt, sync::Arc};

use timing::{
    AcceptedPlan, HistoryError, Loop, NodeId, Occurrence, OutOfRange, Pulse, Quarters, RenderFrame,
    Repeat,
};

use crate::{Crew, Payload};

/// Something that can be told what to play.
pub trait Schedule: fmt::Debug {
    /// The next frame to be rendered. Everything before it is committed.
    fn next(&self) -> RenderFrame;

    fn plan(&self) -> &AcceptedPlan;

    /// Have a node receive something at a moment of the source, in time with
    /// the sound it hears then. Events for one node go in time order.
    ///
    /// # Errors
    /// The node cannot receive it exactly then. Nothing changes.
    fn schedule(
        &mut self,
        node: NodeId,
        occurrence: Occurrence,
        payload: Payload,
    ) -> Result<(), ScheduleError>;

    /// Repeat another part of the song from a moment on, or none. Every device
    /// comes to it at that moment. Changes are made in time order.
    ///
    /// # Errors
    /// Some device can't follow. Nothing changes.
    fn change_loop(&mut self, from: Occurrence, looping: Option<Loop>)
    -> Result<(), ScheduleError>;

    /// Go by other tempos and time signatures from a moment on, in the same way.
    /// The tempos have to be the same as before up to there, and if a ramp is under
    /// way then, up to its end.
    ///
    /// # Errors
    /// They are not, or some device can't follow. Nothing changes.
    fn change_pulse(&mut self, from: Occurrence, pulse: &Pulse) -> Result<(), ScheduleError>;

    /// Stop the song, while the engine goes on. All devices stop at the same
    /// moment of the song, which is the first that none of them has come to. The
    /// keys that are down go up there, and nothing that was scheduled from then
    /// on is played, apart from gains. What is scheduled after this is.
    ///
    /// An engine that is stopped before it has played anything never rolls. None
    /// ever rolls again.
    fn stop(&mut self);
}

impl<E: Schedule + ?Sized> Schedule for Box<E> {
    fn next(&self) -> RenderFrame {
        (**self).next()
    }

    fn plan(&self) -> &AcceptedPlan {
        (**self).plan()
    }

    fn schedule(
        &mut self,
        node: NodeId,
        occurrence: Occurrence,
        payload: Payload,
    ) -> Result<(), ScheduleError> {
        (**self).schedule(node, occurrence, payload)
    }

    fn change_loop(
        &mut self,
        from: Occurrence,
        looping: Option<Loop>,
    ) -> Result<(), ScheduleError> {
        (**self).change_loop(from, looping)
    }

    fn change_pulse(&mut self, from: Occurrence, pulse: &Pulse) -> Result<(), ScheduleError> {
        (**self).change_pulse(from, pulse)
    }

    fn stop(&mut self) {
        (**self).stop();
    }
}

/// Something that plays an accepted plan, one block at a time.
pub trait Engine: Schedule {
    /// Render the next `frames` frames through every node.
    ///
    /// # Errors
    /// Something could not be done exactly. Every later call repeats the error,
    /// because part of the block may already have run.
    fn render(&mut self, frames: u32) -> Result<(), RenderError>;

    /// Have others help to render, if it can be helped. It sounds the same.
    fn hire(&self, crew: &Arc<Crew>);
}

/// The song as the transport starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    /// The first frame to render. What comes before it is never heard.
    pub first: RenderFrame,
    /// Frames to render first, so that tracks nudged early have somewhere to go.
    pub pre_roll: u32,
    /// The beat it starts from.
    pub from: Quarters,
    pub looping: Option<Loop>,
    pub pulse: Pulse,
}

/// Room set aside before rendering, because nothing can be added during it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buffers {
    /// The longest block, in frames.
    pub block: u32,
    /// Events per output in one block, and events waiting on one connection. For a
    /// note split its output has room for at least 4096, including live
    /// keys and releases at Stop. For a device told ahead the original
    /// allowance is how many can come in any stretch as
    /// long as the longest block.
    pub events: usize,
    /// Loop passes the transport history can hold.
    pub passes: usize,
}

impl Buffers {
    /// Whether one more event for a device is too much for the block that it falls
    /// in, wherever that begins. So many wait already, and that is when each of them
    /// comes, in time order.
    pub(crate) fn are_full(
        &self,
        (waiting, when): (usize, impl FnOnce(usize) -> RenderFrame),
        due: RenderFrame,
    ) -> bool {
        if self.events == 0 {
            return true;
        }
        let first = waiting.checked_sub(self.events).map(when);
        first.is_some_and(|first| due.get().saturating_sub(first.get()) < self.block.into())
    }

    /// Whether there is room for every pass of a loop that a block can touch.
    pub(crate) fn hold(&self, repeat: &Repeat) -> bool {
        let passes = passes_in(self.block.into(), repeat.shortest_pass());
        passes.is_some_and(|passes| passes <= self.passes as u64)
    }
}

/// The most loop passes that `window` frames in a row can touch, or `None` if
/// a pass can be shorter than a frame.
fn passes_in(window: u64, shortest: u64) -> Option<u64> {
    window
        .saturating_sub(2)
        .checked_div(shortest)?
        .checked_add(2)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrepareError {
    WrongProcessorCount,
    WrongBuffers {
        node: NodeId,
    },
    NoRoom,
    /// The history would need more loop passes than there is room for.
    LoopTooShort,
    /// The live engine would play a node at another moment than the plan says.
    OutOfTime {
        node: NodeId,
    },
    /// The live engine turned the graph down.
    Refused(String),
    OutOfRange,
}

impl fmt::Display for PrepareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongBuffers { node } => write!(
                f,
                "the buffers at node {} do not fit its device",
                node.get()
            ),
            Self::WrongProcessorCount => f.write_str("each node needs exactly one processor"),
            Self::NoRoom => f.write_str("blocks need room for at least one frame"),
            Self::LoopTooShort => f.write_str("the loop is too short for the latency in the plan"),
            Self::OutOfTime { node } => {
                write!(
                    f,
                    "the live engine disagrees about when node {} plays",
                    node.get()
                )
            }
            Self::Refused(reason) => write!(f, "the live engine refused the graph: {reason}"),
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl Error for PrepareError {}

impl From<OutOfRange> for PrepareError {
    fn from(OutOfRange: OutOfRange) -> Self {
        Self::OutOfRange
    }
}

/// Why rendering stopped. The renderer cannot be used again afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderError {
    BlockTooLong,
    EventsFull {
        node: NodeId,
    },
    EventsOutOfOrder {
        node: NodeId,
    },
    /// A device put out something that is not a number.
    NotANumber {
        node: NodeId,
    },
    /// Something arrived after the moment it belonged to.
    EventsLate {
        node: NodeId,
    },
    History(HistoryError),
    OutOfRange,
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlockTooLong => f.write_str("the block is longer than the buffers"),
            Self::EventsFull { node } => write!(f, "too many events at node {}", node.get()),
            Self::EventsOutOfOrder { node } => {
                write!(f, "node {} sent events out of order", node.get())
            }
            Self::NotANumber { node } => {
                write!(
                    f,
                    "node {} put out something that is not a number",
                    node.get()
                )
            }
            Self::EventsLate { node } => write!(f, "events reached node {} late", node.get()),
            Self::History(error) => error.fmt(f),
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl Error for RenderError {}

impl From<OutOfRange> for RenderError {
    fn from(OutOfRange: OutOfRange) -> Self {
        Self::OutOfRange
    }
}

impl From<HistoryError> for RenderError {
    fn from(error: HistoryError) -> Self {
        Self::History(error)
    }
}

/// Why an event could not be scheduled. Nothing changes when it can't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleError {
    UnknownNode,
    /// The node has already heard that moment.
    TooLate,
    /// An event is already waiting for a later moment.
    OutOfOrder,
    Full,
    /// The history would need more passes of the loop than there is room for.
    LoopTooShort,
    OutOfRange,
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownNode => f.write_str("there is no such node"),
            Self::TooLate => f.write_str("the node has already heard that moment"),
            Self::OutOfOrder => f.write_str("a later event is already waiting"),
            Self::Full => f.write_str("too much is waiting to be played"),
            Self::LoopTooShort => f.write_str("the loop is too short"),
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl Error for ScheduleError {}

impl From<OutOfRange> for ScheduleError {
    fn from(OutOfRange: OutOfRange) -> Self {
        Self::OutOfRange
    }
}
