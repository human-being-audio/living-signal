//! A click on every beat of the song, for whoever plays, and for nobody else.
//!
//! The stage adds it to the sound that is about to leave, after the last device. That is
//! the only place where a beat is known by when it is heard, and the only one that no
//! device, meter, take or export comes after.

use std::f32::consts::TAU;

use engine::Frame;
use timing::{Beat, Occurrence};

/// How high the first beat of a bar is, and how high the others are.
const PITCHES: [f32; 2] = [2_000.0, 1_000.0];

/// It never gets louder than this, which is 12 dB below full scale. Even two at once are
/// 6 dB below it.
const PEAK: f32 = 0.25;

/// So many of them would fill a second. A stage only falls asleep after a whole second of
/// silence, so it never cuts one off.
const PER_SECOND: u8 = 40;

/// Seconds in which it gets quieter by a factor of e.
const DECAY: f32 = 0.005;

/// Frames over which one that still sounds gives way to the next.
const FADE: u16 = 64;

/// A click that sounds.
#[derive(Clone, Copy, Debug)]
struct Click {
    is_first: bool,
    /// How much of it is over, in frames.
    since: usize,
}

#[derive(Debug)]
pub(crate) struct Metronome {
    /// The first beat of a bar, and any other. They are made ahead, so that it takes the
    /// audio thread next to nothing to play them.
    sounds: [Box<[f32]>; 2],
    now: Option<Click>,
    /// The one before, for so many frames more.
    before: Option<(Click, u16)>,
    /// Where in the song playing began. The beats before that are not played.
    from: Occurrence,
}

impl Metronome {
    pub(crate) fn new(sample_rate: u32, from: Occurrence) -> Self {
        Self {
            sounds: PITCHES.map(|pitch| click(pitch, sample_rate)),
            now: None,
            before: None,
            from,
        }
    }

    /// Add what it plays to a stretch of sound with these beats, each so many frames
    /// from its start. Where nothing sounds, not one bit changes.
    pub(crate) fn play(&mut self, out: &mut [Frame], beats: impl Iterator<Item = (usize, Beat)>) {
        let (mut done, from) = (0, self.from);
        for (at, beat) in beats.filter(|(_, beat)| beat.on >= from) {
            if let Some(until) = out.get_mut(done..at) {
                self.ring(until);
                done = at;
            }
            // Only in a loop that is far shorter than a beat do they come so close
            // together that this one would cut off what is still fading.
            if self.before.is_none() {
                self.before = self.now.map(|click| (click, FADE));
                self.now = Some(Click {
                    is_first: beat.is_first,
                    since: 0,
                });
            }
        }
        if let Some(rest) = out.get_mut(done..) {
            self.ring(rest);
        }
    }

    fn ring(&mut self, out: &mut [Frame]) {
        let [first, other] = &self.sounds;
        let next = |click: &mut Click| {
            let sound = if click.is_first { first } else { other };
            let sample = sound.get(click.since).copied();
            click.since += 1;
            sample
        };
        for frame in out {
            let Some(mut sample) = self.now.as_mut().and_then(next) else {
                // The one before was over long ago.
                self.now = None;
                return;
            };
            if let Some((click, left)) = &mut self.before {
                *left -= 1;
                let share = f32::from(*left) / f32::from(FADE);
                sample += next(click).unwrap_or(0.0) * share;
                self.before.take_if(|(_, left)| *left == 0);
            }
            *frame = frame.map(|side| side + sample);
        }
    }
}

/// A short tone that begins at once, on its very first frame, and fades away to nothing.
fn click(pitch: f32, sample_rate: u32) -> Box<[f32]> {
    let length = u16::try_from(sample_rate / u32::from(PER_SECOND)).unwrap_or(u16::MAX);
    let part = |frames: u16| f32::from(frames) / f32::from(length);
    let seconds = |frames: u16| part(frames) / f32::from(PER_SECOND);
    let sample = |at: u16| {
        let tone = libm::sinf(TAU * pitch * seconds(at + 1));
        PEAK * tone * libm::expf(-seconds(at) / DECAY) * part(length - at)
    };
    (0..length).map(sample).collect()
}
