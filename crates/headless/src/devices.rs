//! A few small instruments and effects. Each works one frame at a time, so the
//! way blocks fall can never be heard. Those that go by the beat are in `synced`.

use std::{
    collections::VecDeque,
    f32::consts::TAU,
    sync::{Arc, PoisonError},
};

use engine::{Event, Frame, Inputs, Now, Outputs, Payload, Processor};
use project::{
    Parameter,
    parameter::{CLIP, CUTOFF, DECAY, PITCH, SPREAD, STRENGTH, SWEEP},
};
use touch::Velocity;

use crate::{
    Levels, Tape,
    trace::{Along, Pen, ends},
};

/// Our largest instrument has three controls. All names are resolved
/// before an event can reach a processor.
#[derive(Clone, Copy, Default)]
pub(crate) struct Knobs([Option<f32>; 3]);

impl Knobs {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "device settings fit the sample range"
    )]
    pub(crate) fn turn(&mut self, payload: Payload, knobs: &[Parameter]) {
        if let Payload::Set { setting, value } = payload
            && let Some(knob) = knobs.get(setting as usize)
            && let Some(place) = self.0.get_mut(setting as usize)
        {
            *place = Some(knob.limited(value) as f32);
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "device defaults fit the sample range"
    )]
    pub(crate) fn get(self, knob: Parameter) -> f32 {
        self.0[knob.id as usize].unwrap_or(knob.usual as f32)
    }

    /// Effects with a single knob can follow it directly.
    pub(crate) fn at(
        &mut self,
        knob: Parameter,
        at: u32,
        events: &mut std::iter::Peekable<impl Iterator<Item = Event>>,
    ) -> f32 {
        while let Some(due) = events.next_if(|due| due.at.get() == at) {
            self.turn(due.payload, &[knob]);
        }
        self.get(knob)
    }
}

/// Runs `frame` for every frame, after `event` for whatever happens on it.
pub(crate) fn play<T>(
    device: &mut T,
    now: &Now,
    inputs: &Inputs<'_>,
    mut event: impl FnMut(&mut T, Payload),
    mut frame: impl FnMut(&mut T, usize),
) {
    let mut events = inputs.scheduled().peekable();
    for at in 0..now.block.len() {
        while let Some(due) = events.next_if(|due| due.at.get() == at) {
            event(device, due.payload);
        }
        frame(device, at as usize);
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a sound only needs its pitch roughly right"
)]
fn seconds(frames: u32, now: &Now) -> f32 {
    frames as f32 / now.tempo.sample_rate() as f32
}

/// How hard a key is played next to one that is played as usual, for which this is
/// exactly 1. The square of it is how loud that is.
pub(crate) fn force(velocity: Velocity) -> f32 {
    f32::from(velocity.get()) / f32::from(Velocity::USUAL.get())
}

/// A sine that drops in pitch, from higher up if it is struck harder.
#[derive(Default)]
pub(crate) struct Kick {
    next: Knobs,
    ringing: Knobs,
    since: Option<u32>,
    force: f32,
}

impl Processor for Kick {
    fn is_heavy(&self) -> bool {
        true
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let out = outputs.audio(0);
        let hit = |kick: &mut Self, payload| {
            if let Payload::NoteOn { velocity, .. } = payload {
                kick.since = Some(0);
                kick.force = force(velocity);
                kick.ringing = kick.next;
            } else {
                kick.next.turn(payload, &[PITCH, SWEEP, DECAY]);
            }
        };
        play(self, now, inputs, hit, |kick, at| {
            let Some(since) = &mut kick.since else { return };
            let t = seconds(*since, now);
            let pitch = kick.ringing.get(PITCH);
            let sweep = kick.ringing.get(SWEEP);
            let decay = kick.ringing.get(DECAY) / 1_000.0;
            let turns = pitch * t + sweep * kick.force * (1.0 - libm::expf(-t / 0.035));
            let loud = 0.7 * (kick.force * kick.force);
            out[at] = [libm::cosf(TAU * turns) * libm::expf(-t / decay) * loud; 2];
            *since += 1;
            if t > (decay / 0.13).max(1.0) {
                kick.since = None;
            }
        });
    }
}

/// Two detuned saws through a gentle filter, one note at a time. The filter opens
/// a little further if a note is played harder.
#[derive(Default)]
pub(crate) struct Bass {
    knobs: Knobs,
    key: Option<u8>,
    force: f32,
    pitch: f32,
    level: f32,
    phases: [f32; 2],
    filter: [f32; 2],
}

impl Processor for Bass {
    fn is_heavy(&self) -> bool {
        true
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let out = outputs.audio(0);
        let step = seconds(1, now);
        let note = |bass: &mut Self, payload| match payload {
            Payload::NoteOn {
                key,
                velocity,
                tuning,
            } => {
                bass.key = Some(key);
                bass.force = force(velocity);
                #[expect(clippy::cast_possible_truncation, reason = "a pitch")]
                let off = tuning.semitones() as f32;
                bass.pitch = 440.0 * libm::exp2f((f32::from(key) - 69.0 + off) / 12.0);
            }
            Payload::NoteOff { key, .. } if bass.key == Some(key) => bass.key = None,
            _ => bass.knobs.turn(payload, &[CUTOFF, SPREAD]),
        };
        play(self, now, inputs, note, |bass, at| {
            let loud = bass.force * bass.force;
            let target = if bass.key.is_some() { loud } else { 0.0 };
            bass.level += (target - bass.level).clamp(-step / 0.004, step / 0.004);
            let mut sample = 0.0;
            let spread = bass.knobs.get(SPREAD) / 100.0;
            for (phase, detune) in bass.phases.iter_mut().zip([1.0 - spread, 1.0 + spread]) {
                *phase = (*phase + bass.pitch * detune * step).fract();
                sample += (*phase - 0.5) * bass.level * 1.8;
            }
            let open = bass.knobs.get(CUTOFF) * (0.25 + 0.75 * bass.force);
            for stage in &mut bass.filter {
                *stage += (sample - *stage) * (TAU * open * step).min(1.0);
                sample = *stage;
            }
            out[at] = [sample; 2];
        });
    }
}

/// Holds sound back, like an effect that has to look ahead.
pub(crate) struct Lookahead(VecDeque<Frame>);

impl Lookahead {
    pub(crate) fn new(frames: u32) -> Self {
        Self(vec![[0.0; 2]; frames as usize].into())
    }

    fn pass(&mut self, frame: Frame) -> Frame {
        // Out before in, so that it never has to grow.
        let Some(out) = self.0.pop_front() else {
            return frame;
        };
        self.0.push_back(frame);
        out
    }
}

impl Processor for Lookahead {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for (out, &frame) in outputs.audio(0).iter_mut().zip(inputs.audio(0)) {
            *out = self.pass(frame);
        }
    }

    fn remembers(&self) -> Option<u32> {
        u32::try_from(self.0.len()).ok()
    }
}

/// Turns its first input down while its second is loud.
#[derive(Default)]
pub(crate) struct Ducker {
    level: f32,
    knobs: Knobs,
}

impl Processor for Ducker {
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let heard = inputs.audio(0).iter().zip(inputs.audio(1));
        let mut events = inputs.scheduled().peekable();
        let frames = outputs.audio(0).iter_mut().zip(heard);
        for (at, (out, (&frame, &key))) in (0..now.block.len()).zip(frames) {
            let strength = self.knobs.at(STRENGTH, at, &mut events);
            let loud = key[0].abs().max(key[1].abs());
            self.level = loud.max(self.level * 0.999_6);
            *out = frame.map(|side| side / (1.0 + strength * self.level));
        }
    }
}

/// Adds up everything it hears, and changes nothing if that is one thing.
pub(crate) struct Sum;

impl Processor for Sum {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let out = outputs.audio(0);
        if inputs.count() > 0 {
            out.copy_from_slice(inputs.audio(0));
        }
        for input in 1..inputs.count() {
            for (out, [left, right]) in out.iter_mut().zip(inputs.audio(input)) {
                *out = [out[0] + left, out[1] + right];
            }
        }
    }
}

/// Rounds off the peaks and looks a little ahead.
pub(crate) struct Clipper {
    past: Lookahead,
    knobs: Knobs,
}

impl Clipper {
    pub(crate) fn new(frames: u32) -> Self {
        Self {
            past: Lookahead::new(frames),
            knobs: Knobs::default(),
        }
    }
}

impl Processor for Clipper {
    fn is_heavy(&self) -> bool {
        true
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let mut events = inputs.scheduled().peekable();
        let frames = inputs.audio(0).iter().zip(outputs.audio(0));
        for (at, (sound, out)) in (0..now.block.len()).zip(frames) {
            let drive = self.knobs.at(CLIP, at, &mut events);
            *out = self.past.pass(sound.map(|v| libm::tanhf(v * drive)));
        }
    }
}

/// The end of the chain when it plays live. The engine passes on the first thing
/// that it hears, which is the whole mix. It says how loud that is, and each track
/// after it, and draws both.
pub(crate) struct Meters {
    levels: Arc<Levels>,
    pens: Vec<Pen>,
}

impl Meters {
    /// `count` is how many it hears.
    pub(crate) fn new(levels: Arc<Levels>, count: usize) -> Self {
        let pens = vec![Pen::default(); count];
        Self { levels, pens }
    }
}

impl Processor for Meters {
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, _: &mut Outputs<'_>) {
        let count = inputs.count();
        let along = Along::of(now);
        for input in 0..count {
            let loudest = ends(inputs.audio(input)).map(|[low, high]| high.max(-low));
            // The mix is counted after the tracks.
            let number = input.checked_sub(1).unwrap_or(count - 1);
            self.levels.tell(number, loudest);
            for ear in &self.levels.ears {
                ear.hear(number, inputs.audio(input));
            }
            let pen = self.pens.get_mut(number);
            if let (Some(along), Some(pen)) = (along, pen)
                && let Some(trace) = self.levels.trace(number)
            {
                trace.draw(pen, along, inputs.audio(input));
            }
        }
    }
}

/// The end of the chain. It keeps what it hears first.
pub(crate) struct Speakers {
    pub(crate) tape: Tape,
    /// Only the main output has listeners. Export stems just keep the samples.
    pub(crate) meters: Option<Meters>,
}

impl Processor for Speakers {
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        if let Some(meters) = &mut self.meters {
            meters.process(now, inputs, outputs);
        }
        let mut tape = self.tape.lock().unwrap_or_else(PoisonError::into_inner);
        tape.extend(inputs.audio(0));
    }
}

/// An instrument that isn't there.
pub(crate) struct Air;

impl Processor for Air {
    fn process(&mut self, _: &Now, _: &Inputs<'_>, _: &mut Outputs<'_>) {}
}
