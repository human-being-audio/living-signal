//! Give a device the notes of a chain in time with its own
//! scheduled settings. Put this outside any shared instrument,
//! so the handover sees the same keys as the instrument does.

use timing::Occurrence;

use crate::{Eagerness, Event, Inputs, Now, Outputs, Processor};

struct Receive {
    device: Box<dyn Processor>,
    merged: Vec<Event>,
}

/// The first input is for events, the rest reach the device as usual.
#[must_use]
pub fn receive(device: Box<dyn Processor>) -> Box<dyn Processor> {
    Box::new(Receive {
        device,
        merged: vec![],
    })
}

impl Processor for Receive {
    fn fits(&self, inputs: usize, outputs: usize, block: u32) -> bool {
        inputs > 0 && self.device.fits(inputs - 1, outputs, block)
    }

    fn reserve_events(&mut self, count: usize) {
        // Every setting and every incoming event might be due at once.
        let room = count.saturating_add(crate::halves::EVENTS * 2);
        self.merged = Vec::with_capacity(room);
        self.device.reserve_events(room);
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let Some((notes, heard)) = inputs.heard.split_first() else {
            outputs.events_full = true;
            return;
        };
        let settings = inputs.scheduled;
        if notes.events.len() + settings.len() > self.merged.capacity() {
            outputs.events_full = true;
            return;
        }
        // Both lists are relative to the whole callback. Let the
        // device itself take the part of them in the current piece.
        if inputs.from.get() == 0 {
            self.merged.clear();
            let mut turns = settings.iter().peekable();
            for &note in &notes.events {
                while let Some(&turn) = turns.next_if(|turn| turn.at <= note.at) {
                    self.merged.push(turn);
                }
                self.merged.push(note);
            }
            self.merged.extend(turns.copied());
        }
        let inputs = Inputs {
            heard,
            scheduled: &self.merged,
            ..*inputs
        };
        self.device.process(now, &inputs, outputs);
    }

    fn warm_up(&self) -> Option<u32> {
        self.device.warm_up()
    }

    fn remembers(&self) -> Option<u32> {
        self.device.remembers()
    }

    fn eagerness(&self) -> Eagerness {
        self.device.eagerness()
    }

    fn is_heavy(&self) -> bool {
        self.device.is_heavy()
    }

    fn knows(&self, first: Occurrence, frames: u32) -> u32 {
        self.device.knows(first, frames)
    }

    fn sends_keys(&self) -> bool {
        self.device.sends_keys()
    }
}
