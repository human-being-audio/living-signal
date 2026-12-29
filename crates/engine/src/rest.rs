//! When an engine whose song has stopped has nothing left to say.

use std::sync::atomic::{
    AtomicI64, AtomicU32,
    Ordering::{Acquire, Relaxed, Release},
};

use timing::{AcceptedPlan, Latency, RenderFrame};

use crate::processor::{Frame, Processor};

/// Whatever is no louder than this counts as silence. It is −120 dB, which is
/// also where a sound that only ever halves has to be let go.
const QUIET: f32 = 1e-6;

/// How long ago anything was heard or said in an engine at rest.
#[derive(Debug)]
pub(crate) struct Rest {
    /// The first frame after the last on which something happened.
    busy_to: AtomicI64,
    /// How often something was sent to it.
    sent: AtomicU32,
    /// How many quiet frames it takes until nothing is on its way any more.
    needs: i64,
}

impl Rest {
    pub(crate) fn new(
        plan: &AcceptedPlan,
        processors: &[Box<dyn Processor>],
        sample_rate: u32,
    ) -> Self {
        let remembers = processors.iter().filter_map(|device| device.remembers());
        let behind = plan.plan().nodes.iter().map(|node| node.input_latency);
        let needs = [
            i64::from(remembers.max().unwrap_or(0)),
            i64::from(behind.max().map_or(0, Latency::get)),
            // For whatever is shorter than that and has nothing to say about it.
            i64::from(sample_rate),
        ];
        Self {
            busy_to: AtomicI64::new(i64::MIN),
            sent: AtomicU32::new(0),
            needs: needs.iter().sum(),
        }
    }

    /// Something was sent to it. It is on its way already.
    pub(crate) fn send(&self) {
        self.sent.fetch_add(1, Release);
    }

    pub(crate) fn sent(&self) -> u32 {
        self.sent.load(Acquire)
    }

    /// Something happens up to this frame.
    pub(crate) fn keep_up(&self, to: RenderFrame) {
        self.busy_to.fetch_max(to.get(), Relaxed);
    }

    /// Whether nothing has happened for so long that nothing can come of it.
    pub(crate) fn is_quiet(&self, next: RenderFrame) -> bool {
        let busy_to = self.busy_to.load(Relaxed);
        next.get().saturating_sub(busy_to) >= self.needs
    }
}

pub(crate) fn is_quiet(sound: &[Frame]) -> bool {
    sound.iter().flatten().all(|side| side.abs() <= QUIET)
}
