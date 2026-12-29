//! Devices that go by the song's beats, wherever the sound is that they hear.

use engine::{Frame, Inputs, Now, Outputs, Processor};
use project::parameter::{DEPTH, FEEDBACK};
use timing::{ProjectFrame, Quarters, Transport};

use crate::devices::Knobs;

/// Opens at the start of every sixteenth note of the sound it is hearing. While
/// the song is stopped there are none, and it stays open for whoever plays.
#[derive(Default)]
pub(crate) struct Gate {
    knobs: Knobs,
    level: f32,
    /// Something was heard since the song stopped, or before it started.
    is_played: bool,
}

impl Gate {
    /// How many frames after one its sixteenth closes, and the next begins. If the
    /// tempo changes before that, it is asked again then.
    fn edges(now: &Now, at: u32) -> Option<[i64; 2]> {
        let beat = now.position_at(now.block.offset(at)?)?;
        let sixteenth = Quarters::new(1, 4)?;
        let begins = sixteenth.times(beat.whole_steps(sixteenth).ok()?).ok()?;
        let until = |after: Quarters| {
            let frame = now.tempo.frame_at(begins.plus(after).ok()?).ok()?;
            frame.get().checked_sub(at.into())
        };
        Some([until(Quarters::new(3, 20)?)?, until(sixteenth)?])
    }
}

impl Processor for Gate {
    fn is_heavy(&self) -> bool {
        true
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let mut left = Self::edges(now, 0);
        let is_stopped = now.transport == Transport::Stopped;
        self.is_played &= is_stopped;
        let mut events = inputs.scheduled().peekable();
        let frames = (0..now.block.len()).zip(inputs.audio(0));
        for ((at, &frame), out) in frames.zip(outputs.audio(0)) {
            self.is_played |= is_stopped && frame.iter().any(|&side| side != 0.0);
            if left.is_some_and(|[_, next]| next <= 0) {
                left = Self::edges(now, at);
            }
            let open = self.is_played || left.is_some_and(|[closes, _]| closes > 0);
            let target = if open { 1.0 } else { 0.0 };
            self.level += (target - self.level) * 0.02;
            let depth = self.knobs.at(DEPTH, at, &mut events) / 100.0;
            let gain = self.level + (1.0 - self.level) * (1.0 - depth);
            *out = frame.map(|side| side * gain);
            left = left.map(|edges| edges.map(|frames| frames - 1));
        }
    }
}

/// Frames over which one length of an echo gives way to another.
const FADE: u16 = 256;

/// Repeats what it hears, a little quieter each time, after so many beats at the
/// tempo of what it hears. When that changes, one length fades into the next, so
/// that no echo changes its pitch. While the tempo keeps changing, one fade follows
/// the other.
pub(crate) struct Echo {
    knobs: Knobs,
    /// `None` if it always lasts as long as it can.
    beats: Option<Quarters>,
    /// What it said lately. It has room for the longest that it will ever be.
    past: Box<[Frame]>,
    at: usize,
    /// How many frames it lasts. `None` until it has heard anything.
    length: Option<usize>,
    /// What it will be, and for how many frames more the old one is heard.
    next: usize,
    left: u16,
}

impl Echo {
    /// `room` is how many frames it lasts at most.
    pub(crate) fn new(beats: Quarters, room: u32) -> Self {
        Self {
            beats: Some(beats),
            ..Self::lasting(room)
        }
    }

    /// One that has nothing to do with the tempo.
    pub(crate) fn lasting(room: u32) -> Self {
        Self {
            knobs: Knobs::default(),
            beats: None,
            past: vec![[0.0; 2]; room.max(1) as usize].into(),
            at: 0,
            length: None,
            next: 0,
            left: 0,
        }
    }

    /// How many frames it should last by a frame of the block.
    fn wanted(&self, now: &Now, at: u32) -> usize {
        let room = self.past.len();
        let Some(beats) = self.beats else { return room };
        let frame = ProjectFrame::new(at.into());
        let frames = now.tempo.frames_for(beats, frame).ok();
        let frames = frames.and_then(|frames| usize::try_from(frames).ok());
        frames.unwrap_or(1).clamp(1, room)
    }

    fn ago(&self, frames: usize) -> Frame {
        let at = self.at + self.past.len() - frames;
        self.past[if at < self.past.len() {
            at
        } else {
            at - self.past.len()
        }]
    }

    /// What comes back on this frame.
    fn back(&mut self, length: usize) -> Frame {
        let old = self.ago(length);
        if self.left == 0 {
            return old;
        }
        let new = self.ago(self.next);
        self.left -= 1;
        if self.left == 0 {
            self.length = Some(self.next);
        }
        let share = f32::from(self.left) / f32::from(FADE);
        let mix = |side: usize| new[side] + (old[side] - new[side]) * share;
        [mix(0), mix(1)]
    }
}

impl Processor for Echo {
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        // At a steady tempo there is nothing new to find out after the first frame.
        let is_steady = now.tempo.is_steady();
        let mut is_known = false;
        let mut events = inputs.scheduled().peekable();
        let frames = (0..now.block.len()).zip(inputs.audio(0));
        for ((at, &[left, right]), out) in frames.zip(outputs.audio(0)) {
            if self.left == 0 && !is_known {
                let wanted = self.wanted(now, at);
                if self.length.is_some_and(|length| length != wanted) {
                    (self.next, self.left) = (wanted, FADE);
                } else {
                    self.length = Some(wanted);
                    is_known = is_steady;
                }
            }
            let past = self.back(self.length.unwrap_or(1));
            let feedback = self.knobs.at(FEEDBACK, at, &mut events) / 100.0;
            *out = [left + past[0] * feedback, right + past[1] * feedback];
            self.past[self.at] = *out;
            self.at = (self.at + 1) % self.past.len();
        }
    }

    /// It is silent for this long between two repeats.
    fn remembers(&self) -> Option<u32> {
        u32::try_from(self.past.len()).ok()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use engine::{Buffers, Engine, Live, Renderer, Start, compile};
    use timing::{
        AcceptedPlan, Curve, Graph, Loop, Nudge, Occurrence, Pulse, RenderFrame, Tempo, TempoMap,
        TempoPoint,
    };

    use super::*;
    use crate::{part::LIMITS, rig::add};

    const RATE: u32 = 48_000;

    fn q(top: i64, bottom: u32) -> Quarters {
        Quarters::new(top, bottom).unwrap()
    }

    fn song(points: &[(Quarters, i64, Curve)]) -> TempoMap {
        let point = |&(at, speed, curve): &_| TempoPoint {
            at,
            speed: q(speed, 1),
            curve,
        };
        TempoMap::new(RATE, points.iter().map(point).collect()).unwrap()
    }

    /// Plays what it is given, and then nothing.
    struct Source(Arc<[Frame]>, usize);

    impl Processor for Source {
        fn process(&mut self, _: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
            for out in outputs.audio(0) {
                *out = self.0.get(self.1).copied().unwrap_or_default();
                self.1 += 1;
            }
        }
    }

    struct Ear(Arc<Mutex<Vec<Frame>>>);

    impl Processor for Ear {
        fn process(&mut self, _: &Now, inputs: &Inputs<'_>, _: &mut Outputs<'_>) {
            self.0.lock().unwrap().extend(inputs.audio(0));
        }
    }

    /// What comes out of a device, and always the same on both engines and in any
    /// blocks.
    fn through<D: Processor + 'static>(
        device: impl Fn() -> D,
        sound: &[Frame],
        tempo: &TempoMap,
        looping: Option<Loop>,
    ) -> Vec<Frame> {
        let sound: Arc<[Frame]> = sound.into();
        let start = Start {
            first: RenderFrame::new(0),
            pre_roll: 0,
            from: Quarters::ZERO,
            looping,
            pulse: Pulse::from(tempo),
        };
        let buffers = Buffers {
            block: 1_024,
            events: 4,
            passes: 64,
        };
        let play = |is_live: bool, sizes: &[u32]| {
            let (mut graph, mut devices) = (Graph::default(), vec![]);
            let heard = Arc::<Mutex<Vec<Frame>>>::default();
            let still = Nudge::default();
            let mut put = |hears: &[u32], latency, device: Box<dyn Processor>| {
                add(&mut graph, &mut devices, still, hears, (latency, device))
            };
            let source = put(&[], Some(0), Box::new(Source(Arc::clone(&sound), 0)));
            let device = put(&[source], Some(0), Box::new(device()));
            put(&[device], None, Box::new(Ear(Arc::clone(&heard))));
            let plan = compile(&graph).unwrap();
            let plan = AcceptedPlan::check(graph, plan, LIMITS).unwrap();
            let mut engine: Box<dyn Engine> = if is_live {
                Box::new(Live::new(plan, devices, &start, buffers).unwrap())
            } else {
                Box::new(Renderer::new(plan, devices, &start, buffers).unwrap())
            };
            for &size in sizes.iter().cycle() {
                engine.render(size).unwrap();
                if heard.lock().unwrap().len() >= sound.len() {
                    break;
                }
            }
            let mut heard = heard.lock().unwrap().clone();
            heard.truncate(sound.len());
            heard
        };
        let bits = |heard: &[Frame]| -> Vec<_> {
            heard.iter().map(|frame| frame.map(f32::to_bits)).collect()
        };
        let first = play(false, &[1_024]);
        for (is_live, sizes) in [
            (true, &[256][..]),
            (false, &[1, 1_000, 77]),
            (true, &[333, 1_024, 5]),
        ] {
            assert_eq!(bits(&play(is_live, sizes)), bits(&first), "{sizes:?}");
        }
        first
    }

    /// Something that is never the same twice, and both sides differ.
    fn noise(frames: usize) -> Vec<Frame> {
        let mut state = 0x2545_F491_u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            f32::from(u16::try_from(state >> 16).unwrap()) / 65_536.0 - 0.5
        };
        (0..frames).map(|_| [next(), next()]).collect()
    }

    /// An echo by what it is: what came out so many frames ago, a little quieter. It
    /// remembers everything, and works out every length for itself.
    fn echoed(sound: &[Frame], beats: Quarters, tempo: &TempoMap) -> (Vec<Frame>, Vec<usize>) {
        let length = |frame: usize| {
            let frame = ProjectFrame::new(i64::try_from(frame).unwrap());
            let alone = Tempo::at_speed(RATE, tempo.speed_at(frame)).unwrap();
            usize::try_from(alone.frame_at(beats).unwrap().get()).unwrap()
        };
        let (mut out, mut lengths) = (Vec::<Frame>::new(), vec![length(0)]);
        // The frame on which the last fade began.
        let mut began = None;
        for (now, frame) in sound.iter().enumerate() {
            let last = lengths[lengths.len() - 1];
            if began.is_none_or(|began| now >= began + 256) {
                let wanted = length(now);
                if wanted != last {
                    lengths.push(wanted);
                    began = Some(now);
                }
            }
            let ago = |frames: usize| now.checked_sub(frames).map_or([0.0; 2], |then| out[then]);
            let new = ago(lengths[lengths.len() - 1]);
            let into = began.map_or(256, |began| now - began + 1).min(256);
            let past = if into < 256 {
                let old = ago(lengths[lengths.len() - 2]);
                let share = f32::from(u16::try_from(256 - into).unwrap()) / 256.0;
                [0, 1].map(|side| new[side] + (old[side] - new[side]) * share)
            } else {
                new
            };
            out.push([0, 1].map(|side| frame[side] + past[side] * 0.45));
        }
        (out, lengths)
    }

    fn echo(beats: Quarters, tempo: &TempoMap) -> Echo {
        let slowest = Tempo::at_speed(RATE, tempo.slowest()).unwrap();
        let room = slowest.frame_at(beats).unwrap().get();
        Echo::new(beats, u32::try_from(room).unwrap())
    }

    #[test]
    fn an_echo_follows_the_tempo_from_one_length_to_the_next() {
        let sixteenth = q(1, 4);
        let sudden = song(&[
            (q(0, 1), 240, Curve::Hold),
            (q(2, 1), 150, Curve::Hold),
            (q(4, 1), 400, Curve::Hold),
        ]);
        let sound = noise(80_000);
        let (expected, lengths) = echoed(&sound, sixteenth, &sudden);
        assert_eq!(lengths, [3_000, 4_800, 1_800]);
        let heard = through(|| echo(sixteenth, &sudden), &sound, &sudden, None);
        assert_eq!(heard, expected);

        // It never catches up with a ramp, and is there as soon as that is over.
        let slower = song(&[(q(0, 1), 240, Curve::Ramp), (q(4, 1), 120, Curve::Hold)]);
        let (expected, lengths) = echoed(&sound, sixteenth, &slower);
        assert!(lengths.len() > 200, "{} of them", lengths.len());
        assert_eq!((lengths[0], lengths[lengths.len() - 1]), (3_000, 6_000));
        let heard = through(|| echo(sixteenth, &slower), &sound, &slower, None);
        assert_eq!(heard, expected);
    }

    /// What it has always been, to the last bit.
    #[test]
    fn an_echo_at_one_tempo_is_as_simple_as_it_was() {
        let steady = song(&[(q(0, 1), 174, Curve::Hold)]);
        let sound = noise(30_000);
        let heard = through(|| echo(q(1, 3), &steady), &sound, &steady, None);
        let mut expected: Vec<Frame> = vec![];
        for (now, frame) in sound.iter().enumerate() {
            // A third of 16,551.7 frames.
            let past = now
                .checked_sub(5_518)
                .map_or([0.0; 2], |then| expected[then]);
            expected.push([0, 1].map(|side| frame[side] + past[side] * 0.45));
        }
        assert_eq!(heard, expected);
        assert_eq!(echo(q(1, 3), &steady).remembers(), Some(5_518));
    }

    /// On every frame by itself: it is open for three fifths of a sixteenth.
    #[test]
    fn a_gate_opens_on_the_sixteenths_of_any_tempo() {
        let changing = song(&[
            (q(0, 1), 97, Curve::Hold),
            (q(9, 7), 97, Curve::Ramp),
            (q(3, 1), 260, Curve::Hold),
            (q(37, 10), 130, Curve::Hold),
        ]);
        let looping = Loop::new(q(2, 3), q(24, 5));
        let sound = vec![[1.0, -1.0]; 150_000];
        for looping in [None, looping] {
            let heard = through(Gate::default, &sound, &changing, looping);
            let route = timing::Route::new(changing.clone(), looping).unwrap();
            let (mut level, mut opened) = (0.0_f32, 0);
            let mut was_open = false;
            for (now, frame) in (0..).zip(&heard) {
                let beat = route.quarters_at(Occurrence::new(now)).unwrap();
                let place = route.place(beat).unwrap();
                let begun = place.whole_steps(q(1, 4)).unwrap();
                let into = place.minus(q(begun, 4)).unwrap();
                let is_open = into < q(3, 20);
                opened += u32::from(is_open && !was_open);
                was_open = is_open;
                let target = if is_open { 1.0 } else { 0.0 };
                level += (target - level) * 0.02;
                assert_eq!(
                    frame.map(f32::to_bits),
                    [level, -level].map(f32::to_bits),
                    "{now}"
                );
            }
            assert!(opened > 18, "only {opened} times");
        }
    }
}
