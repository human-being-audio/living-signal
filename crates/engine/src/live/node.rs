//! One device in the graph: what reaches it, and what it says.

use std::sync::{Arc, Mutex, PoisonError, atomic::Ordering};

use leyline::{Env, EventPorts, Incoming, Output, Parts, Ports, Process, PushError};
use timing::{Block, NodeId, OutOfRange, RenderFrame};

use super::{CHANNELS, Moving, Shared, build::ours};
use crate::{
    crew::Table,
    engine::RenderError,
    processor::{Event, Frame},
    seat::{Seat, fault},
    stop::Sent,
    wire::{Signal, Wire},
};

/// Write frames into the two sides of a port.
fn apart(frames: &[Frame], port: &mut Output<'_>) {
    for side in 0..CHANNELS {
        let out = port.channel(side.into());
        for (sample, frame) in out.iter_mut().zip(frames) {
            *sample = frame[usize::from(side)];
        }
    }
}

/// A node as Leyline sees it. The device itself is handed over once, when
/// Leyline makes the node's state.
pub(super) struct Node {
    pub(super) inputs: Box<[u16]>,
    pub(super) outputs: Box<[u16]>,
    pub(super) latency: u32,
    pub(super) kind: Kind,
    /// The node of ours that it belongs to.
    pub(super) owner: NodeId,
    /// What it hears goes to the speakers.
    pub(super) heard: bool,
    /// Our frame when Leyline counts 0.
    pub(super) first: RenderFrame,
    pub(super) state: Mutex<Option<State>>,
    pub(super) shared: Arc<Shared>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Device,
    /// Takes in what a heavy device hears, and puts it on the table.
    Begin,
    /// Has it done, and passes on what it says.
    End,
    /// Declares latency that the output before it already has. Leyline allows a
    /// device only one latency for all its outputs.
    Declared,
    /// A route that is slow in itself.
    Route,
}

pub(super) enum State {
    Device(Box<Seat>),
    /// The number of a job on the table.
    Begin(usize, Arc<Table>),
    End(usize, Arc<Table>),
    Declared,
    Silence,
    Route {
        wire: Wire,
        sent: Signal,
        heard: Signal,
    },
}

impl Node {
    fn run(
        &self,
        state: &mut State,
        start: u64,
        parts: &mut Parts<'_, Moving>,
    ) -> Result<(), RenderError> {
        let start = ours(self.first, start)?;
        let frames = parts.outputs.port(0).channel(0).len();
        let block = Block::new(start, u32::try_from(frames).map_err(|_| OutOfRange)?)?;
        match state {
            State::Device(seat) => {
                self.take_in(parts, block, seat)?;
                let result = seat.run(block);
                self.say(parts, block, seat, result)?;
            }
            State::Begin(number, table) => {
                let mut desk = table.desk(*number);
                self.take_in(parts, block, &mut desk.seat)?;
                desk.block = Some(block);
                drop(desk);
                table.put(*number);
                parts.outputs.port(0).fill(0.0);
            }
            State::End(number, table) => {
                let desk = table.get(*number);
                self.say(parts, block, &desk.seat, desk.result)?;
            }
            State::Silence => parts.outputs.port(0).fill(0.0),
            State::Declared => {
                let heard = parts.inputs.port(0);
                for side in 0..CHANNELS {
                    let mut port = parts.outputs.port(0);
                    port.channel(side.into())
                        .copy_from_slice(heard.channel(side.into()));
                }
                let mut out = parts.events_out.port(0);
                for item in parts.events_in.port(0) {
                    if let Incoming::Event(event) = item.kind {
                        out.push(item.frame, event)
                            .map_err(|error| self.lost(error))?;
                    }
                }
            }
            State::Route { wire, sent, heard } => {
                self.listen(parts, 0, block, sent)?;
                wire.carry(block, sent, heard)?;
                fault(self.owner, heard.fault)?;
                self.speak(parts, 0, block, heard)?;
            }
        }
        Ok(())
    }

    /// Collect everything that a device hears in a block.
    fn take_in(
        &self,
        parts: &Parts<'_, Moving>,
        block: Block,
        seat: &mut Seat,
    ) -> Result<(), RenderError> {
        for (port, heard) in (0..).zip(&mut seat.heard) {
            self.listen(parts, port, block, heard)?;
        }
        seat.listen(block, self.events(parts, seat.heard.len(), block))
    }

    /// Pass on what a device has said about a block.
    fn say(
        &self,
        parts: &mut Parts<'_, Moving>,
        block: Block,
        seat: &Seat,
        result: Result<(), RenderError>,
    ) -> Result<(), RenderError> {
        match result {
            Err(RenderError::NotANumber { node }) if !self.shared.strict => {
                // It says nothing more, and everything else plays on.
                let _first = self.shared.silenced.set(node);
            }
            result => result?,
        }
        for (port, output) in (0..).zip(&seat.outputs) {
            self.speak(parts, port, block, output)?;
        }
        // A node at the end of the graph has one output more, so that Leyline can
        // tell when it is heard. Only the speakers use it.
        if self.outputs.len() > seat.outputs.len() {
            let mut port = parts.outputs.port(seat.outputs.len());
            match seat.heard.first().filter(|_| self.heard) {
                Some(heard) => apart(&heard.audio, &mut port),
                None => port.fill(0.0),
            }
        }
        Ok(())
    }

    /// The events that reached a port. Leyline delivers one that comes too late
    /// on the first frame it can, and marks it.
    pub(super) fn events<'a>(
        &'a self,
        parts: &Parts<'a, Moving>,
        port: usize,
        block: Block,
    ) -> impl Iterator<Item = Result<Sent, RenderError>> + use<'a> {
        let node = self.owner;
        let shared = &self.shared;
        parts.events_in.port(port).iter().filter_map(move |item| {
            let Incoming::Event(Moving {
                occurrence,
                payload,
                is_of_song,
                by_hand,
            }) = item.kind
            else {
                return None;
            };
            if item.deferred {
                return Some(Err(RenderError::EventsFull { node }));
            }
            if by_hand {
                shared.hands[node.index()].fetch_add(1, Ordering::Relaxed);
            }
            if item.late {
                if shared.strict {
                    return Some(Err(RenderError::EventsLate { node }));
                }
                shared.late.fetch_add(1, Ordering::Relaxed);
            }
            let event = Event {
                occurrence,
                at: block.offset(item.frame)?,
                payload,
            };
            Some(Ok(Sent {
                event,
                is_of_song,
                by_hand,
            }))
        })
    }

    fn listen(
        &self,
        parts: &Parts<'_, Moving>,
        port: usize,
        block: Block,
        heard: &mut Signal,
    ) -> Result<(), RenderError> {
        heard.clear(block);
        let sound = parts.inputs.port(port);
        let sides = sound.channel(0).iter().zip(sound.channel(1));
        for (frame, (&left, &right)) in heard.audio.iter_mut().zip(sides) {
            *frame = [left, right];
        }
        for event in self.events(parts, port, block) {
            heard.send(Some(event?.event));
        }
        Ok(())
    }

    fn speak(
        &self,
        parts: &mut Parts<'_, Moving>,
        port: usize,
        block: Block,
        output: &Signal,
    ) -> Result<(), RenderError> {
        let _ = block;
        apart(&output.audio, &mut parts.outputs.port(port));
        let mut out = parts.events_out.port(port);
        for event in &output.events {
            let moving = Moving {
                occurrence: event.occurrence,
                payload: event.payload,
                is_of_song: false,
                by_hand: false,
            };
            out.push(event.at.get(), moving)
                .map_err(|error| self.lost(error))?;
        }
        Ok(())
    }

    fn lost(&self, error: PushError) -> RenderError {
        let node = self.owner;
        match error {
            PushError::Full | PushError::DelayFull => RenderError::EventsFull { node },
            _ => RenderError::EventsOutOfOrder { node },
        }
    }
}

impl leyline::Node for Node {
    type State = State;
    type Event = Moving;

    fn ports(&self) -> Ports<'_> {
        Ports::new(&self.inputs, &self.outputs)
    }

    fn event_ports(&self) -> EventPorts {
        let port_count = |ports: &[u16]| u16::try_from(ports.len()).unwrap_or(u16::MAX);
        let scheduled = u16::from(matches!(self.kind, Kind::Device | Kind::Begin));
        EventPorts::new(
            port_count(&self.inputs) + scheduled,
            port_count(&self.outputs),
        )
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn compatible_with(&self, _: &Self) -> bool {
        false
    }

    fn make_state(&self, _: &Env) -> State {
        let state = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        state.unwrap_or(State::Declared)
    }

    fn process(&self, state: &mut State, cx: &mut Process<'_, Moving>) {
        let start = cx.frame();
        if let Err(error) = self.run(state, start, &mut cx.parts()) {
            // Only the first error counts. What was written is not trusted.
            let _later = self.shared.stopped.set(error);
            for mut port in cx.parts().outputs.iter_mut() {
                port.fill(0.0);
            }
        }
    }
}
