//! A project being edited and played.
//!
//! Buttons, keys, controllers, the command line and tests all give the same
//! [`Command`]s to a [`Studio`]. Where the sound goes is up to a [`Venue`].

#![forbid(unsafe_code)]

mod along;
mod clock;
mod controller;
mod export;
mod format;
mod house;
mod keeper;
mod library;
mod listening;
mod lost;
mod midi;
mod outputs;
mod passes;
mod problems;
mod rack;
mod rehearsal;
mod show;
mod sounds;
mod studio;
mod takes;
mod understudies;

pub use headless::{
    AudioPort, AudioPorts, COLUMNS, Ear, KNOWN, Known, MOMENT, SOUND_FADE, Seen, Tap, Trace, Traces,
};

pub use controller::Controller;
pub use format::{
    clock, decibels, exact_point, key_name, latency, length, lost, lost_at, pan, parameter_text,
    parse_parameter, place, plain, point, read_signature, signature, span, tempo, trigger, tuning,
    velocity,
};
pub use house::Show;
pub use library::Reading;
pub use listening::{Input, Listener, Opening};
pub use midi::Midi;
pub use outputs::{Destination, Output, Pair};
pub use rack::{Condition, GivenUp, Heard, Listed, Press, Rack, Setting, Wanted};
pub use rehearsal::Rehearsal;
pub use show::{Coming, Gesture, Now, OnTrack};
pub use sounds::Sounds;
pub use studio::{
    AudioHealth, Audition, AuditionPhrase, Automation, BouncedSelection, Buffer, Candidate,
    Catalog, Choice, Command, Mark, Pad, PadControl, Pass, Pitch, PitchSearch, RackFile,
    RackResult, SampleDraft, Sampling, SliceBy, SliceDraft, SliceMark, SoundChoice, Studio, Takes,
    Touch, Transient, Transients, Uncaptured, Venue,
};
pub use understudies::Understudies;
