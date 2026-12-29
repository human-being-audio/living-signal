use engine::{Engine, Payload, ScheduleError, Start};
use timing::{Graph, Loop, NodeId, Occurrence, Quarters, RenderFrame};

use crate::support::{
    BUFFERS, Devices, Dice, Lag, NOTE, What, beat, blocks, every, node, steady, watched,
};

const DEEP: NodeId = NodeId::new(1);

/// A source, then a device 100 frames behind it, on every engines.
fn engines() -> [(Box<dyn Engine>, crate::support::Log); 3] {
    let graph = Graph {
        nodes: vec![node(&[], &[100]), node(&[(0, 0, 0)], &[0])],
    };
    let start = Start {
        first: RenderFrame::new(0),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping: Loop::new(Quarters::ZERO, beat(120, 130)),
        pulse: steady(120),
    };
    let devices = || -> Devices { vec![Box::new(Lag::new(&[100])), Box::new(Lag::new(&[0]))] };
    [0, 1, 2].map(|which| {
        let logs = std::cell::RefCell::new(vec![]);
        let watching = || {
            let (devices, log) = watched(devices());
            logs.borrow_mut().push(log);
            devices
        };
        let mut engines = Vec::from(every(&graph, watching, &start, BUFFERS));
        (
            engines.swap_remove(which).expect("valid in these tests"),
            logs.into_inner().swap_remove(which),
        )
    })
}

#[test]
fn a_scheduled_event_is_heard_with_the_sound_it_belongs_to() {
    for seed in 1..=50 {
        for (mut renderer, log) in engines() {
            let at: Vec<i64> = vec![0, 27, 28, 29, 129, 130, 131, 131, 400];
            for &q in &at {
                renderer.schedule(DEEP, Occurrence::new(q), NOTE).unwrap();
            }
            let mut dice = Dice(seed);
            for frames in blocks(700, || 1 + dice.below(200)) {
                renderer.render(frames).unwrap();
            }
            let heard: Vec<_> = log
                .lock()
                .unwrap()
                .iter()
                .map(|h| (h.frame, h.what))
                .collect();
            let expected = at
                .iter()
                .map(|&q| (q + 100, What::Event(Occurrence::new(q), NOTE)));
            assert_eq!(heard, expected.collect::<Vec<_>>(), "seed {seed}");
        }
    }
}

#[test]
fn a_device_deep_in_the_chain_can_still_be_changed_after_its_source_cannot() {
    for (mut renderer, _) in engines() {
        renderer.render(64).unwrap();
        assert_eq!(renderer.next(), RenderFrame::new(64));
        let late = Err(ScheduleError::TooLate);
        assert_eq!(
            renderer.schedule(NodeId::new(0), Occurrence::new(63), NOTE),
            late
        );
        assert_eq!(
            renderer.schedule(NodeId::new(0), Occurrence::new(64), NOTE),
            Ok(())
        );
        assert_eq!(renderer.schedule(DEEP, Occurrence::new(-37), NOTE), late);
        assert_eq!(renderer.schedule(DEEP, Occurrence::new(-36), NOTE), Ok(()));
    }
}

/// There has to be room for what comes in one block. How far ahead it is said
/// doesn't matter.
#[test]
fn as_much_as_a_block_holds_can_be_said_for_every_block_to_come() {
    let (block, events) = (i64::from(BUFFERS.block), BUFFERS.events);
    for (mut renderer, log) in engines() {
        for number in 0..5 {
            let mut schedule = |at| renderer.schedule(DEEP, Occurrence::new(at), NOTE);
            let first = 1_000 + number * block;
            for more in 0..i64::try_from(events).unwrap() {
                assert_eq!(schedule(first + more), Ok(()), "block {number}");
            }
            let full = Err(ScheduleError::Full);
            assert_eq!(schedule(first + block - 1), full, "block {number}");
        }
        for _ in 0..8 {
            renderer.render(1_000).unwrap();
        }
        assert_eq!(log.lock().unwrap().len(), 5 * events);
    }
}

#[test]
fn a_refused_event_changes_nothing() {
    for (mut renderer, log) in engines() {
        let mut schedule = |q| renderer.schedule(DEEP, Occurrence::new(q), NOTE);
        assert_eq!(schedule(10), Ok(()));
        assert_eq!(schedule(9), Err(ScheduleError::OutOfOrder));
        for q in 11..10 + i64::try_from(BUFFERS.events).unwrap() {
            assert_eq!(schedule(q), Ok(()));
        }
        assert_eq!(schedule(500), Err(ScheduleError::Full));
        let unknown = renderer.schedule(NodeId::new(2), Occurrence::new(0), NOTE);
        assert_eq!(unknown, Err(ScheduleError::UnknownNode));
        renderer.render(1_000).unwrap();
        assert_eq!(log.lock().unwrap().len(), BUFFERS.events);
        assert_eq!(
            renderer.schedule(
                DEEP,
                Occurrence::new(2_000),
                Payload::Set {
                    setting: 0,
                    value: 0.5
                }
            ),
            Ok(())
        );
    }
}
