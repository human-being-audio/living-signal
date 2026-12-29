//! A processor must get just one setting per frame before the key,
//! even across song jumps inside one callback. Check the actual inbox.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use crate::{
    allocation::TOUCHED,
    support::{Devices, Lag, NOTE, beat, every, node, steady},
};
use engine::{Assignment, Buffers, Inputs, Now, Outputs, Payload, Processor, Start, assigned};
use timing::{Graph, Loop, NodeId, Occurrence, Quarters, RenderFrame};

struct Sum([f64; 2], Arc<AtomicUsize>);

impl Assignment for Sum {
    fn width(&self) -> usize {
        2
    }

    fn set(&mut self, setting: u32, value: f64) {
        self.0[setting as usize] = value;
    }

    fn resolve(&mut self, emit: &mut dyn FnMut(u32, f64)) {
        self.1.fetch_add(1, Ordering::Relaxed);
        let [a, b] = self.0;
        emit(2, a + b);
        emit(3, a - b);
    }
}

struct Check(Arc<AtomicUsize>);

fn turn(setting: u32, value: f64) -> Payload {
    Payload::Set { setting, value }
}

impl Processor for Check {
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, _: &mut Outputs<'_>) {
        let expected = [
            (4, turn(2, 7.0)),
            (4, turn(3, -1.0)),
            (4, NOTE),
            (16, turn(2, 9.0)),
            (16, turn(3, 1.0)),
            (16, NOTE),
            (53, turn(2, 11.0)),
            (53, turn(3, -1.0)),
        ];
        for event in inputs.scheduled() {
            let i = self.0.fetch_add(1, Ordering::Relaxed);
            let (at, payload) = expected[i];
            assert_eq!(event.payload, payload);
            assert_eq!(event.occurrence.get(), at);
            assert_eq!(now.occurrence.get() + i64::from(event.at.get()), at);
        }
    }
}

#[test]
fn resolve_every_turn_on_one_frame_before_the_note_without_touching_the_heap() {
    let count = Arc::new(AtomicUsize::new(0));
    let turns = Arc::new(AtomicUsize::new(0));
    let graph = Graph {
        nodes: vec![node(&[], &[0]), node(&[(0, 0, 0)], &[])],
    };
    let devices = || -> Devices {
        vec![
            assigned(Box::new(Check(count.clone())), Sum([0.0; 2], turns.clone())),
            Box::new(Lag::new(&[])),
        ]
    };
    let start = Start {
        first: RenderFrame::new(0),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping: Loop::new(Quarters::ZERO, beat(120, 16)),
        pulse: steady(120),
    };
    let buffers = Buffers {
        block: 64,
        events: 16,
        passes: 8,
    };
    for engine in every(&graph, devices, &start, buffers) {
        let mut engine = engine.unwrap();
        turns.store(0, Ordering::Relaxed);
        count.store(0, Ordering::Relaxed);
        for (at, what) in [
            (4, turn(0, 3.0)),
            (4, turn(1, 4.0)),
            (4, NOTE),
            (16, turn(0, 5.0)),
            (16, NOTE),
            (53, turn(1, 6.0)),
        ] {
            engine
                .schedule(NodeId::new(0), Occurrence::new(at), what)
                .unwrap();
        }
        let before = TOUCHED.get();
        engine.render(64).unwrap();
        assert_eq!(TOUCHED.get(), before);
        assert_eq!(count.load(Ordering::Relaxed), 8);
        assert_eq!(turns.load(Ordering::Relaxed), 3);
    }
}
