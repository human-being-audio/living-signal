//! The files of the frozen song, made from a formula. Any frame of them can be worked out
//! alone, so a test can say what should be heard without asking the program.

use std::collections::HashMap;

use headless::Frame;
use project::Project;
use sound::{Recording, Sound};

/// What one of the files has in it.
#[derive(Clone, Copy)]
pub(crate) enum Made {
    /// Something like noise. No two places in it have anything in common.
    Noise(u32),
    /// The same all the way.
    Level(Frame),
}

/// What the sounds of the song are called, how many frames they have in a second and in
/// all, how many channels, and what is in them.
pub(crate) const FILES: [(&str, u32, u32, u16, Made); 5] = [
    ("Sand", 48_000, 120_000, 2, Made::Noise(1)),
    ("Tape", 44_100, 110_250, 1, Made::Noise(2)),
    ("Glass", 96_000, 240_000, 2, Made::Noise(3)),
    ("Level", 44_100, 110_250, 2, Made::Level([0.5, -0.25])),
    // What a take calls a recording that has no file yet.
    ("Recording", 48_000, 240_000, 2, Made::Noise(4)),
];

/// Every bit of a number has a say in every bit of what comes out. Between −1/4 and 1/4,
/// in steps that an `f32` has exactly.
fn scattered(number: u32) -> f32 {
    let mut mixed = number;
    mixed = (mixed ^ mixed >> 16).wrapping_mul(0x85eb_ca6b);
    mixed = (mixed ^ mixed >> 13).wrapping_mul(0xc2b2_ae35);
    mixed ^= mixed >> 16;
    let steps = i32::try_from(mixed >> 8).expect("24 bits") - (1 << 23);
    #[expect(clippy::cast_precision_loss, reason = "24 bits fit")]
    let side = steps as f32 / 33_554_432.0;
    side
}

/// One frame of one of the files.
pub(crate) fn frame(name: &str, at: u32) -> Frame {
    let (.., channels, made) = FILES[place(name)];
    match made {
        Made::Level(level) => level,
        Made::Noise(salt) => {
            let left = scattered(salt << 24 | at << 1);
            if channels == 1 {
                return [left; 2];
            }
            [left, scattered(salt << 24 | at << 1 | 1)]
        }
    }
}

fn place(name: &str) -> usize {
    let place = FILES.iter().position(|file| file.0 == name);
    place.expect("one of the files")
}

/// The sounds of a song at a sample rate, by their ids. They are prepared as the program
/// prepares what it reads from a file, with the original for whatever changes its speed.
pub(crate) fn sounds(project: &Project, rate: u32) -> HashMap<u64, Sound> {
    let ready = |described: &project::Sound| {
        let mut files = FILES.iter();
        let &(name, own, frames, channels, _) = files.find(|file| file.0 == described.name)?;
        let recording = Recording {
            rate: own,
            channels,
            frames: (0..frames).map(|at| frame(name, at)).collect(),
        };
        let (view, original) = recording.at_retaining(rate).expect("a usual rate");
        let ready = match original {
            Some(original) => view.with_original(original.at(own).expect("its own rate")),
            None => view,
        };
        Some((described.id.get(), ready))
    };
    project.sounds.iter().filter_map(ready).collect()
}
