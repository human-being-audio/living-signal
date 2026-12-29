//! A plugin whose sound can be worked out by hand, so that a test can check
//! every sample. It can also crash, hang and lie, for the host to live through.
//! One library has it both as a CLAP and as a VST3, and it does the same as both.

mod clap;
mod routes;
mod sound;
mod vst3;
