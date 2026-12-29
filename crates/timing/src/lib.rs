//! The timing contract in code. See `docs/timing.md`.

#![forbid(unsafe_code)]
// Every sum has to say what happens when it leaves the range.
#![warn(clippy::arithmetic_side_effects)]

mod anchors;
mod block;
mod climb;
mod frame;
mod graph;
mod history;
mod lap;
mod launch;
mod meter;
mod moment;
mod plan;
mod pulse;
mod rolls;
mod route;
mod stretch;
mod tempo;
mod tempo_map;

pub use anchors::{Anchor, Attack, BeatMap, Grain, Motion, Overlap, Path, Period};
pub use block::{Block, BlockOffset};
pub use frame::{Latency, Nudge, Occurrence, OutOfRange, ProjectFrame, RenderFrame};
pub use graph::{Connection, Graph, Node, NodeId, Port};
pub use history::{
    Beat, Beats, HistoryError, Loop, Moment, Piece, Pieces, Transport, TransportHistory,
};
pub use lap::{Lap, Repeat};
pub use launch::{Grid, Launch, Reach, commit_launch};
pub use meter::{BarPlace, Meter, MeterChange, MeterError, MeterMap};
pub use plan::{AcceptedPlan, Limits, NodePlan, Plan, Rejection};
pub use pulse::Pulse;
pub use rolls::Rolls;
pub use route::{Pass, Route};
pub use stretch::Stretch;
pub use tempo::{Quarters, Tempo};
pub use tempo_map::{Curve, TempoError, TempoMap, TempoPoint};
