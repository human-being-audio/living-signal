//! A throwaway adapter that runs our timing fixture on Leyline.
//!
//! Leyline gives a device its engine frame and its lead, which is what is left
//! between the device and the output. With the graph's total latency fixed,
//! `frame + lead - total` is the source occurrence the device is hearing. Our
//! own transport history turns that into a song position.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use leyline::{Env, EventPorts, Incoming, Node, Ports, Process};
use timing::{Occurrence, Quarters, Tempo, Transport, TransportHistory};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Payload {
    Note,
    Set(f32),
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub occurrence: i64,
    pub payload: Payload,
}

#[derive(Clone, Debug)]
pub enum Device {
    /// Sends an event for each occurrence, `own` frames late.
    Clip {
        at: Arc<[i64]>,
        own: u32,
        payload: Payload,
    },
    /// Plays one sample per note.
    Click(f32),
    /// Sums `inputs` and really holds each output back by its latency. It can
    /// only declare one, so it declares the shortest.
    Lag { inputs: usize, outputs: Vec<u32> },
    /// Signal and sidechain in; the gated signal and the bare gain out.
    Gate,
    /// Declares latency that the device before it already added.
    Shim(u32),
    /// Turns each note into a sample `audio` frames late and passes the note on
    /// `notes` frames late, declaring `declared` for both.
    TwoSpeeds {
        audio: u32,
        notes: u32,
        declared: u32,
    },
    /// Listens to audio and notes together.
    Listener,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Sample(f32),
    Event(i64, Payload),
}

/// Something that reached an input. Event inputs count from 10.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub node: u128,
    pub input: usize,
    pub frame: i64,
    pub what: What,
    /// The occurrence the device believes it is hearing.
    pub occurrence: i64,
    pub phase: Option<Quarters>,
    pub late: bool,
}

/// What the host shares with every device.
#[derive(Clone)]
pub struct Host {
    pub log: Arc<Mutex<Vec<Heard>>>,
    pub history: Arc<Mutex<TransportHistory>>,
    pub tempo: Tempo,
    pub total: u32,
}

pub struct Watched {
    pub id: u128,
    pub device: Device,
    pub host: Host,
}

#[derive(Default)]
pub struct State {
    held: Vec<VecDeque<f32>>,
    notes: VecDeque<(u64, Event)>,
    gain: f32,
}

const MONO: [u16; 32] = [1; 32];

impl Node for Watched {
    type State = State;
    type Event = Event;

    fn ports(&self) -> Ports<'_> {
        let (inputs, outputs) = match self.device {
            Device::Clip { .. } => (0, 0),
            Device::Click(_) | Device::TwoSpeeds { .. } => (0, 1),
            Device::Lag {
                inputs,
                ref outputs,
            } => (inputs, outputs.len()),
            Device::Gate => (2, 2),
            Device::Shim(_) | Device::Listener => (1, 1),
        };
        Ports::new(&MONO[..inputs], &MONO[..outputs])
    }

    fn event_ports(&self) -> EventPorts {
        match self.device {
            Device::Clip { .. } => EventPorts::new(0, 1),
            Device::Click(_) | Device::Listener => EventPorts::new(1, 0),
            Device::Gate => EventPorts::new(2, 0),
            Device::TwoSpeeds { .. } => EventPorts::new(1, 1),
            Device::Lag { .. } | Device::Shim(_) => EventPorts::NONE,
        }
    }

    fn latency(&self) -> u32 {
        match self.device {
            Device::Clip { own, .. } => own,
            Device::Lag { ref outputs, .. } => outputs.iter().copied().min().unwrap_or(0),
            Device::Shim(latency) => latency,
            Device::TwoSpeeds { declared, .. } => declared,
            Device::Click(_) | Device::Gate | Device::Listener => 0,
        }
    }

    fn compatible_with(&self, older: &Self) -> bool {
        std::mem::discriminant(&self.device) == std::mem::discriminant(&older.device)
            && self.latency() == older.latency()
    }

    fn make_state(&self, _: &Env) -> State {
        let held = match &self.device {
            Device::Lag { outputs, .. } => outputs.clone(),
            Device::TwoSpeeds { audio, .. } => vec![*audio],
            _ => vec![],
        };
        let held = held
            .into_iter()
            .map(|frames| vec![0.0; frames as usize].into())
            .collect();
        State {
            held,
            ..State::default()
        }
    }

    fn process(&self, state: &mut State, cx: &mut Process<'_, Event>) {
        let (start, frames) = (cx.frame(), cx.frames());
        let behind = i64::from(self.host.total) - i64::try_from(cx.lead()).unwrap();
        let first = i64::try_from(start).unwrap() - behind;
        let mut parts = cx.parts();
        self.listen(first, i64::try_from(start).unwrap(), &parts);

        let notes = |port: usize| {
            parts
                .events_in
                .port(port)
                .iter()
                .filter_map(|item| match item.kind {
                    Incoming::Event(event) => Some((item.frame as usize, event)),
                    Incoming::Reset(_) => None,
                })
        };
        match &self.device {
            Device::Clip { at, own, payload } => {
                let mut out = parts.events_out.port(0);
                for &occurrence in at.iter() {
                    let offset = occurrence + i64::from(*own) - i64::try_from(start).unwrap();
                    if (0..i64::try_from(frames).unwrap()).contains(&offset) {
                        let event = Event {
                            occurrence,
                            payload: *payload,
                        };
                        out.push(u32::try_from(offset).unwrap(), event).unwrap();
                    }
                }
            }
            Device::Click(level) => {
                let mut out = parts.outputs.port(0);
                let out = out.channel(0);
                out.fill(0.0);
                notes(0).for_each(|(at, _)| out[at] += level);
            }
            Device::Lag { inputs, .. } => {
                for at in 0..frames {
                    let heard = (0..*inputs).map(|i| parts.inputs.port(i).channel(0)[at]);
                    let sum: f32 = heard.sum();
                    for (output, held) in state.held.iter_mut().enumerate() {
                        held.push_back(sum);
                        let mut out = parts.outputs.port(output);
                        out.channel(0)[at] = held.pop_front().unwrap();
                    }
                }
            }
            Device::Gate => {
                for at in 0..frames {
                    for (_, event) in (0..2).flat_map(&notes).filter(|&(when, _)| when == at) {
                        if let Payload::Set(gain) = event.payload {
                            state.gain = gain;
                        }
                    }
                    let heard = parts.inputs.port(0).channel(0)[at];
                    parts.outputs.port(0).channel(0)[at] = heard * state.gain;
                    parts.outputs.port(1).channel(0)[at] = state.gain;
                }
            }
            Device::Shim(_) | Device::Listener => {
                let heard = parts.inputs.port(0);
                parts
                    .outputs
                    .port(0)
                    .channel(0)
                    .copy_from_slice(heard.channel(0));
            }
            Device::TwoSpeeds { notes: late, .. } => {
                let arrived: Vec<_> = notes(0).collect();
                let mut out = parts.outputs.port(0);
                for (at, sample) in out.channel(0).iter_mut().enumerate() {
                    let struck = arrived.iter().filter(|&&(when, _)| when == at).count();
                    state.held[0].push_back(struck as f32);
                    *sample = state.held[0].pop_front().unwrap();
                }
                for (at, event) in arrived {
                    state
                        .notes
                        .push_back((start + at as u64 + u64::from(*late), event));
                }
                while let Some(&(due, event)) = state.notes.front() {
                    if due >= start + frames as u64 {
                        break;
                    }
                    let at = u32::try_from(due - start).unwrap();
                    parts.events_out.port(0).push(at, event).unwrap();
                    state.notes.pop_front();
                }
            }
        }
    }
}

impl Watched {
    fn listen(&self, first: i64, start: i64, parts: &leyline::Parts<'_, Event>) {
        let mut log = self.host.log.lock().unwrap();
        let history = self.host.history.lock().unwrap();
        let mut hear = |input, at: usize, what, late| {
            let at = i64::try_from(at).unwrap();
            let phase = match history.at(Occurrence::new(first + at)) {
                Ok(Transport::Rolling(moment)) => Some(moment.position.phase()),
                _ => None,
            };
            log.push(Heard {
                node: self.id,
                input,
                frame: start + at,
                what,
                occurrence: first + at,
                phase,
                late,
            });
        };
        for (input, port) in parts.inputs.iter().enumerate() {
            for (at, &sample) in port.channel(0).iter().enumerate() {
                if sample != 0.0 {
                    hear(input, at, What::Sample(sample), false);
                }
            }
        }
        for port in 0..parts.events_in.len() {
            for item in parts.events_in.port(port) {
                if let Incoming::Event(event) = item.kind {
                    let what = What::Event(event.occurrence, event.payload);
                    hear(10 + port, item.frame as usize, what, item.late);
                }
            }
        }
    }
}
