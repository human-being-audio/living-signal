//! Print what every MIDI controller says, for ten seconds.
//!
//! `cargo run -p host --example midi`. On Unix, add `-- send` to be a controller
//! that plays a note every half second.

#![expect(clippy::print_stdout, reason = "printing is what this example is for")]

use std::{error::Error, thread, time::Duration};

use host::Inputs;

fn main() -> Result<(), Box<dyn Error>> {
    if std::env::args().any(|arg| arg == "send") {
        #[cfg(unix)]
        return send();
        #[cfg(not(unix))]
        return Err("Virtual MIDI output is unavailable on this platform".into());
    }
    let _inputs = Inputs::listen(|message| println!("{message:02X?}"));
    thread::sleep(Duration::from_secs(10));
    Ok(())
}

#[cfg(unix)]
fn send() -> Result<(), Box<dyn Error>> {
    use midir::{MidiOutput, ext::VirtualOutput};
    let output = MidiOutput::new("Pretend")?;
    let mut pads = output
        .create_virtual("Pads")
        .map_err(|error| error.to_string())?;
    for key in 36..48 {
        thread::sleep(Duration::from_millis(250));
        pads.send(&[0x99, key, 100])?;
        thread::sleep(Duration::from_millis(250));
        pads.send(&[0x89, key, 0])?;
    }
    Ok(())
}
