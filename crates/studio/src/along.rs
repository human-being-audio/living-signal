//! What is recorded while a song plays, and what its tapes have to be told for that.

use headless::Player;
use tape::Line;

use crate::clock::Clock;

/// How far apart moments are told, in nanoseconds.
const OFTEN: u64 = 100_000_000;

/// A track that is recorded.
#[derive(Debug)]
pub(crate) struct Recording {
    pub(crate) track: u64,
    /// What tells the sound from all others.
    pub(crate) sound: u64,
    /// Where to say what is heard.
    pub(crate) line: Line,
}

/// A frame of the song, and when it is heard.
type Heard = (i64, u64);

/// Everything that is recorded along with a run.
#[derive(Debug, Default)]
pub(crate) struct Along {
    tapes: Vec<Recording>,
    seen: Option<Heard>,
    told: Option<Heard>,
}

impl Along {
    pub(crate) fn begin(&mut self, recording: Recording) {
        self.tapes.push(recording);
        // The new one has heard of nothing yet.
        self.told = None;
    }

    pub(crate) fn end(&mut self, track: u64) {
        self.tapes.retain(|recording| recording.track != track);
    }

    /// Say what is heard now and then, and right before and after the sound card has left
    /// something out.
    pub(crate) fn look(&mut self, clock: &Clock, player: &Player) {
        if self.tapes.is_empty() {
            return;
        }
        let Some((frame, nanos)) = clock.heard() else {
            return;
        };
        let Ok(frame) = player.heard_with(frame) else {
            return;
        };
        let rate = player.song().tempo().sample_rate();
        self.see((frame.get(), nanos), rate);
    }

    fn see(&mut self, now: Heard, rate: u32) {
        let before = self.seen.replace(now);
        let is_due = |told: Heard| now.1.saturating_sub(told.1) >= OFTEN;
        if let Some(before) = before.filter(|&before| skips(before, now, rate)) {
            self.tell(before);
            self.tell(now);
        } else if self.told.is_none_or(is_due) {
            self.tell(now);
        }
    }

    fn tell(&mut self, heard: Heard) {
        if self.told == Some(heard) {
            return;
        }
        for Recording { line, .. } in &self.tapes {
            line.heard(heard.0, heard.1);
        }
        self.told = Some(heard);
    }
}

/// Whether more or less of the song has passed than time has, by more than a millisecond.
fn skips(before: Heard, now: Heard, rate: u32) -> bool {
    let passed = i128::from(now.1) - i128::from(before.1);
    let passed = passed * i128::from(rate) / 1_000_000_000;
    let played = i128::from(now.0) - i128::from(before.0);
    (played - passed).abs() > i128::from(rate) / 1_000
}

/// `WebAssembly` has neither the files nor the threads for a tape.
#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use std::{fs, path::Path};

    use tape::{Recorder, Shape, Track, ear};

    use super::*;

    /// What a tape is told while so many buffers are heard, each 5 ms after the one before.
    fn told(path: &Path, frames: impl Iterator<Item = i64>) -> Vec<String> {
        let (_ear, inlet) = ear(Shape {
            rate: 48_000,
            channels: 1,
        });
        let recorder = Recorder::new(inlet, |_| None);
        recorder.start(Track {
            path: path.into(),
            first: 0,
            is_stereo: false,
        });
        let mut along = Along::default();
        along.begin(Recording {
            track: 1,
            sound: 2,
            line: recorder.line(),
        });
        for (frame, buffer) in frames.zip(0_u64..) {
            along.see((frame, 1_000 + buffer * 5_000_000), 48_000);
        }
        recorder.settle();
        let mut beside = path.as_os_str().to_owned();
        beside.push(".moments");
        let lines = fs::read_to_string(&beside).expect("it was written");
        drop(recorder);
        tape::Tape::forget(path).expect("it goes");
        lines.lines().map(str::to_owned).collect()
    }

    #[test]
    fn a_tape_hears_ten_times_a_second_and_whenever_something_is_left_out() {
        let path = std::env::temp_dir().join(format!("along-{}", std::process::id()));
        let steady = told(&path, (0..41).map(|buffer| buffer * 240));
        assert_eq!(
            steady,
            ["out 0 1000", "out 4800 100001000", "out 9600 200001000"]
        );
        // The 11th comes 480 frames too late.
        let skips = told(
            &path,
            (0..12).map(|buffer| buffer * 240 - i64::from(buffer > 9) * 480),
        );
        assert_eq!(
            skips,
            ["out 0 1000", "out 2160 45001000", "out 1920 50001000"]
        );
    }
}
