use std::{f32::consts::TAU, sync::LazyLock};

use engine::{Inputs, Now, Outputs, Processor};
use project::parameter::{DRIVE, OVERSAMPLING};

use crate::devices::Knobs;

/// Points worked out for every frame while oversampling.
const TIMES: usize = 4;

/// The length of the filter, in those points.
const TAPS: usize = 129;

/// What going up and coming down again costs. The device always takes this long,
/// so that switching moves nothing after it.
pub(crate) const LATENCY: u32 = 32;

/// How many frames of input one oversampled point depends on.
const REACH: usize = TAPS / TIMES;

/// Frames it takes to change over.
const FADE: f32 = 64.0;

const GAIN: f32 = 2.5;

/// The most recent values, by how long ago they were. `N` is a power of two.
#[derive(Clone)]
struct Past<const N: usize> {
    values: [f32; N],
    next: usize,
}

impl<const N: usize> Past<N> {
    const fn new() -> Self {
        Self {
            values: [0.0; N],
            next: 0,
        }
    }

    const fn push(&mut self, value: f32) {
        self.values[self.next] = value;
        self.next = (self.next + 1) & (N - 1);
    }

    const fn ago(&self, ago: usize) -> f32 {
        self.values[(self.next + N - 1 - ago) & (N - 1)]
    }
}

/// Soft distortion that can be oversampled, which keeps the harmonics it adds
/// from folding back down as false notes.
#[derive(Default)]
pub(crate) struct Drive {
    knobs: Knobs,
    sides: [Side; 2],
    first: bool,
    /// Once they differ, equal input alone can no longer prove equal history.
    separate: bool,
}

/// The same for one side.
#[derive(Clone)]
struct Side {
    filter: &'static [f32; TAPS],
    limit: f32,
    input: Past<128>,
    /// The distorted signal at the higher rate. Only kept up while it is used.
    shaped: Past<256>,
    on: bool,
    /// Where the switch was, because what comes out went in a while ago.
    switch: Past<64>,
    /// 0 is plain and 1 is oversampled.
    blend: f32,
}

impl Default for Side {
    fn default() -> Self {
        // Share only the coefficients. Resolve them while building the
        // device so processing never has to wait for initialization.
        static FILTER: LazyLock<[f32; TAPS]> = LazyLock::new(low_pass);
        Self {
            filter: LazyLock::force(&FILTER),
            limit: libm::tanhf(GAIN),
            input: Past::new(),
            shaped: Past::new(),
            on: false,
            switch: Past::new(),
            blend: 0.0,
        }
    }
}

/// A windowed sinc that keeps what the lower rate can hold.
#[expect(clippy::cast_precision_loss, reason = "the numbers are small")]
fn low_pass() -> [f32; TAPS] {
    let middle = (TAPS / 2) as f32;
    let mut filter = [0.0; TAPS];
    for (n, tap) in filter.iter_mut().enumerate() {
        let x = (n as f32 - middle) / TIMES as f32;
        let sinc = if n == TAPS / 2 {
            1.0
        } else {
            libm::sinf(TAU / 2.0 * x) / (TAU / 2.0 * x)
        };
        let turn = n as f32 / (TAPS - 1) as f32 * TAU;
        *tap = sinc * (0.42 - 0.5 * libm::cosf(turn) + 0.08 * libm::cosf(2.0 * turn));
    }
    let sum: f32 = filter.iter().sum();
    filter.map(|tap| tap / sum)
}

impl Side {
    fn shape(&self, sample: f32) -> f32 {
        libm::tanhf(sample * GAIN) / self.limit
    }

    /// Raise one frame of input to the higher rate and distort it there.
    #[expect(clippy::cast_precision_loss, reason = "it is 4")]
    fn raise(&mut self, ago: usize) {
        // The four phases hear the same past samples. Accumulate them side
        // by side in tap order, with the same signed zero as f32::sum.
        const _: () = assert!(TAPS % TIMES == 1);
        let mut sums = [-0.0; TIMES];
        let (groups, last) = self.filter.as_chunks::<TIMES>();
        for (k, taps) in groups.iter().enumerate() {
            let sample = self.input.ago(ago + k);
            for (sum, &tap) in sums.iter_mut().zip(taps) {
                *sum += tap * sample;
            }
        }
        // The 129th tap belongs to the first phase.
        sums[0] += last[0] * self.input.ago(ago + REACH);
        for sum in sums {
            self.shaped.push(self.shape(sum * TIMES as f32));
        }
    }

    /// Bring the higher rate back down.
    fn lower(&self) -> f32 {
        let taps = self.filter.iter().enumerate();
        taps.map(|(k, tap)| tap * self.shaped.ago(TIMES - 1 + k))
            .sum()
    }

    fn frame(&mut self, sample: f32, first: bool) -> f32 {
        self.input.push(sample);
        self.switch.push(if self.on { 1.0 } else { 0.0 });
        let target = self.switch.ago(LATENCY as usize);
        if self.blend == 0.0 && target > 0.0 {
            // Work out what would be here if it had been on all along.
            (1..=REACH).rev().for_each(|ago| self.raise(ago));
        }
        self.blend = if first {
            target
        } else {
            (self.blend + (target - self.blend).clamp(-1.0 / FADE, 1.0 / FADE)).clamp(0.0, 1.0)
        };
        let plain = |side: &Self| side.shape(side.input.ago(LATENCY as usize));
        if self.blend == 0.0 {
            return plain(self);
        }
        self.raise(0);
        let oversampled = self.lower();
        if self.blend >= 1.0 {
            return oversampled;
        }
        let plain = plain(self);
        plain + (oversampled - plain) * self.blend
    }
}

impl Drive {
    pub(crate) fn new(sound: u32) -> Self {
        Self {
            first: sound == 2,
            ..Self::default()
        }
    }

    fn frame(&mut self, [left, right]: [f32; 2]) -> [f32; 2] {
        if !self.separate && left.to_bits() != right.to_bits() {
            self.sides[1] = self.sides[0].clone();
            self.separate = true;
        }
        let a = self.sides[0].frame(left, self.first);
        let b = if self.separate {
            self.sides[1].frame(right, self.first)
        } else {
            a
        };
        // Keep the decision on the same frame as the delayed switch,
        // even if the two channels part inside the filter history.
        if self.first
            && self
                .sides
                .iter()
                .any(|s| s.input.ago(LATENCY as usize) != 0.0)
        {
            self.first = false;
        }
        [a, b]
    }
}

impl Processor for Drive {
    fn is_heavy(&self) -> bool {
        true
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let mut events = inputs.scheduled().peekable();
        let frames = inputs.audio(0).iter().zip(outputs.audio(0));
        for (at, (frame, out)) in (0..now.block.len()).zip(frames) {
            while let Some(due) = events.next_if(|due| due.at.get() == at) {
                self.knobs.turn(due.payload, &[OVERSAMPLING, DRIVE]);
                let on = self.knobs.get(OVERSAMPLING) >= 0.5;
                self.sides.iter_mut().for_each(|side| side.on = on);
            }
            // Keep the gain with the input, also when the higher rate
            // starts later and replays the history of the filter.
            let gain = self.knobs.get(DRIVE) / GAIN;
            *out = self.frame(frame.map(|v| v * gain));
        }
    }
}

#[cfg(test)]
mod tests;
