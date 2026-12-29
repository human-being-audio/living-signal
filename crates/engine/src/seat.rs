mod hands;

use std::{fmt, sync::Arc};

use timing::{AcceptedPlan, Block, BlockOffset, Latency, NodeId, Nudge, Occurrence, OutOfRange};

use crate::{
    changes::Teller,
    course::Course,
    engine::{Buffers, PrepareError, RenderError, Start},
    processor::{Eagerness, Event, Inputs, Now, Outputs, Payload, Processor},
    rest::{Rest, is_quiet},
    stop::{Going, Sent, Stop},
    wire::{Fault, Signal},
};

/// One device with everything it needs to work through a block. Both engines
/// run devices this way, and differ only in how they carry sound between them.
pub(crate) struct Seat {
    processor: Box<dyn Processor>,
    pub(crate) heard: Vec<Signal>,
    scheduled: Vec<Event>,
    hands: hands::Hands,
    pub(crate) outputs: Vec<Signal>,
    course: Course,
    has_stopped: bool,
    going: Going,
    rest: Arc<Rest>,
    node: NodeId,
    behind: Latency,
    nudge: Nudge,
    /// It put out something that is not a number, and says nothing more.
    silenced: bool,
}

impl fmt::Debug for Seat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Seat")
            .field("node", &self.node)
            .finish_non_exhaustive()
    }
}

/// Every key can go up in one block and a sound can end, with everything that was sent
/// for it.
pub(crate) const ENDS: usize = 257;

/// What all devices of an engine are told of the song.
#[derive(Debug)]
pub(crate) struct Turns {
    pub(crate) teller: Teller,
    pub(crate) stop: Arc<Stop>,
    pub(crate) rest: Arc<Rest>,
}

impl Turns {
    pub(crate) fn new(
        plan: &AcceptedPlan,
        (start, buffers): (&Start, Buffers),
        processors: &[Box<dyn Processor>],
    ) -> Result<Self, PrepareError> {
        let early = plan.graph().nodes.iter().map(|node| node.nudge.early());
        let early = early.max().unwrap_or_default();
        let rate = start.pulse.tempo.sample_rate();
        Ok(Self {
            teller: Teller::new(start, buffers)?,
            stop: Arc::new(Stop::new(start.first, early)),
            rest: Arc::new(Rest::new(plan, processors, rate)),
        })
    }
}

/// Give every node of a plan its device.
pub(crate) fn seats(
    plan: &AcceptedPlan,
    processors: Vec<Box<dyn Processor>>,
    start: &Start,
    buffers: Buffers,
    turns: &Turns,
) -> Result<Vec<Seat>, PrepareError> {
    if processors.len() != plan.graph().nodes.len() {
        return Err(PrepareError::WrongProcessorCount);
    }
    if buffers.block == 0 {
        return Err(PrepareError::NoRoom);
    }
    let nodes = plan.graph().nodes.iter().zip(&plan.plan().nodes);
    let room = buffers.events.checked_mul(2).ok_or(PrepareError::NoRoom)?;
    let scheduled = room.checked_add(ENDS).ok_or(PrepareError::NoRoom)?;
    let ports: Vec<_> = processors
        .iter()
        .map(|device| {
            if device.sends_keys() {
                buffers.events.max(crate::halves::EVENTS)
            } else {
                buffers.events
            }
        })
        .collect();
    let seat = |(id, (processor, (node, planned))): (NodeId, _)| {
        let (node, planned): (&timing::Node, &timing::NodePlan) = (node, planned);
        // Everything that waited can come due together with everything new.
        let heard = |input: &timing::Connection| {
            Signal::new(buffers.block, ports[input.from.node.index()] * 2)
        };
        let output = |_: &_| Signal::new(buffers.block, ports[id.index()]);
        let mut processor: Box<dyn Processor> = processor;
        if !processor.fits(node.inputs.len(), node.outputs.len(), buffers.block) {
            return Err(PrepareError::WrongBuffers { node: id });
        }
        processor.reserve_events(scheduled);
        Ok(Seat {
            processor,
            heard: node.inputs.iter().map(heard).collect(),
            scheduled: Vec::with_capacity(scheduled),
            hands: hands::Hands::new(room),
            outputs: node.outputs.iter().map(output).collect(),
            course: Course::new(start, buffers, turns)?,
            has_stopped: false,
            going: Going::default(),
            rest: Arc::clone(&turns.rest),
            node: id,
            behind: planned.input_latency,
            nudge: node.nudge,
            silenced: false,
        })
    };
    (0..)
        .map(NodeId::new)
        .zip(processors.into_iter().zip(nodes))
        .map(seat)
        .collect()
}

impl Seat {
    pub(crate) fn eagerness(&self) -> Eagerness {
        self.processor.eagerness()
    }

    /// Whether it is worth giving to another thread.
    pub(crate) fn is_heavy(&self) -> bool {
        self.processor.is_heavy()
    }

    pub(crate) const fn node(&self) -> NodeId {
        self.node
    }

    /// Take in what was sent to it for the next block, in time order.
    ///
    /// # Errors
    /// The first that couldn't be delivered.
    pub(crate) fn listen(
        &mut self,
        block: Block,
        sent: impl Iterator<Item = Result<Sent, RenderError>>,
    ) -> Result<(), RenderError> {
        self.scheduled.clear();
        let mut stops = self.stops_in(block)?;
        let mut messages = sent.peekable();
        while let Some(sent) = messages.next() {
            let sent = sent?;
            if let Some(at) = stops.take_if(|at| *at <= sent.event.at) {
                self.end(block, at)?;
            }
            if sent.is_of_song
                && let Some(stop) = self.course.stops_at()
                && stop <= sent.event.occurrence.in_song(self.nudge)?
            {
                // Gains stay even when another message on this very
                // frame must be dropped. Never take its whole group.
                if matches!(sent.event.payload, Payload::Gains { .. }) {
                    self.scheduled.push(sent.event);
                }
                continue;
            }
            let start = self.scheduled.len();
            let mut hand = sent.by_hand;
            self.scheduled.push(sent.event);
            let together = |other: &Result<Sent, RenderError>| {
                other.as_ref().is_ok_and(|other| {
                    other.event.at == sent.event.at
                        && other.event.occurrence == sent.event.occurrence
                        && other.is_of_song == sent.is_of_song
                })
            };
            while let Some(next) = messages.next_if(together) {
                let next = next?;
                hand |= next.by_hand;
                self.scheduled.push(next.event);
            }
            let frame = &mut self.scheduled[start..];
            if hand {
                self.hands.order(frame);
            }
            for event in frame {
                self.going.follow(event.payload, sent.is_of_song);
            }
        }
        if let Some(at) = stops {
            self.end(block, at)?;
        }
        Ok(())
    }

    /// Where in this block the song stops.
    fn stops_in(&self, block: Block) -> Result<Option<BlockOffset>, OutOfRange> {
        let Some(stop) = self.course.stops_at().filter(|_| !self.has_stopped) else {
            return Ok(None);
        };
        let first = block.start().occurrence(self.behind)?.in_song(self.nudge)?;
        // One that never rolls stopped long ago.
        let since = stop.get().saturating_sub(first.get()).max(0);
        Ok(u32::try_from(since).ok().and_then(|at| block.offset(at)))
    }

    /// The song stops here. Its keys go up and its sound ends before anything new starts.
    fn end(&mut self, block: Block, at: BlockOffset) -> Result<(), OutOfRange> {
        let occurrence = block.frame_at(at)?.occurrence(self.behind)?;
        let ends = |payload| Event {
            occurrence,
            at,
            payload,
        };
        self.scheduled.extend(self.going.end().map(ends));
        self.has_stopped = true;
        Ok(())
    }

    /// Work through a block. What the device hears has to be in place already.
    /// A device whose output is not a number is silenced for good, and reported
    /// once.
    pub(crate) fn run(&mut self, block: Block) -> Result<(), RenderError> {
        for heard in &self.heard {
            fault(self.node, heard.fault)?;
        }
        for output in &mut self.outputs {
            output.clear(block);
        }
        if self.silenced {
            return Ok(());
        }
        let first = block.start().occurrence(self.behind)?.in_song(self.nudge)?;
        let end = block.end().occurrence(self.behind)?.in_song(self.nudge)?;
        self.course.forget_before(first);
        self.course.follow(first, end)?;
        let known = block.start().occurrence(self.behind)?;
        let known = self.processor.knows(known, block.len()).min(block.len());
        let after = first.get().checked_add(known.into()).ok_or(OutOfRange)?;
        let after = Occurrence::new(after);
        let before = self.course.pieces(first, known).map(|piece| (0, piece));
        let after = self.course.pieces(after, block.len() - known);
        let mut busy = false;
        for (skipped, piece) in before.chain(after.map(|piece| (known, piece))) {
            let piece = piece?;
            let offset = skipped + piece.offset;
            let from = block.offset(offset).ok_or(OutOfRange)?;
            let part = Block::new(block.frame_at(from)?, piece.len)?;
            let now = Now {
                block: part,
                offset,
                occurrence: part.start().occurrence(self.behind)?,
                transport: piece.transport,
                tempo: piece.tempo,
                pulse: piece.pulse,
            };
            let inputs = Inputs {
                heard: &self.heard,
                scheduled: &self.scheduled,
                from,
                len: piece.len,
            };
            let mut outputs = Outputs {
                events_full: false,
                busy: false,
                signals: &mut self.outputs,
                whole: block,
                from: offset,
                len: piece.len,
            };
            self.processor.process(&now, &inputs, &mut outputs);
            busy |= outputs.busy;
            if outputs.events_full {
                return Err(RenderError::EventsFull { node: self.node });
            }
        }
        let sound = |output: &Signal| {
            output.audio[..block.len() as usize]
                .iter()
                .flatten()
                .all(|s| s.is_finite())
        };
        if !self.outputs.iter().all(sound) {
            self.silenced = true;
            self.outputs
                .iter_mut()
                .for_each(|output| output.clear(block));
            return Err(RenderError::NotANumber { node: self.node });
        }
        for output in &self.outputs {
            fault(self.node, output.fault)?;
        }
        if self.has_stopped {
            let quiet = |output: &Signal| is_quiet(&output.audio[..block.len() as usize]);
            let goes_on = self.processor.remembers().is_none();
            if busy || goes_on || !self.outputs.iter().all(quiet) {
                self.rest.keep_up(block.end());
            }
        }
        Ok(())
    }
}

pub(crate) fn fault(node: NodeId, fault: Option<Fault>) -> Result<(), RenderError> {
    match fault {
        None => Ok(()),
        Some(Fault::Full) => Err(RenderError::EventsFull { node }),
        Some(Fault::OutOfOrder) => Err(RenderError::EventsOutOfOrder { node }),
    }
}
