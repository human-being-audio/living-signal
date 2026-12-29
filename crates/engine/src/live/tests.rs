//! A live device must never need a helper to give its state back.

use timing::{
    AcceptedPlan, Connection, Graph, Latency, Limits, Node, NodeId, Port, Quarters, RenderFrame,
    Tempo, TempoMap,
};

use super::{Live, split};
use crate::{Buffers, Inputs, Now, Outputs, Payload, Processor, Start, compile};

struct Heavy;

impl Processor for Heavy {
    fn is_heavy(&self) -> bool {
        true
    }

    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for event in inputs.scheduled() {
            let frame = &mut outputs.audio(0)[event.at.get() as usize];
            frame[0] += 0.25;
            frame[1] -= 0.5;
        }
    }
}

#[test]
fn only_offline_rendering_lends_a_mutable_processor_to_a_helper() {
    let instrument = NodeId::new(0);
    let speakers = NodeId::new(1);
    let wire = Connection {
        from: Port {
            node: instrument,
            output: 0,
        },
        transfer: Latency::ZERO,
    };
    let graph = Graph {
        nodes: vec![
            Node {
                outputs: vec![Latency::ZERO],
                ..Node::default()
            },
            Node {
                inputs: vec![wire],
                ..Node::default()
            },
        ],
    };
    let limits = Limits {
        nodes: 1_024,
        connections: 4_096,
        latency: Latency::new(48_000),
        held: 1 << 24,
    };
    let compiled = compile(&graph).unwrap();
    let plan = AcceptedPlan::check(graph, compiled, limits).unwrap();
    let start = Start {
        first: RenderFrame::new(0),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping: None,
        pulse: TempoMap::steady(Tempo::new(48_000, 174, 1).unwrap())
            .unwrap()
            .into(),
    };
    let buffers = Buffers {
        block: 1_024,
        events: 1_024,
        passes: 256,
    };
    let devices = || -> Vec<Box<dyn Processor>> { vec![Box::new(Heavy), Box::new(Heavy)] };
    let offline = Live::new(plan.clone(), devices(), &start, buffers).unwrap();
    assert_eq!(&*offline.controls.heavy, &[true, true]);
    let (mut controls, mut sound) = split(plan, devices(), &start, buffers, speakers).unwrap();
    assert_eq!(&*controls.heavy, &[false, false]);
    for frame in [63, 1_023, 1_024] {
        controls
            .play_now(instrument, RenderFrame::new(frame), Payload::on(60))
            .unwrap();
    }
    let mut rendered = [[0.0; 2]; 1_280];
    sound.play(&mut rendered);
    for (index, &frame) in rendered.iter().enumerate() {
        let expected = if matches!(index, 63 | 1_023 | 1_024) {
            [0.25, -0.5]
        } else {
            [0.0, 0.0]
        };
        assert_eq!(
            frame.map(f32::to_bits),
            expected.map(f32::to_bits),
            "frame {index}"
        );
    }
    assert_eq!(controls.health(), super::Health::default());
}
