//! How a key is played. The song, the engine and plugins all mean the same by it,
//! and none of them knows the others, so it is kept here.

#![forbid(unsafe_code)]
#![warn(clippy::arithmetic_side_effects)]

mod tuning;
mod velocity;

pub use tuning::Tuning;
pub use velocity::Velocity;

/// How many keys there are, from 0 on. MIDI has this many, and no kind of plugin has more.
pub const KEYS: u8 = 128;
