//! Finds the plugins that this computer has, and runs those of a song.
//!
//! Every plugin has a process of its own, and a thread here that minds it. So
//! nobody ever waits for one.

#![forbid(unsafe_code)]

mod library;
mod minder;
mod ports;
mod rack;
mod spoken;

pub use library::{Library, files, folders};
pub use rack::Plugins;
