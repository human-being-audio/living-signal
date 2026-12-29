use std::sync::{Arc, OnceLock};

use timing::{
    AcceptedPlan, HistoryError, Loop, Occurrence, OutOfRange, Pulse, RenderFrame, Repeat, Route,
};

use crate::engine::{Buffers, PrepareError, ScheduleError, Start};

/// How often the song can change while one engine plays.
const ROOM: usize = 1_024;

/// Every change of the loop and of the tempo, for all devices to read. One side adds
/// to it, and neither ever waits for the other.
#[derive(Debug)]
pub(crate) struct Changes {
    /// What the devices began with. They let go of it while they play, so somebody
    /// else has to keep it, or the audio thread would be the one to free it.
    _began: Pulse,
    all: Box<[OnceLock<Box<Change>>]>,
}

/// What holds from a moment on, all of it worked out already.
#[derive(Debug)]
pub(crate) struct Change {
    pub(crate) from: Occurrence,
    pub(crate) repeat: Option<Repeat>,
    pub(crate) pulse: Pulse,
}

impl Changes {
    pub(crate) fn get(&self, number: usize) -> Option<&Change> {
        self.all.get(number)?.get().map(|change| &**change)
    }
}

/// The side that adds to them. It knows how the song goes as well as the devices do,
/// so it never tells them something that they can't follow.
#[derive(Debug)]
pub(crate) struct Teller {
    changes: Arc<Changes>,
    /// How many there are.
    count: usize,
    last: Occurrence,
    route: Route,
    pulse: Pulse,
    first: RenderFrame,
    buffers: Buffers,
}

impl Teller {
    pub(crate) fn new(start: &Start, buffers: Buffers) -> Result<Self, PrepareError> {
        let repeat = start
            .looping
            .map(|looping| start.pulse.tempo.repeat(looping));
        if repeat.is_some_and(|repeat| !repeat.is_ok_and(|repeat| buffers.hold(&repeat))) {
            return Err(PrepareError::LoopTooShort);
        }
        let (pulse, started) = (start.pulse.clone(), Occurrence::new(start.pre_roll.into()));
        let route = Route::starting(started, start.from, pulse.tempo.clone(), start.looping);
        Ok(Self {
            changes: Arc::new(Changes {
                _began: pulse.clone(),
                all: (0..ROOM).map(|_| OnceLock::new()).collect(),
            }),
            count: 0,
            last: Occurrence::new(i64::MIN),
            route: route?,
            pulse,
            first: start.first,
            buffers,
        })
    }

    pub(crate) const fn changes(&self) -> &Arc<Changes> {
        &self.changes
    }

    /// Tell every device to repeat another part from a moment on that none of them
    /// has come to yet, when the engine is about to play `next`.
    pub(crate) fn change_loop(
        &mut self,
        (from, looping): (Occurrence, Option<Loop>),
        plan: &AcceptedPlan,
        next: RenderFrame,
    ) -> Result<(), ScheduleError> {
        self.change(from, looping, self.pulse.clone(), plan, next)
    }

    /// The same for the tempos and the time signatures.
    pub(crate) fn change_pulse(
        &mut self,
        (from, pulse): (Occurrence, &Pulse),
        plan: &AcceptedPlan,
        next: RenderFrame,
    ) -> Result<(), ScheduleError> {
        self.change(from, self.route.looping(), pulse.clone(), plan, next)
    }

    fn change(
        &mut self,
        from: Occurrence,
        looping: Option<Loop>,
        pulse: Pulse,
        plan: &AcceptedPlan,
        next: RenderFrame,
    ) -> Result<(), ScheduleError> {
        let repeat = looping
            .map(|looping| pulse.tempo.repeat(looping))
            .transpose();
        let repeat = repeat.map_err(|OutOfRange| ScheduleError::LoopTooShort)?;
        if !repeat.is_none_or(|repeat| self.buffers.hold(&repeat)) {
            return Err(ScheduleError::LoopTooShort);
        }
        // Before anything is played, nothing is too late.
        if next > self.first {
            let nodes = plan.graph().nodes.iter().zip(&plan.plan().nodes);
            for (node, planned) in nodes {
                let played = next.occurrence(planned.input_latency);
                let played = played.and_then(|played| played.in_song(node.nudge));
                if played? > from {
                    return Err(ScheduleError::TooLate);
                }
            }
        }
        let free = self.changes.all.get(self.count);
        let free = free.ok_or(ScheduleError::Full)?;
        if self.last > from {
            return Err(ScheduleError::OutOfOrder);
        }
        let turned = self.route.turn(from, pulse.tempo.clone(), looping);
        turned.map_err(|error| match error {
            HistoryError::Late => ScheduleError::TooLate,
            _ => ScheduleError::OutOfRange,
        })?;
        let change = Box::new(Change {
            from,
            repeat,
            pulse: pulse.clone(),
        });
        // Nobody else adds to them, so it was free.
        free.set(change).map_err(|_| ScheduleError::Full)?;
        (self.count, self.last, self.pulse) = (self.count + 1, from, pulse);
        Ok(())
    }
}
