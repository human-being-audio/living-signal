use std::fmt;

use timing::{
    AcceptedPlan, Block, Latency, Loop, NodeId, Occurrence, OutOfRange, Pulse, RenderFrame,
};

use crate::{
    Crew,
    engine::{Buffers, Engine, PrepareError, RenderError, Schedule, ScheduleError, Start},
    processor::{Payload, Processor},
    seat::{Seat, Turns, seats},
    wire::{Fault, Feed, Wire},
};

/// Runs one accepted plan on one thread, in the plainest way that is correct.
/// Faster executors are judged against it.
pub struct Renderer {
    plan: AcceptedPlan,
    seats: Vec<Seat>,
    wires: Vec<Vec<Wire>>,
    feeds: Vec<Feed>,
    longest_block: u32,
    turns: Turns,
    /// The song has been asked to stop.
    is_stopping: bool,
    next: RenderFrame,
    failed: Option<RenderError>,
}

impl fmt::Debug for Renderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Renderer")
            .field("plan", &self.plan)
            .field("next", &self.next)
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl Renderer {
    /// Set everything up, so that rendering itself needs no memory.
    ///
    /// # Errors
    /// The processors or the buffers do not fit the plan.
    pub fn new(
        plan: AcceptedPlan,
        processors: Vec<Box<dyn Processor>>,
        start: &Start,
        buffers: Buffers,
    ) -> Result<Self, PrepareError> {
        let turns = Turns::new(&plan, (start, buffers), &processors)?;
        let seats = seats(&plan, processors, start, buffers, &turns)?;
        let nodes = plan.graph().nodes.iter().zip(&plan.plan().nodes);
        let wires = nodes.map(|(node, planned)| {
            let inputs = node.inputs.iter().zip(&planned.pads);
            let wire = |(input, &pad): (&timing::Connection, _)| {
                let from = input.from;
                let room = seats[from.node.index()].outputs[from.output as usize].room();
                Ok(Wire::new(input.transfer.plus(pad)?, room))
            };
            inputs.map(wire).collect()
        });
        Ok(Self {
            wires: wires.collect::<Result<_, OutOfRange>>()?,
            feeds: seats.iter().map(|_| Feed::new(buffers)).collect(),
            seats,
            longest_block: buffers.block,
            turns,
            is_stopping: false,
            next: start.first,
            failed: None,
            plan,
        })
    }

    fn render_block(&mut self, frames: u32) -> Result<(), RenderError> {
        if frames > self.longest_block {
            return Err(RenderError::BlockTooLong);
        }
        let block = Block::new(self.next, frames)?;
        self.turns.stop.settle(self.next);
        for &node in &self.plan.plan().order {
            let index = node.index();
            // Set aside while the outputs of other seats are read.
            let mut heard = std::mem::take(&mut self.seats[index].heard);
            let inputs = &self.plan.graph().nodes[index].inputs;
            for ((wire, input), heard) in self.wires[index].iter_mut().zip(inputs).zip(&mut heard) {
                let from = &self.seats[input.from.node.index()];
                wire.carry(block, &from.outputs[input.from.output as usize], heard)?;
            }
            let seat = &mut self.seats[index];
            seat.heard = heard;
            seat.listen(block, self.feeds[index].carry(block).map(Ok))?;
            seat.run(block)?;
        }
        self.next = block.end();
        Ok(())
    }
}

impl Schedule for Renderer {
    fn next(&self) -> RenderFrame {
        self.next
    }

    fn plan(&self) -> &AcceptedPlan {
        &self.plan
    }

    fn schedule(
        &mut self,
        node: NodeId,
        occurrence: Occurrence,
        payload: Payload,
    ) -> Result<(), ScheduleError> {
        let due = due(&self.plan, node, occurrence, self.next)?;
        let is_of_song = !self.is_stopping;
        let pushed = self.feeds[node.index()].push(due, occurrence, payload, is_of_song);
        pushed.map_err(|fault| match fault {
            Fault::Full => ScheduleError::Full,
            Fault::OutOfOrder => ScheduleError::OutOfOrder,
        })
    }

    fn change_loop(
        &mut self,
        from: Occurrence,
        looping: Option<Loop>,
    ) -> Result<(), ScheduleError> {
        let teller = &mut self.turns.teller;
        teller.change_loop((from, looping), &self.plan, self.next)
    }

    fn change_pulse(&mut self, from: Occurrence, pulse: &Pulse) -> Result<(), ScheduleError> {
        let teller = &mut self.turns.teller;
        teller.change_pulse((from, pulse), &self.plan, self.next)
    }

    fn stop(&mut self) {
        self.is_stopping = true;
        self.turns.stop.ask();
    }
}

impl Engine for Renderer {
    fn render(&mut self, frames: u32) -> Result<(), RenderError> {
        let result = self.failed.map_or_else(|| self.render_block(frames), Err);
        self.failed = result.err();
        result
    }

    /// It is what everything else is judged against, so it stays simple.
    fn hire(&self, _: &std::sync::Arc<Crew>) {}
}

/// The frame at which a node hears a moment of the source, if it still can.
pub(crate) fn due(
    plan: &AcceptedPlan,
    node: NodeId,
    occurrence: Occurrence,
    next: RenderFrame,
) -> Result<RenderFrame, ScheduleError> {
    let planned = plan
        .plan()
        .nodes
        .get(node.index())
        .ok_or(ScheduleError::UnknownNode)?;
    let behind: Latency = planned.input_latency;
    let due = occurrence
        .arrives(behind)
        .map_err(|OutOfRange| ScheduleError::OutOfRange)?;
    if due < next {
        Err(ScheduleError::TooLate)
    } else {
        Ok(due)
    }
}
