use std::collections::VecDeque;

use timing::{Block, Latency, Occurrence, OutOfRange, RenderFrame};

use crate::{
    engine::Buffers,
    processor::{Event, Frame, Payload, SILENCE},
    stop::Sent,
};

/// What went wrong with a signal's events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    Full,
    OutOfOrder,
}

/// One block of sound and events. It never grows.
#[derive(Debug)]
pub(crate) struct Signal {
    pub(crate) audio: Box<[Frame]>,
    pub(crate) events: Vec<Event>,
    room: usize,
    pub(crate) fault: Option<Fault>,
}

impl Signal {
    pub(crate) fn new(frames: u32, room: usize) -> Self {
        let audio = vec![SILENCE; frames as usize].into();
        Self {
            audio,
            events: Vec::with_capacity(room),
            room,
            fault: None,
        }
    }

    pub(crate) fn clear(&mut self, block: Block) {
        self.audio[..block.len() as usize].fill(SILENCE);
        self.events.clear();
    }

    pub(crate) const fn room(&self) -> usize {
        self.room
    }

    /// Take the next event. `None` stands for one outside the block.
    pub(crate) fn send(&mut self, event: Option<Event>) {
        let last = self.events.last().map(|last| last.at);
        match event.filter(|event| last.is_none_or(|last| last <= event.at)) {
            None => self.fault = self.fault.or(Some(Fault::OutOfOrder)),
            Some(_) if self.events.len() == self.room => {
                self.fault = self.fault.or(Some(Fault::Full));
            }
            Some(event) => self.events.push(event),
        }
    }
}

/// A connection that holds sound and events back until they are in time.
#[derive(Debug)]
pub(crate) struct Wire {
    wait: Latency,
    ring: Box<[Frame]>,
    head: usize,
    waiting: VecDeque<(RenderFrame, Event)>,
    room: usize,
}

impl Wire {
    pub(crate) fn new(wait: Latency, room: usize) -> Self {
        Self {
            wait,
            ring: vec![SILENCE; wait.get() as usize + 1].into(),
            head: 0,
            waiting: VecDeque::with_capacity(room),
            room,
        }
    }

    /// Take in what was sent, and pass on what is due.
    pub(crate) fn carry(
        &mut self,
        block: Block,
        sent: &Signal,
        heard: &mut Signal,
    ) -> Result<(), OutOfRange> {
        heard.clear(block);
        let len = block.len() as usize;
        for (heard, &sample) in heard.audio[..len].iter_mut().zip(&sent.audio[..len]) {
            self.ring[self.head] = sample;
            self.head = (self.head + 1) % self.ring.len();
            *heard = self.ring[self.head];
        }
        while let Some(&(due, event)) = self.waiting.front() {
            let Some(at) = block.offset_of(due) else {
                break;
            };
            heard.send(Some(Event { at, ..event }));
            self.waiting.pop_front();
        }
        for &event in &sent.events {
            let due = block.frame_at(event.at)?.later_by(self.wait)?;
            if let Some(at) = block.offset_of(due) {
                heard.send(Some(Event { at, ..event }));
            } else if self.waiting.len() == self.room {
                heard.fault = Some(Fault::Full);
            } else {
                self.waiting.push_back((due, event));
            }
        }
        Ok(())
    }
}

/// Events scheduled from outside for one node, waiting to come due.
#[derive(Debug)]
pub(crate) struct Feed {
    waiting: VecDeque<(RenderFrame, Occurrence, Payload, bool)>,
    buffers: Buffers,
}

impl Feed {
    pub(crate) fn new(buffers: Buffers) -> Self {
        Self {
            waiting: VecDeque::with_capacity(buffers.events),
            buffers,
        }
    }

    pub(crate) fn push(
        &mut self,
        due: RenderFrame,
        occurrence: Occurrence,
        payload: Payload,
        is_of_song: bool,
    ) -> Result<(), Fault> {
        if self.waiting.back().is_some_and(|&(last, ..)| due < last) {
            return Err(Fault::OutOfOrder);
        }
        let waiting = (self.waiting.len(), |at: usize| self.waiting[at].0);
        if self.buffers.are_full(waiting, due) {
            return Err(Fault::Full);
        }
        self.waiting
            .push_back((due, occurrence, payload, is_of_song));
        Ok(())
    }

    /// What is due in a block.
    pub(crate) fn carry(&mut self, block: Block) -> impl Iterator<Item = Sent> {
        std::iter::from_fn(move || {
            let &(due, occurrence, payload, is_of_song) = self.waiting.front()?;
            let at = block.offset_of(due)?;
            self.waiting.pop_front();
            let event = Event {
                occurrence,
                at,
                payload,
            };
            Some(Sent {
                event,
                is_of_song,
                by_hand: false,
            })
        })
    }
}
