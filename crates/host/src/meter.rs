use std::{
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
    time::Duration,
};

use crate::Caught;

/// How finely the time is measured: hundredths of what a callback may take.
const STEPS: usize = 200;

/// Counts from the audio thread, without ever making it wait.
#[derive(Debug)]
pub struct Meter {
    /// How many callbacks took each hundredth of their time. The last holds
    /// everything slower.
    steps: [AtomicU32; STEPS + 1],
    worst: AtomicU64,
    frames: AtomicU32,
    missed: AtomicU32,
    over: AtomicU32,
    nonsense: AtomicU32,
    dropouts: AtomicU32,
}

/// What a [`Meter`] saw. Times are shares of what a callback may take.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub callbacks: u32,
    pub median: f32,
    pub p999: f32,
    pub worst: f32,
    /// Callbacks that took longer than they may.
    pub missed: u32,
    /// Gaps the sound card reported.
    pub dropouts: u32,
    pub caught: Caught,
}

impl Default for Meter {
    fn default() -> Self {
        Self {
            steps: [const { AtomicU32::new(0) }; STEPS + 1],
            worst: AtomicU64::new(0),
            frames: AtomicU32::new(0),
            missed: AtomicU32::new(0),
            over: AtomicU32::new(0),
            nonsense: AtomicU32::new(0),
            dropouts: AtomicU32::new(0),
        }
    }
}

impl Meter {
    pub(crate) fn requested(&self, frames: usize) {
        self.frames
            .store(u32::try_from(frames).unwrap_or(u32::MAX), Ordering::Relaxed);
    }

    /// Latest request in frames, deadlines missed and dropouts reported
    /// since opening. The window need not read the whole histogram.
    #[must_use]
    pub fn health(&self) -> (u32, u32, u32) {
        (
            self.frames.load(Ordering::Relaxed),
            self.missed.load(Ordering::Relaxed),
            self.dropouts.load(Ordering::Relaxed),
        )
    }

    /// One callback took `spent` of the `allowed` time.
    pub fn record(&self, spent: Duration, allowed: Duration, caught: Caught) {
        let ten_thousandths = spent.as_nanos() * 10_000 / allowed.as_nanos().max(1);
        let ten_thousandths = u64::try_from(ten_thousandths).unwrap_or(u64::MAX);
        let step = usize::try_from(ten_thousandths / 100)
            .unwrap_or(STEPS)
            .min(STEPS);
        self.steps[step].fetch_add(1, Ordering::Relaxed);
        if step >= 100 {
            self.missed.fetch_add(1, Ordering::Relaxed);
        }
        self.worst.fetch_max(ten_thousandths, Ordering::Relaxed);
        self.over.fetch_add(caught.over, Ordering::Relaxed);
        self.nonsense.fetch_add(caught.nonsense, Ordering::Relaxed);
    }

    pub fn dropout(&self) {
        self.dropouts.fetch_add(1, Ordering::Relaxed);
    }

    #[must_use]
    pub fn report(&self) -> Report {
        let steps: Vec<_> = self
            .steps
            .iter()
            .map(|step| step.load(Ordering::Relaxed))
            .collect();
        let callbacks: u32 = steps.iter().sum();
        // The upper edge of the step that this share of callbacks fits in.
        let within = |thousandths: u64| {
            let wanted = (u64::from(callbacks) * thousandths).div_ceil(1_000);
            let mut seen = 0;
            let step = steps.iter().position(|&count| {
                seen += u64::from(count);
                seen >= wanted
            });
            f32::from(u16::try_from(step.unwrap_or(0) + 1).unwrap_or(u16::MAX)) / 100.0
        };
        let worst = u32::try_from(self.worst.load(Ordering::Relaxed)).unwrap_or(u32::MAX);
        #[expect(clippy::cast_precision_loss, reason = "it is a rough share")]
        let worst = worst as f32 / 10_000.0;
        Report {
            callbacks,
            median: if callbacks == 0 { 0.0 } else { within(500) },
            p999: if callbacks == 0 { 0.0 } else { within(999) },
            worst,
            missed: steps[100..].iter().sum(),
            dropouts: self.dropouts.load(Ordering::Relaxed),
            caught: Caught {
                over: self.over.load(Ordering::Relaxed),
                nonsense: self.nonsense.load(Ordering::Relaxed),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn micros(spent: u64) -> Duration {
        Duration::from_micros(spent)
    }

    #[test]
    fn a_report_sums_up_every_callback() {
        let meter = Meter::default();
        assert_eq!(meter.report(), Report::default());
        for _ in 0..998 {
            meter.record(micros(105), micros(1_000), Caught::default());
        }
        meter.record(
            micros(555),
            micros(1_000),
            Caught {
                over: 3,
                nonsense: 1,
            },
        );
        meter.record(
            micros(2_500),
            micros(1_000),
            Caught {
                over: 1,
                nonsense: 0,
            },
        );
        meter.dropout();
        let expected = Report {
            callbacks: 1_000,
            median: 0.11,
            p999: 0.56,
            worst: 2.5,
            missed: 1,
            dropouts: 1,
            caught: Caught {
                over: 4,
                nonsense: 1,
            },
        };
        assert_eq!(meter.report(), expected);
    }

    #[test]
    fn a_callback_that_takes_exactly_its_time_has_missed() {
        let meter = Meter::default();
        meter.record(micros(999), micros(1_000), Caught::default());
        assert_eq!(meter.report().missed, 0);
        meter.record(micros(1_000), micros(1_000), Caught::default());
        assert_eq!(meter.report().missed, 1);
    }
}
