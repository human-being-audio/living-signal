//! The song and what a performance does to it.
//!
//! A track is always a list of clips placed over song time. A launch adds one
//! whose end is not known yet, and a capture writes the ends down. So a captured
//! performance and a live one play from the same definition.

#![forbid(unsafe_code)]
#![warn(clippy::arithmetic_side_effects)]

mod beat_reading;
mod clip;
mod control;
mod cycle;
mod keys;
mod note_order;
mod performance;
mod prepared;
mod segment;
mod song;
mod sound_window;
mod sounding;
mod speed;
mod written;

pub use beat_reading::BeatReading;
pub use clip::{
    Chance, Clip, ClipError, ClipId, Crossfade, Cut, FileSource, Follow, Note, NoteFields,
};
pub use control::{GRID, SourceLine, Step, TurnError, lane_at};
pub use performance::{
    Action, CannotFollow, Performance, Played, Released, Scene, SceneError, Source, Switch, Take,
};
pub use prepared::PreparedCuts;
pub use segment::NoteEvent;
pub use song::{Placement, Song, SongError};
pub use sound_window::{ClipGain, SoundWindow};
pub use sounding::{Cue, Phase};
pub use speed::{OriginalFrames, Speed};
