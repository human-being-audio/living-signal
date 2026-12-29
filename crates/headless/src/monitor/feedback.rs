//! A microphone can hear its own track from the speakers. Try a short silence to tell
//! a howl from a loud held note. This can miss feedback, especially with long echoes.

/// All thresholds compare power. About −12 dBFS, a peak within 4.5 dB of the
/// average, and a fall of more than 6 dB when the monitor falls silent.
const LOUD: f64 = 0.063_096;
const STEADY: f64 = 2.818;
const FALL: f64 = 0.251;

#[derive(Default)]
struct Channel {
    sum: f64,
    peak: f64,
    /// Leave this level alone until the sound dies away or gains another 3 dB.
    passed: f64,
    /// The power before we tried silence, if we suspected feedback on this side.
    suspect: Option<f64>,
}

impl Channel {
    fn add(&mut self, sample: f32) {
        let power = f64::from(sample) * f64::from(sample);
        self.peak = self.peak.max(power);
        self.sum += power;
    }

    fn take(&mut self, frames: u32) -> f64 {
        self.peak = 0.0;
        std::mem::take(&mut self.sum) / f64::from(frames)
    }

    fn inspect(&mut self, frames: u32) {
        let peak = self.peak;
        let power = self.take(frames);
        if power < LOUD / 16.0 {
            self.passed = 0.0;
        }
        if power >= LOUD.max(self.passed * 2.0) && peak <= STEADY * power {
            self.suspect = Some(power);
        }
    }

    fn fell(&mut self, frames: u32) -> bool {
        let now = self.take(frames);
        let Some(before) = self.suspect.take() else {
            return false;
        };
        self.passed = before;
        now < before * FALL
    }
}

pub(super) struct Guard {
    channels: [Channel; 2],
    /// Four of these make the observation, at least two the silence.
    length: u32,
    probe: u32,
    heard: u32,
    silent: u32,
    tripped: bool,
}

impl Guard {
    pub(super) fn new(rate: u32) -> Self {
        let length = (rate / 20).max(1);
        Self {
            channels: <_>::default(),
            length,
            probe: length * 2,
            heard: 0,
            silent: 0,
            tripped: false,
        }
    }

    /// Wait for the sound card, the devices, 10 ms for the room and the 50 ms
    /// measurement. A slow or wrong clock cannot cause a silence over 1.25 s.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the time is positive and bounded before converting to frames"
    )]
    pub(super) fn wait_for(&mut self, milliseconds: f64, devices: u32) {
        let card = milliseconds.clamp(0.0, 1250.0) * f64::from(self.length) / 50.0;
        let room = self.length / 5;
        let probe = (card.ceil() as u32)
            .saturating_add(devices)
            .saturating_add(room + self.length);
        self.probe = probe.clamp(self.length * 2, self.length.saturating_mul(25));
    }

    pub(super) const fn tripped(&self) -> bool {
        self.tripped
    }

    pub(super) fn allows(&mut self, frame: [f32; 2]) -> bool {
        if self.tripped {
            return false;
        }
        // Only the last 50 ms count. Allow the old sound to leave the room first.
        if self.silent <= self.length {
            for (channel, sample) in self.channels.iter_mut().zip(frame) {
                channel.add(sample);
            }
        }
        if self.silent > 0 {
            self.silent -= 1;
            if self.silent == 0 {
                for channel in &mut self.channels {
                    self.tripped |= channel.fell(self.length);
                }
            }
        } else {
            self.heard += 1;
            if self.heard == self.length * 4 {
                for channel in &mut self.channels {
                    channel.inspect(self.heard);
                    if channel.suspect.is_some() {
                        self.silent = self.probe;
                    }
                }
                self.heard = 0;
            }
        }
        self.silent == 0 && !self.tripped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIFTH: usize = 9600;

    #[test]
    fn a_howl_on_either_channel_stays_off_after_the_input_dies_away() {
        for howling in [[0.0, 0.5], [0.5, 0.0]] {
            let mut guard = Guard::new(48_000);
            for _ in 0..FIFTH - 1 {
                assert!(guard.allows(howling));
            }
            assert!(!guard.allows(howling));
            assert!(!guard.tripped());
            // The room takes 50 ms to go quiet.
            for _ in 0..FIFTH / 4 {
                assert!(!guard.allows(howling));
            }
            for _ in 0..FIFTH / 4 {
                assert!(!guard.allows([0.2; 2]));
            }
            assert!(guard.tripped());
            assert!(!guard.allows(howling));
        }
    }

    #[test]
    fn a_steady_note_is_let_through_again_and_only_tested_once_at_each_level() {
        let mut guard = Guard::new(48_000);
        for level in [0.3, 0.6] {
            let times = (0..FIFTH * 6).filter(|_| !guard.allows([level; 2])).count();
            assert_eq!(times, FIFTH / 2);
            assert!(!guard.tripped());
        }
    }

    #[test]
    fn a_quiet_tone_and_loud_peaks_are_left_alone() {
        let mut guard = Guard::new(48_000);
        for frame in 0..FIFTH * 4 {
            let pulse = if frame % 8 == 0 { 1.0 } else { 0.0 };
            assert!(guard.allows([0.23, pulse]));
        }
    }
}
