//! The computer's own devices, starting with its sound card.

mod guard;
mod input;
mod latency;
mod meter;
mod midi;
mod output;
mod outputs;
mod room;

pub use guard::{Caught, Frame, guard};
pub use input::{AudioInput, Listening};
pub use meter::{Meter, Report};
pub use midi::Inputs;
pub use output::{HostError, Output, Playing, Request};
pub use outputs::AudioOutput;
pub use room::room;
