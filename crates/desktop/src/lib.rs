//! The window. Everything it can do is a [`studio::Command`].

#![forbid(unsafe_code)]

mod actions;
mod anchors;
mod app;
mod arrangement;
mod automation;
mod bars;
mod comparison;
mod comping;
mod context;
mod demo;
mod devices;
mod dial;
mod dragging;
mod drops;
mod edit_grid;
mod finding;
mod glyph;
mod grid;
mod inputs;
mod lane;
mod library;
mod meters;
mod mixer;
mod naming;
mod notes;
mod paints;
mod parts;
mod ruler;
mod sampler;
mod scopes;
mod selection;
mod shape;
mod signature;
mod sound_edits;
mod spectrum;
mod takes;
pub mod theme;
mod transport;
mod venue;
mod waves;
mod window;
mod zoom;

pub use app::app;
pub use comparison::compare;
pub use demo::{crowd, jam};
pub use notes::NoteLane;
pub use venue::Speakers;
pub use window::Window;
