//! One sample on the keys. The worker prepares the selection,
//! the audio thread only starts and advances bounded voices.

mod selection;
#[cfg(test)]
mod tests;

pub(crate) use selection::Bank;
pub use selection::{Prepared, Ready, Request, Selection, requests};

use std::sync::Arc;

use engine::{Frame, Inputs, Now, Outputs, Payload, Processor};
use project::parameter::{ONE_SHOT, ROOT, TUNE};
use sound::varispeed::{Keyboard, Voice};

use crate::devices::{force, play};

const VOICES: usize = 8;
const FADE: u8 = 64;

#[derive(Clone, Copy)]
struct Strike {
    key: u8,
    gate: bool,
    level: f32,
    voice: Voice,
    age: u64,
    left: u8,
}

pub(crate) struct Sampler {
    keys: Arc<Keyboard>,
    rate: u32,
    speed: (u32, u32),
    level: f32,
    root: f64,
    tune: f64,
    shot: bool,
    held: Vec<Strike>,
    tails: Vec<Strike>,
}

impl Sampler {
    fn new(keys: Arc<Keyboard>, rate: u32, speed: (u32, u32), level: f32) -> Self {
        Self {
            keys,
            rate,
            speed,
            level,
            root: ROOT.usual,
            tune: TUNE.usual,
            shot: false,
            held: Vec::with_capacity(VOICES),
            tails: Vec::with_capacity(VOICES),
        }
    }

    fn fade(&mut self, index: usize) {
        let strike = self.held.remove(index);
        if strike.age == 0 {
            return;
        }
        if self.tails.len() == VOICES {
            self.tails.remove(0);
        }
        self.tails.push(Strike {
            left: FADE,
            ..strike
        });
    }

    fn release(&mut self, key: u8) {
        // At most one gated voice per key, even among one shots.
        if let Some(i) = self.held.iter().position(|s| s.gate && s.key == key) {
            self.fade(i);
        }
    }

    fn event(&mut self, payload: Payload) {
        match payload {
            Payload::NoteOn {
                key,
                velocity,
                tuning,
            } => {
                self.release(key);
                let pitch = f64::from(key) - self.root + tuning.semitones() + self.tune / 100.;
                let Some(voice) = self.keys.strike(self.rate, self.speed, pitch) else {
                    return;
                };
                if self.held.len() == VOICES {
                    self.fade(0);
                }
                let strength = force(velocity);
                self.held.push(Strike {
                    key,
                    gate: !self.shot,
                    level: (strength * strength) * self.level,
                    voice,
                    age: 0,
                    left: 0,
                });
            }
            Payload::NoteOff { key, .. } => self.release(key),
            Payload::Set { setting, value } if setting == ROOT.id => {
                self.root = ROOT.limited(value);
            }
            Payload::Set { setting, value } if setting == TUNE.id => {
                self.tune = TUNE.limited(value);
            }
            Payload::Set { setting, value } if setting == ONE_SHOT.id => {
                self.shot = ONE_SHOT.limited(value) != 0.;
            }
            _ => {}
        }
    }

    fn frame(&mut self) -> Frame {
        let mut sum: Option<Frame> = None;
        let mut add = |strike: &mut Strike| {
            let Some(raw) = self.keys.frame(strike.voice, strike.age) else {
                return false;
            };
            strike.age += 1;
            let scaled = raw.map(|v| v * strike.level);
            let sample = if strike.left == 0 {
                scaled
            } else {
                strike.left -= 1;
                if strike.left == 0 {
                    return false;
                }
                let envelope = f32::from(strike.left) / f32::from(FADE);
                scaled.map(|v| v * envelope)
            };
            if let Some(out) = &mut sum {
                out[0] += sample[0];
                out[1] += sample[1];
            } else {
                sum = Some(sample);
            }
            strike.age < strike.voice.frames()
        };
        self.tails.retain_mut(&mut add);
        self.held.retain_mut(add);
        sum.unwrap_or([0.; 2])
    }
}

impl Processor for Sampler {
    fn is_heavy(&self) -> bool {
        true
    }

    // A slower key can sound for the whole history even after release.
    fn warm_up(&self) -> Option<u32> {
        None
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let out = outputs.audio(0);
        play(self, now, inputs, Self::event, |this, i| {
            out[i] = this.frame();
        });
        if !self.held.is_empty() || !self.tails.is_empty() {
            outputs.keep_awake();
        }
    }
}
