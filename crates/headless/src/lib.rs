//! Performs a song, offline or live, without a window.

#![forbid(unsafe_code)]

mod bases;
mod build;
mod devices;
mod drive;
mod ear;
mod export;
pub mod handover;
mod jam;
mod known;
mod launches;
mod macros;
mod metronome;
mod monitor;
mod part;
mod player;
mod ports;
mod racks;
mod reel;
mod rig;
pub mod sampler;
mod session;
mod stage;
mod strip;
mod synced;
mod trace;
mod wiring;

pub use engine::{
    AudioPort, AudioPorts, Crew, Feedback, Frame, Gesture as EditorGesture, Outside, Piece, Remote,
    Told,
};

pub use bases::Bases;
pub use build::{
    BadDevice, Built, ControlTarget, Find, FindSound, build, build_for, build_monitored,
    build_ready, build_with, control_target, keeps_beats,
};
pub use ear::{Ear, MOMENT};
pub use export::{Export, Rendered, export, render};
pub use jam::{Jam, jam};
pub use known::{KNOWN, Known};
pub use monitor::{Callback, Monitor};
pub use player::{EditorChanges, EditorTurn, Moment, Player};
pub use ports::Unheard;
pub use reel::{FADE as SOUND_FADE, LaunchPages, ReelInfo};
pub use rig::{
    Elsewhere, Instrument, LaunchError, Likeness, Own, Quantize, Rig, SessionError, Setup, Tape,
    Turned, Which,
};
pub use session::Session;
pub use stage::{FADE, Stage};
pub use strip::Levels;
pub use trace::{COLUMNS, Seen, Tap, Trace, Traces};
