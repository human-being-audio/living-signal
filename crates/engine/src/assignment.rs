//! Resolve the turns of several knobs at a device's own time.
//! This runs outside a shared device so that each engine prepares
//! its own values, including during a handover.

use timing::Occurrence;

use crate::{Eagerness, Event, Inputs, Now, Outputs, Payload, Processor};

/// A calculation prepared for a single processor. Like a processor
/// it may neither allocate nor wait.
pub trait Assignment: Send {
    /// The greatest number of settings a turn can affect.
    fn width(&self) -> usize;
    /// Remember the held value.
    fn set(&mut self, setting: u32, value: f64);
    /// Give the settings to hear after all turns on one frame.
    fn resolve(&mut self, emit: &mut dyn FnMut(u32, f64));
}

struct Assigned<A> {
    device: Box<dyn Processor>,
    how: A,
    scratch: Vec<Event>,
}

/// Combine with [`crate::receive()`] by putting that outside this.
#[must_use]
pub fn assigned(device: Box<dyn Processor>, how: impl Assignment + 'static) -> Box<dyn Processor> {
    Box::new(Assigned {
        device,
        how,
        scratch: vec![],
    })
}

impl<A: Assignment> Processor for Assigned<A> {
    fn fits(&self, inputs: usize, outputs: usize, block: u32) -> bool {
        self.device.fits(inputs, outputs, block)
    }

    fn reserve_events(&mut self, count: usize) {
        let room = count.saturating_mul(self.how.width().max(1));
        self.scratch = Vec::with_capacity(room);
        self.device.reserve_events(room);
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let at = inputs.range();
        let events = inputs.scheduled;
        let start = events.partition_point(|e| (e.at.get() as usize) < at.start);
        let end = events.partition_point(|e| (e.at.get() as usize) < at.end);
        let scratch = &mut self.scratch;
        scratch.clear();
        let mut add = |event| {
            if scratch.len() < scratch.capacity() {
                scratch.push(event);
            } else {
                outputs.events_full = true;
            }
        };
        for group in events[start..end].chunk_by(|a, b| a.at == b.at) {
            let mut touched = false;
            for event in group {
                if let Payload::Set { setting, value } = event.payload {
                    self.how.set(setting, value);
                    touched = true;
                }
            }
            if touched {
                self.how.resolve(&mut |setting, value| {
                    add(Event {
                        payload: Payload::Set { setting, value },
                        ..group[0]
                    });
                });
            }
            for &event in group {
                if !matches!(event.payload, Payload::Set { .. }) {
                    add(event);
                }
            }
        }
        let inputs = Inputs {
            scheduled: scratch,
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
