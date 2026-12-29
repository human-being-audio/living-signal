//! A split decides where each key goes once, when it goes down.
//! The graph itself brings the branches back into time.

mod strikes;

use std::sync::Arc;
pub(crate) use strikes::Strikes;

use engine::{Event, Inputs, Now, Outputs, Payload, Processor};
use project::{Rack, parameter::SELECTOR, racks::CHAINS};

struct Range {
    keys: [u8; 2],
    velocity: [u16; 2],
    selector: [u8; 2],
    transpose: i8,
}

impl Range {
    fn selected(&self, at: f64) -> bool {
        let [low, high] = self.selector.map(f64::from);
        (low..=high).contains(&at)
    }

    fn accepts(&self, key: u8, velocity: u16, selector: f64) -> bool {
        let [bottom, top] = self.keys;
        let [low, high] = self.velocity;
        (bottom..=top).contains(&key) && (low..=high).contains(&velocity) && self.selected(selector)
    }

    fn key(&self, key: u8) -> Option<u8> {
        key.checked_add_signed(self.transpose).filter(|&k| k < 128)
    }
}

fn ranges(rack: &Rack) -> Box<[Range]> {
    rack.layers
        .iter()
        .map(|layer| Range {
            keys: layer.keys,
            velocity: layer.velocity,
            selector: layer.selector,
            transpose: layer.transpose,
        })
        .collect()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a selector has 128 whole positions"
)]
fn selected(position: f64) -> u8 {
    position as u8
}

pub(crate) struct Split {
    strikes: Arc<Strikes>,
    ranges: Box<[Range]>,
    position: f64,
    /// One bit for each possible chain.
    down: [u16; 128],
}

impl Split {
    pub(crate) fn new(rack: &Rack, strikes: Arc<Strikes>) -> Self {
        Self {
            strikes,
            ranges: ranges(rack),
            position: 0.0,
            down: [0; 128],
        }
    }

    fn release(&mut self, key: u8, event: Event, outputs: &mut Outputs<'_>) {
        let Some(down) = self.down.get_mut(usize::from(key)) else {
            return;
        };
        self.strikes.up(key);
        let previous = std::mem::take(down);
        if previous == 0 {
            return;
        }
        for (at, range) in self.ranges.iter().enumerate() {
            if previous & (1 << at) != 0
                && let Some(key) = range.key(key)
            {
                let payload = match event.payload {
                    Payload::NoteOff { velocity, .. } => Payload::NoteOff { key, velocity },
                    _ => Payload::off(key),
                };
                outputs.send(at, Event { payload, ..event });
            }
        }
    }
}

impl Processor for Split {
    fn sends_keys(&self) -> bool {
        true
    }

    fn fits(&self, inputs: usize, outputs: usize, _: u32) -> bool {
        inputs == 0 && outputs == self.ranges.len() && outputs <= CHAINS
    }

    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for event in inputs.scheduled() {
            match event.payload {
                Payload::Set { setting, value } if setting == SELECTOR.id => {
                    self.position = SELECTOR.limited(value);
                }
                Payload::NoteOff { key, .. } => self.release(key, event, outputs),
                Payload::NoteOn {
                    key,
                    velocity,
                    tuning,
                } if key < 128 => {
                    self.release(key, event, outputs);
                    let position =
                        self.strikes
                            .strike(key, event.occurrence, selected(self.position));
                    let down = &mut self.down[usize::from(key)];
                    for (at, range) in self.ranges.iter().enumerate() {
                        if range.accepts(key, velocity.get(), f64::from(position))
                            && let Some(key) = range.key(key)
                        {
                            *down |= 1 << at;
                            let payload = Payload::NoteOn {
                                key,
                                velocity,
                                tuning,
                            };
                            outputs.send(at, Event { payload, ..event });
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// Last strike owns a pitch. A chain that lost a collision
/// can never release the key of the chain that won.
pub(crate) struct Merge {
    owner: [Option<usize>; 128],
}

impl Merge {
    pub(crate) const fn new() -> Self {
        Self { owner: [None; 128] }
    }
}

impl Processor for Merge {
    fn sends_keys(&self) -> bool {
        true
    }

    fn fits(&self, inputs: usize, outputs: usize, _: u32) -> bool {
        (1..=CHAINS).contains(&inputs) && outputs == 1
    }

    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let mut chains: [_; CHAINS] =
            std::array::from_fn(|i| (i < inputs.count()).then(|| inputs.events(i).peekable()));
        loop {
            let first = chains[..inputs.count()]
                .iter_mut()
                .enumerate()
                .filter_map(|(index, events)| Some((events.as_mut()?.peek()?.at, index)))
                .min();
            let Some((_, chain)) = first else { break };
            let Some(event) = chains[chain].as_mut().and_then(Iterator::next) else {
                break;
            };
            match event.payload {
                Payload::NoteOn { key, .. } if key < 128 => {
                    let previous = self.owner[usize::from(key)].replace(chain);
                    if previous.is_some() {
                        outputs.send(
                            0,
                            Event {
                                payload: Payload::off(key),
                                ..event
                            },
                        );
                    }
                    outputs.send(0, event);
                }
                Payload::NoteOff { key, .. } if key < 128 => {
                    let owner = &mut self.owner[usize::from(key)];
                    if *owner == Some(chain) {
                        *owner = None;
                        outputs.send(0, event);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Every path keeps its state. Only the join knows which ones are audible.
pub(crate) struct Parallel {
    ranges: Box<[Range]>,
    position: f64,
    gains: [u32; CHAINS],
    first: bool,
}

impl Parallel {
    pub(crate) fn new(rack: &Rack) -> Self {
        Self {
            ranges: ranges(rack),
            position: 0.0,
            gains: [0; CHAINS],
            first: true,
        }
    }
}

impl Processor for Parallel {
    fn fits(&self, inputs: usize, outputs: usize, _: u32) -> bool {
        inputs == self.ranges.len() && inputs <= CHAINS && outputs == 1
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "gain in units from zero to the sample rate"
    )]
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let rate = now.tempo.sample_rate();
        let mut events = inputs.scheduled().peekable();
        let out = outputs.audio(0);
        for (frame, mix) in out.iter_mut().enumerate() {
            let mut turn = false;
            while let Some(due) = events.next_if(|e| e.at.get() as usize == frame) {
                if let Payload::Set { setting, value } = due.payload
                    && setting == SELECTOR.id
                {
                    self.position = SELECTOR.limited(value);
                    turn = true;
                }
            }
            for (input, range) in self.ranges.iter().enumerate() {
                let selected = range.selected(self.position);
                let gain = &mut self.gains[input];
                *gain = if self.first {
                    if selected { rate } else { 0 }
                } else if selected {
                    (*gain + 200).min(rate)
                } else {
                    gain.saturating_sub(200)
                };
                if *gain != 0 {
                    let [left, right] = inputs.audio(input)[frame];
                    let amount = *gain as f32 / rate as f32;
                    mix[0] += left * amount;
                    mix[1] += right * amount;
                }
            }
            // An input delay can put the first setting a long
            // way into the render. Aim immediately until it comes.
            self.first &= !turn;
        }
    }
}
