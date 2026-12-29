//! Sound that comes in: written down as it comes, and put where it was played.
//!
//! The sound card that listens and the one that plays have a clock each, and neither is
//! ours. Both tell us when a frame was at the edge of the hardware, by the clock of the
//! computer. From many such [moments](Moment) we know which frame of a tape was played
//! while which frame of the song was heard, to a fraction of a frame.
//!
//! What this says is in `docs/proposals/recording.md`.

#![forbid(unsafe_code)]

mod curve;
mod ear;
mod gaps;
mod live;
mod private;
mod reader;
mod recorder;
mod reel;

pub use curve::{Curve, Moment};
pub use ear::{Ear, Inlet, Loudest, Shape, ear};
pub use gaps::{Gap, Gaps, Lost};
pub use live::Live;
pub use reader::Reader;
pub use recorder::{Line, Recorder, State, Track};
pub use reel::{Made, Tape, TapeError};
