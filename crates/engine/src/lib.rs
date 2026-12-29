//! Compiles a graph into a plan and plays it. See `docs/timing.md`.

#![forbid(unsafe_code)]

mod assignment;
mod changes;
mod compile;
mod course;
mod crew;
mod editor;
mod engine;
mod halves;
mod kept;
mod keys;
mod live;
mod ports;
mod processor;
mod receive;
mod remote;
mod render;
mod rest;
mod seat;
mod shared;
mod stop;
mod turned;
mod wire;

pub use assignment::{Assignment, assigned};
pub use compile::{CompileError, compile, compile_for};
pub use crew::Crew;
pub use editor::{EDITS, Feedback, Gesture, Movement, Origin, Performed};
pub use engine::{Buffers, Engine, PrepareError, RenderError, Schedule, ScheduleError, Start};
pub use halves::{Answer, Ask, EVENTS, MOST_TOLD};
pub use kept::{Held, Kept, Share};
pub use live::{Controls, Health, Live, Sound, split};
pub use ports::{AudioPort, AudioPorts, EXTRA_PAIRS};
pub use processor::{Eagerness, Event, Frame, Inputs, Now, Outputs, Payload, Processor};
pub use receive::receive;
pub use remote::{Outside, Piece, Place, Remote, Told, What};
pub use render::Renderer;
pub use shared::Turn;
pub use turned::SETTINGS;
