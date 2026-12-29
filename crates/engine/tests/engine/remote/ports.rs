//! Multiple pairs in one call. A new engine may start part way
//! through the preceding answer.

use super::{
    AcceptedPlan, Arc, BUFFERS, Devices, Duration, Echo, Frame, Graph, Inputs, Latency, NodeId,
    Now, Outputs, Outside, Piece, Processor, ROOMY, Remote, Sound, Told, Turn, compile, node,
    split, start,
};
use crate::allocation::TOUCHED;
use engine::{AudioPort, AudioPorts};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

#[derive(Debug)]
struct Split {
    ports: AudioPorts,
    calls: AtomicU32,
    lose_last: AtomicBool,
    pairs: [Vec<AtomicU32>; 3],
}

impl Split {
    fn new() -> Self {
        let ports = || {
            (0..2)
                .map(|number| AudioPort {
                    number,
                    name: format!("Pair {number}"),
                    channels: 2,
                    auxiliary: true,
                    connected: true,
                    stays_on: false,
                })
                .collect()
        };
        Self {
            ports: AudioPorts::new(ports(), ports()).expect("two each way"),
            calls: AtomicU32::default(),
            lose_last: AtomicBool::default(),
            pairs: std::array::from_fn(|_| (0..1024).map(|_| AtomicU32::default()).collect()),
        }
    }

    fn read(&self, index: usize, out: &mut [Frame]) {
        for (out, value) in out.iter_mut().zip(&self.pairs[index]) {
            let left = f32::from_bits(value.load(Relaxed));
            *out = [left, -left];
        }
    }
}

impl Remote for Split {
    fn ports(&self) -> &AudioPorts {
        &self.ports
    }
    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, _: &Piece, _: &[Frame], _: &[Told]) -> Option<u32> {
        None
    }

    fn ask_all(&self, _: &Piece, heard: &[&[Frame]], _: &[Told]) -> Option<u32> {
        assert_eq!(heard.len(), 3);
        for (pair, input) in self.pairs.iter().zip(heard) {
            for (value, &[left, right]) in pair.iter().zip(*input) {
                assert_eq!(left.abs().to_bits(), right.abs().to_bits());
                value.store(left.to_bits(), Relaxed);
            }
        }
        Some(self.calls.fetch_add(1, Relaxed))
    }

    fn answer(&self, ticket: u32, out: &mut [Frame], _: Duration) -> bool {
        assert_eq!(self.calls.load(Relaxed), ticket + 1);
        self.read(0, out);
        true
    }

    fn extra(&self, ticket: u32, index: usize, out: &mut [Frame]) -> bool {
        assert_eq!(self.calls.load(Relaxed), ticket + 1);
        self.read(index + 1, out);
        index != 1 || !self.lose_last.load(Relaxed)
    }
}

struct Source([f32; 3]);

impl Processor for Source {
    fn process(&mut self, _: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for (i, &level) in self.0.iter().enumerate() {
            outputs.audio(i).fill([level, -level]);
        }
    }
}

struct Combine;

impl Processor for Combine {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for (i, frame) in outputs.audio(0).iter_mut().enumerate() {
            let main = inputs.audio(0)[i];
            *frame = [
                main[0] + inputs.audio(1)[i][0],
                main[1] + inputs.audio(2)[i][1],
            ];
        }
    }
}

fn play(
    outside: &Arc<Outside>,
    at: i64,
    has_main: bool,
    levels: [f32; 3],
) -> (super::Controls, Sound, Turn) {
    let all = [(0, 0, 0), (0, 1, 0), (0, 2, 0)];
    let graph = Graph {
        nodes: vec![
            node(&[], &[0; 3]),
            node(&all[usize::from(!has_main)..], &[0]),
            node(&[(1, 0, 0)], &[0; 3]),
            node(&[(2, 0, 0), (2, 1, 0), (2, 2, 0)], &[0]),
            node(&[(3, 0, 0)], &[]),
        ],
    };
    let plan = compile(&graph).expect("no cycle");
    let plan = AcceptedPlan::check(graph, plan, ROOMY).expect("a valid plan");
    let (ask, answer, turn) = outside.split(0);
    let devices: Devices = vec![
        Box::new(Source(levels)),
        Box::new(ask),
        Box::new(answer),
        Box::new(Combine),
        Box::new(Echo),
    ];
    let (controls, sound) =
        split(plan, devices, &start(at, None), BUFFERS, NodeId::new(4)).expect("it fits");
    (controls, sound, turn)
}

#[test]
fn every_pair_keeps_its_own_history_and_slide_in_a_single_job() {
    let device = Arc::new(Split::new());
    let outside = Arc::new(Outside::new(device.clone(), 4096));
    let (_controls, mut old, turn) = play(&outside, 0, true, [1.0, 2.0, 4.0]);
    let (_new, mut fresh, next) = play(&outside, 120, true, [0.0, 6.0, 12.0]);
    turn.begin();
    let mut a = [[0.0; 2]; 200];
    let mut b = [[0.0; 2]; 400];
    let mut c = [[0.0; 2]; 320];
    let before = TOUCHED.get();
    old.play(&mut a);
    next.take();
    fresh.play(&mut b);
    old.play(&mut c);
    assert_eq!(TOUCHED.get(), before);
    assert_eq!(device.calls.load(Relaxed), 2);
    assert_eq!(a, [[3.0, -5.0]; 200]);
    assert_eq!(b[..80], a[120..]);
    for (i, frame) in (1_u16..).zip(&b[80..]) {
        let share = f32::from(i.min(256)) / 256.0;
        let expected = [3.0 + 3.0 * share, -5.0 - 7.0 * share];
        assert_eq!(frame.map(f32::to_bits), expected.map(f32::to_bits));
    }
    assert_eq!(b[80..], c);
}

#[test]
fn the_first_key_is_never_main_and_a_partial_answer_is_silent() {
    let device = Arc::new(Split::new());
    let outside = Arc::new(Outside::new(device.clone(), 4096));
    let (_controls, mut voice, turn) = play(&outside, 0, false, [1.0, 2.0, 4.0]);
    let (_new, mut other, _turn) = play(&outside, 0, false, [1.0, 2.0, 4.0]);
    turn.begin();
    turn.hurry(256, std::time::Instant::now());
    let mut out = [[0.0; 2]; 128];
    voice.play(&mut out);
    assert_eq!(out, [[2.0, -4.0]; 128]);
    device.lose_last.store(true, Relaxed);
    voice.play(&mut out);
    assert_eq!(out, [[0.0; 2]; 128]);
    other.play(&mut out);
    assert_eq!(out, [[2.0, -4.0]; 128]);
    other.play(&mut out);
    assert_eq!(out, [[0.0; 2]; 128]);
    assert_eq!(device.calls.load(Relaxed), 2);
}

#[test]
fn a_graph_that_cannot_carry_the_agreed_pairs_never_plays() {
    use engine::{Live, PrepareError, Renderer};
    for (node, block) in [(1, 1024), (2, 1024), (1, 1025)] {
        let mut device = Split::new();
        if block > 1024 {
            device.ports = AudioPorts::default();
        } else if node == 2 {
            device.ports = AudioPorts::new(vec![], device.ports.outputs().to_vec()).unwrap();
        }
        let outside = Arc::new(Outside::new(Arc::new(device), 4096));
        let buffers = engine::Buffers { block, ..BUFFERS };
        let devices = || super::devices(&outside).0;
        let first = start(0, None);
        let reference = Renderer::new(super::plan(), devices(), &first, buffers).err();
        let live = Live::new(super::plan(), devices(), &first, buffers).err();
        let expected = Some(PrepareError::WrongBuffers {
            node: NodeId::new(node),
        });
        assert_eq!(reference, expected);
        assert_eq!(live, expected);
    }
}
