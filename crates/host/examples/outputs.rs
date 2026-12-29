//! The outputs of this computer, by name. It opens none of them.
//!
//! `cargo run -p host --example outputs`
#![expect(clippy::print_stdout, reason = "it is a program for a terminal")]

use host::AudioOutput;

fn main() {
    for output in AudioOutput::all() {
        let system = if output.is_system { ", system" } else { "" };
        println!("{}, {} channels{system}", output.name, output.channels);
    }
}
