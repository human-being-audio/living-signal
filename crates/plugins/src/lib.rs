//! Plugins, each in a process of its own.
//!
//! One end of a [`Link`] is in our process, and the other is in the plugin's.
//! Nothing here ever loads a plugin: `plugin-worker` does.

mod link;
mod plugin;
mod ports;
mod system;
mod talk;

pub use link::{Block, Job, LONGEST, Link, Work};
pub use plugin::{Plugin, Trouble, Wanted, scan};
pub use ports::{Bus, Panel, Patch, Socket};
pub use system::{hurry, leave};
pub use talk::{About, Found, Order, Press, Reading, Report, Setting, receive, send};
