//! When an engine at rest has nothing left to say.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering::Relaxed},
};

use engine::{
    Controls, Frame, Inputs, Now, Outputs, Outside, Payload, Piece, Processor, Remote, Schedule,
    Sound, Start, Told, compile, split,
};
use timing::{AcceptedPlan, Graph, Latency, NodeId, Quarters, RenderFrame};

use crate::{
    compiling::ROOMY,
    support::{BUFFERS, Devices, Dice, Lag, node, steady},
};

/// Clicks for every key that goes down.
struct Click;

impl Processor for Click {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for event in inputs.scheduled() {
            if matches!(event.payload, Payload::NoteOn { .. }) {
                outputs.audio(0)[event.at.get() as usize] = [0.5; 2];
            }
        }
    }
}

/// Repeats what it hears a long time later, once, and is silent in between.
struct Late {
    held: Vec<Frame>,
    at: usize,
}

impl Late {
    fn new(frames: u32) -> Self {
        let held = vec![[0.0; 2]; frames as usize];
        Self { held, at: 0 }
    }
}

impl Processor for Late {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for (out, heard) in outputs.audio(0).iter_mut().zip(inputs.audio(0)) {
            *out = std::mem::replace(&mut self.held[self.at], *heard);
            self.at = (self.at + 1) % self.held.len();
        }
    }

    fn remembers(&self) -> Option<u32> {
        u32::try_from(self.held.len()).ok()
    }
}

const RATE: u32 = 48_000;

fn start() -> Start {
    Start {
        first: RenderFrame::new(0),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping: None,
        pulse: steady(120),
    }
}

const KEYS: NodeId = NodeId::new(0);

fn engine(graph: &Graph, devices: Devices) -> (Controls, Sound) {
    let plan = compile(graph).expect("a valid graph");
    let plan = AcceptedPlan::check(graph.clone(), plan, ROOMY).expect("a valid plan");
    let speakers = u32::try_from(graph.nodes.len() - 1).expect("small");
    split(plan, devices, &start(), BUFFERS, NodeId::new(speakers)).expect("it fits")
}

/// Keys, then a device that waits, then latency, and the speakers.
fn chain(memory: u32, latency: u32) -> (Controls, Sound) {
    let graph = Graph {
        nodes: vec![
            node(&[], &[0]),
            node(&[(0, 0, 0)], &[0]),
            node(&[(1, 0, 0)], &[latency]),
            node(&[(2, 0, 0)], &[]),
        ],
    };
    let devices: Devices = vec![
        Box::new(Click),
        Box::new(Late::new(memory)),
        Box::new(Lag::new(&[latency])),
        Box::new(Lag::new(&[])),
    ];
    engine(&graph, devices)
}

fn press(controls: &mut Controls) {
    let on = Payload::on(60);
    let at = controls.next();
    controls.play_now(KEYS, at, on).expect("there is room");
}

/// Play on, and say how many of the frames weren't silent.
fn sounds(sound: &mut Sound, frames: u32) -> usize {
    let mut heard = vec![[0.0; 2]; frames as usize];
    for block in heard.chunks_mut(480) {
        sound.play(block);
    }
    heard.iter().filter(|frame| frame[0] != 0.0).count()
}

/// A click can be on its way for a long time without a sound anywhere.
#[test]
fn an_engine_that_says_it_is_quiet_has_nothing_left_to_say() {
    for seed in 1..=12 {
        let mut dice = Dice(seed);
        let (memory, latency) = (1 + dice.below(200_000), dice.below(40_000));
        let (mut controls, mut sound) = chain(memory, latency);
        controls.stop();
        let (mut heard, mut pressed, mut slept) = (0, 0, 0);
        for _ in 0..3 {
            press(&mut controls);
            assert!(!sound.is_quiet(), "it has just been told something");
            pressed += 1;
            // Sometimes another comes before the first is over.
            if dice.below(2) == 0 {
                heard += sounds(&mut sound, dice.below(memory + latency));
                press(&mut controls);
                pressed += 1;
            }
            let mut played = 0;
            while !sound.is_quiet() {
                heard += sounds(&mut sound, 480);
                played += 480;
                assert!(played < 10 * RATE, "it never comes to rest");
            }
            assert_eq!(heard, pressed, "seed {seed}, it left something out");
            slept += 1;
        }
        assert_eq!(slept, 3);
        assert_eq!(sounds(&mut sound, 6 * RATE), 0);
        assert!(sound.is_quiet());
    }
}

#[test]
fn an_engine_is_only_quiet_after_the_song() {
    let (mut controls, mut sound) = chain(1, 0);
    sounds(&mut sound, 5 * RATE);
    assert!(!sound.is_quiet(), "the song can go on at any time");
    controls.stop();
    sounds(&mut sound, 480);
    assert!(!sound.is_quiet(), "a tail could still come");
    sounds(&mut sound, 2 * RATE);
    assert!(sound.is_quiet());
}

/// Says whether it wants to go on.
#[derive(Debug, Default)]
struct Restless {
    goes_on: AtomicBool,
    asked: Mutex<Vec<Piece>>,
}

impl Remote for Restless {
    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, piece: &Piece, _: &[Frame], _: &[Told]) -> Option<u32> {
        self.asked.lock().expect("nobody panics").push(*piece);
        Some(0)
    }

    fn answer(&self, _: u32, out: &mut [Frame], _: std::time::Duration) -> bool {
        out.fill([0.0; 2]);
        true
    }

    fn rests(&self) -> bool {
        !self.goes_on.load(Relaxed)
    }
}

/// It hears one steady stream of time, and how long nobody asked it for
/// anything.
#[test]
fn a_device_elsewhere_keeps_the_engine_awake_and_knows_how_long_it_slept() {
    let graph = Graph {
        nodes: vec![
            node(&[], &[0]),
            node(&[(0, 0, 0)], &[0]),
            node(&[(1, 0, 0)], &[]),
        ],
    };
    let restless = Arc::new(Restless::default());
    let outside = Arc::new(Outside::new(Arc::clone(&restless) as _, 1 << 12));
    let (ask, answer, turn) = outside.split(0);
    let devices: Devices = vec![Box::new(ask), Box::new(answer), Box::new(Lag::new(&[]))];
    let (mut controls, mut sound) = engine(&graph, devices);
    turn.begin();
    controls.stop();
    restless.goes_on.store(true, Relaxed);
    sounds(&mut sound, 5 * RATE);
    assert!(!sound.is_quiet());
    restless.goes_on.store(false, Relaxed);
    sounds(&mut sound, 2 * RATE);
    assert!(sound.is_quiet());

    let mut before = std::mem::take(&mut *restless.asked.lock().unwrap());
    let last = before.pop().unwrap();
    assert!(before[0].starts_over && !last.starts_over);
    turn.sleep(96_000);
    sounds(&mut sound, 480);
    let next = restless.asked.lock().unwrap()[0];
    assert_eq!(next.steady, last.steady + 480 + 96_000);
    assert!(!next.starts_over && next.place.is_none());
}
