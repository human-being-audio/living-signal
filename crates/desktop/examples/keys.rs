//! How steadily keys are captured through the real sound card, while the
//! computer does other things too.
//!
//! `cargo run --release -p desktop --example keys`

#![expect(clippy::print_stdout, reason = "printing is what this example is for")]

use std::{
    error::Error,
    thread,
    time::{Duration, Instant},
};

use desktop::{Speakers, jam};
use studio::{Command, Midi, Studio};
use touch::Velocity;

const PRESSES: u64 = 200;

fn main() -> Result<(), Box<dyn Error>> {
    let mut song = jam();
    song.tracks[1].placements.clear();
    let mut studio = Studio::new(song, Box::new(Speakers::new()));
    studio.act(Command::PlayOn(Some(1)));
    studio.act(Command::Play);
    thread::sleep(Duration::from_millis(1_500));
    let (keys, began) = (studio.controller(), Instant::now());
    let mut pressed = vec![];
    for press in 0..PRESSES {
        // Never in step with the sound card.
        thread::sleep(Duration::from_micros(20_000 + press * 7_919 % 11_000));
        pressed.push(began.elapsed().as_secs_f64());
        keys.say(Midi::NoteOn {
            channel: 0,
            key: 40,
            velocity: Velocity::from_7_bits(100),
        });
        thread::sleep(Duration::from_millis(8));
        keys.say(Midi::NoteOff {
            channel: 0,
            key: 40,
            velocity: Velocity::NONE,
        });
    }
    thread::sleep(Duration::from_millis(500));
    studio.look();
    let late = studio.now().map_or(0, |now| now.late);
    studio.act(Command::Capture);
    thread::sleep(Duration::from_millis(100));
    studio.look();
    if let Some(problem) = studio.problem() {
        return Err(problem.into());
    }
    let project = studio.project();
    #[expect(clippy::cast_precision_loss, reason = "a measurement")]
    let seconds = |beats: timing::Quarters| {
        let (top, bottom) = beats.ratio();
        top as f64 / bottom as f64 * 60.0 / 174.0
    };
    let mut captured = vec![];
    for placed in &project.tracks[1].placements {
        let clip = &project.clips[placed.clip as usize];
        captured.extend(
            clip.notes
                .iter()
                .map(|note| seconds(placed.at) + seconds(note.at)),
        );
    }
    let pairs = captured.iter().zip(&pressed);
    let mut apart: Vec<_> = pairs
        .map(|(captured, pressed)| captured - pressed)
        .collect();
    apart.sort_unstable_by(f64::total_cmp);
    let middle = apart[apart.len() / 2];
    let off = |at: usize| (apart[at] - middle) * 1_000.0;
    println!(
        "{} of {PRESSES} presses captured, {late} too late",
        captured.len()
    );
    println!(
        "against the clock: {:+.2} to {:+.2} ms, and 90% of them {:+.2} to {:+.2} ms",
        off(0),
        off(apart.len() - 1),
        off(apart.len() / 20),
        off(apart.len() * 19 / 20)
    );
    studio.act(Command::Stop);
    thread::sleep(Duration::from_millis(100));
    Ok(())
}
