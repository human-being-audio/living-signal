//! Where tracks go into the mix, and how loud they are there.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use engine::{Frame, Inputs, Now, Outputs, Payload, Processor};

use crate::{Ear, Tap, Trace};

use project::{Mix, parameter};

// A single turn can change every output. A send has its own level
// and ramp, even if another one feeds the same return.
pub(crate) struct Strip {
    level: f32,
    pan: f32,
    muted: bool,
    fresh: bool,
    paths: Vec<Path>,
}

struct Path {
    before: bool,
    open: bool,
    share: f32,
    now: Frame,
    wanted: Frame,
}

/// Only local numbers cross to the sound thread. A track has controls
/// 0, 1, 2, then send volumes. A separate switch per output carries
/// the solo decision. A direct edit never counts as the first point.
pub(crate) const SENDS: u32 = 3;
pub(crate) const OPEN: u32 = 1 << 30;
pub(crate) const EDIT: u32 = 1 << 31;

impl Strip {
    pub(crate) fn new(track: &project::Track, gates: impl Iterator<Item = bool>) -> Self {
        let paths = gates.enumerate().map(|(port, open)| {
            let send = port.checked_sub(1).and_then(|i| track.sends.get(i));
            Path {
                before: send.is_some_and(|s| s.before_volume),
                open,
                share: send.map_or(1.0, |s| Mix::level(s.volume)),
                now: [0.0; 2],
                wanted: [0.0; 2],
            }
        });
        let mut strip = Self {
            level: Mix::level(track.mix.volume),
            pan: track.mix.pan,
            muted: track.mix.muted,
            paths: paths.collect(),
            fresh: true,
        };
        strip.aim(true);
        strip
    }

    fn aim(&mut self, first: bool) {
        let after = Mix::balanced(self.level, self.pan);
        for path in &mut self.paths {
            path.wanted = if self.muted || !path.open {
                [0.0; 2]
            } else if path.before {
                [path.share; 2]
            } else {
                after.map(|side| path.share * side)
            };
            if first {
                path.now = path.wanted;
            }
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "faders are bounded and single precision"
    )]
    fn turn(&mut self, setting: u32, value: f64) {
        let gain = || Mix::level(parameter::VOLUME.limited(value) as f32);
        match setting {
            0 => self.level = gain(),
            1 => self.pan = parameter::PAN.limited(value) as f32,
            2 => self.muted = value >= 0.5,
            OPEN.. => {
                if let Some(path) = self.paths.get_mut((setting - OPEN) as usize) {
                    path.open = value >= 0.5;
                }
            }
            _ => {
                if let Some(path) = self.paths.get_mut((setting - SENDS + 1) as usize) {
                    path.share = gain();
                }
            }
        }
    }
}

impl Path {
    fn play(&mut self, step: f32, frames: &[Frame], into: &mut [Frame]) {
        for (frame, out) in frames.iter().zip(into) {
            for side in 0..2 {
                let left = self.wanted[side] - self.now[side];
                self.now[side] = if left.abs() <= step {
                    self.wanted[side]
                } else {
                    self.now[side] + step.copysign(left)
                };
                out[side] = frame[side] * self.now[side];
            }
        }
    }
}

impl Processor for Strip {
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        // One unit of linear gain in 5 ms, also if another turn comes in.
        #[expect(clippy::cast_precision_loss, reason = "a sample rate for a gain ramp")]
        let step = 200.0 / now.tempo.sample_rate() as f32;
        let mut events = inputs.scheduled().peekable();
        let signal = inputs.audio(0);
        let mut from = 0;
        while from < signal.len() {
            let (mut changed, mut lane) = (false, false);
            while let Some(due) = events.next_if(|e| e.at.get() as usize <= from) {
                match due.payload {
                    Payload::Set { setting, value } => {
                        self.turn(setting & !EDIT, value);
                        lane |= setting & EDIT == 0;
                        changed = true;
                    }
                    Payload::Gains { output, gains } => {
                        if let Some(path) = self.paths.get_mut(output as usize) {
                            path.wanted = gains;
                        }
                    }
                    _ => {}
                }
            }
            if changed {
                // Every mixer lane has an initial value. Do not leak
                // the base while fading to it at Start or on a seek.
                self.aim(lane && self.fresh);
                self.fresh &= !lane;
            }
            let end = events.peek().map_or(signal.len(), |e| e.at.get() as usize);
            for (port, path) in self.paths.iter_mut().enumerate() {
                path.play(
                    step,
                    &signal[from..end],
                    &mut outputs.audio(port)[from..end],
                );
            }
            from = end;
        }
    }
}

/// The loudest that each track and the whole mix have been since someone looked.
/// Neither side ever waits for the other.
#[derive(Debug, Default)]
pub struct Levels {
    loudest: Box<[[AtomicU32; 2]]>,
    traces: Box<[Trace]>,
    /// One for the mix, and one for a track that somebody chooses.
    pub(crate) ears: [Ear; 2],
    /// What is behind each device, by its id.
    taps: HashMap<u64, Arc<Tap>>,
}

impl Levels {
    pub(crate) fn new(count: usize, devices: impl Iterator<Item = u64>) -> Self {
        Self {
            ears: Default::default(),
            taps: devices.map(|id| (id, Arc::default())).collect(),
            loudest: (0..count).map(|_| Default::default()).collect(),
            traces: (0..count).map(|_| Trace::default()).collect(),
        }
    }

    pub(crate) fn tap(&self, device: u64) -> Option<&Arc<Tap>> {
        self.taps.get(&device)
    }

    /// How many tracks there are, and the mix.
    pub(crate) fn count(&self) -> usize {
        self.traces.len()
    }

    /// What a track looks like, or after the last of them the whole mix.
    #[must_use]
    pub fn trace(&self, number: usize) -> Option<&Trace> {
        self.traces.get(number)
    }

    pub(crate) fn tell(&self, number: usize, loudest: Frame) {
        if let Some(level) = self.loudest.get(number) {
            for (level, loudest) in level.iter().zip(loudest) {
                // Numbers from 0 up sort the same way as their bits do.
                level.fetch_max(loudest.max(0.0).to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// The loudest since the last time, and start again.
    pub(crate) fn take(&self) -> Vec<Frame> {
        let take = |level: &AtomicU32| f32::from_bits(level.swap(0, Ordering::Relaxed));
        self.loudest
            .iter()
            .map(|[left, right]| [take(left), take(right)])
            .collect()
    }
}
