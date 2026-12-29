//! The inputs of this computer, and how long it takes until its output is heard.
//!
//! `cargo run -p host --example devices`. It plays half a second of silence, and listens to
//! nothing.
#![expect(clippy::print_stdout, reason = "it is a program for a terminal")]

use std::{sync::mpsc::channel, thread, time::Duration};

use host::{AudioInput, HostError, Output};

fn main() -> Result<(), HostError> {
    for input in AudioInput::all() {
        println!("Input:  {}, {} channels", input.name, input.channels);
    }
    let output = Output::chosen()?;
    let rate = output.sample_rate();
    println!("Output: {}, {rate} Hz", output.name());
    let (tell, told) = channel();
    let playing = output.play(move |out, request| {
        out.fill([0.0; 2]);
        if request.offset == 0 {
            let _over = tell.send((request.heard, request.frames));
        }
    })?;
    thread::sleep(Duration::from_millis(500));
    drop(playing);
    let all: Vec<_> = told.try_iter().skip(10).collect();
    let steps = all.windows(2).map(|pair| {
        let due = pair[0].1 as u64 * 1_000_000_000 / u64::from(rate);
        (pair[1].0 - pair[0].0).abs_diff(due)
    });
    let worst = steps.max().unwrap_or(0);
    println!(
        "{} buffers, no moment more than {worst} ns from where it is due",
        all.len()
    );
    Ok(())
}
