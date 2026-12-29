//! Engines that start part way, and loops that change.

use std::sync::{Arc, Mutex};

use engine::{Inputs, Now, Outputs, Processor, Schedule, ScheduleError, Start, compile};
use timing::{
    Graph, Loop, NodeId, Nudge, Occurrence, ProjectFrame, Quarters, RenderFrame, Route, Tempo,
    Transport,
};

use super::{Flood, SMALL, prepare, start};
use crate::support::{
    BUFFERS, Devices, Dice, Lag, NOTE, beat, every, node, random_graph, steady, watched,
};

#[test]
fn an_engine_started_part_way_soon_hears_the_same_thing() {
    for seed in 1..=100 {
        let mut dice = Dice(seed);
        let graph = random_graph(&mut dice);
        let latest = compile(&graph).unwrap();
        let latest = latest
            .nodes
            .iter()
            .flat_map(|node| &node.outputs)
            .max()
            .unwrap()
            .get();
        let first = i64::from(dice.below(3_000));
        let notes: Vec<_> = (0..60)
            .map(|n| 100 * n + i64::from(dice.below(90)))
            .collect();
        let devices = || -> Devices {
            let device = |node: &timing::Node| {
                let own: Vec<_> = node.outputs.iter().map(|output| output.get()).collect();
                Box::new(Lag::new(&own)) as Box<dyn Processor>
            };
            graph.nodes.iter().map(device).collect()
        };
        let heard = |first: i64| {
            let start = Start {
                first: RenderFrame::new(first),
                looping: Loop::new(beat(120, 20), beat(120, 500)),
                ..start(None)
            };
            let logs = std::cell::RefCell::new(vec![]);
            let watching = || {
                let (devices, log) = watched(devices());
                logs.borrow_mut().push(log);
                devices
            };
            for engine in every(&graph, watching, &start, BUFFERS) {
                let mut engine = engine.unwrap();
                assert_eq!(engine.next(), RenderFrame::new(first));
                let mut sent = notes.iter().filter(|&&q| q >= first).peekable();
                while engine.next().get() < 6_000 {
                    let end = engine.next().get() + 250;
                    while let Some(&q) = sent.next_if(|&&q| q < end) {
                        for node in (0..).map(NodeId::new).take(graph.nodes.len()) {
                            engine.schedule(node, Occurrence::new(q), NOTE).unwrap();
                        }
                    }
                    engine.render(250).unwrap();
                }
            }
            logs.into_inner()
                .into_iter()
                .map(|log| {
                    let mut heard = log.lock().unwrap().clone();
                    // The last block of a late start can reach past the end.
                    heard.retain(|heard| (first + i64::from(latest)..6_000).contains(&heard.frame));
                    for heard in &mut heard {
                        heard.offset = 0;
                    }
                    heard.sort_by_key(|heard| (heard.frame, heard.node, heard.input));
                    heard
                })
                .collect::<Vec<_>>()
        };
        let (whole, late) = (heard(0), heard(first));
        let from = first + i64::from(latest);
        for (whole, late) in whole.into_iter().zip(late) {
            let whole: Vec<_> = whole
                .into_iter()
                .filter(|heard| heard.frame >= from)
                .collect();
            assert_ne!(whole, []);
            assert_eq!(whole, late, "seed {seed}, from frame {first}");
        }
    }
}

/// Says where in the song it is on every frame it renders.
struct Where {
    node: usize,
    said: Arc<Mutex<Vec<(usize, i64, Transport)>>>,
}

impl Processor for Where {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, _: &mut Outputs<'_>) {
        let mut said = self.said.lock().expect("nobody panics");
        said.push((self.node, now.block.start().get(), now.transport));
    }
}

/// Changes are only told once, and every device comes to them in its own time.
#[test]
fn every_device_follows_a_loop_that_changes_while_it_plays() {
    let tempo = Tempo::new(48_000, 120, 1).unwrap();
    let mut told = 0;
    for seed in 1..=150 {
        let mut dice = Dice(seed);
        let mut graph = random_graph(&mut dice);
        for node in &mut graph.nodes {
            node.nudge = Nudge::new(i32::try_from(dice.below(600)).unwrap() - 300);
        }
        let plan = compile(&graph).unwrap();
        let mut looping = || {
            let start = i64::from(dice.below(3_000));
            let length = 70 + i64::from(dice.below(900));
            Loop::new(beat(120, start), beat(120, start + length)).filter(|_| dice.below(4) > 0)
        };
        let first = looping();
        // From no more than 1,000 frames after they are told.
        let changes: Vec<_> = (0..6).map(|n| (1_000 * n + 900, looping())).collect();
        let mut route = Route::new(steady(120).tempo, first).unwrap();
        for &(from, looping) in &changes {
            route.change(Occurrence::new(from), looping).unwrap();
        }
        let said = Arc::<Mutex<Vec<_>>>::default();
        let devices = || -> Devices {
            let device = |node| {
                let said = Arc::clone(&said);
                Box::new(Where { node, said }) as Box<dyn Processor>
            };
            (0..graph.nodes.len()).map(device).collect()
        };
        for engine in every(&graph, devices, &start(first), BUFFERS) {
            let mut engine = engine.unwrap();
            for (n, &(from, looping)) in changes.iter().enumerate() {
                let from = Occurrence::new(from);
                engine.change_loop(from, looping).unwrap();
                for size in [250, 1, 249, 500] {
                    engine.render(size).unwrap();
                }
                let early = Occurrence::new(1_000 * i64::try_from(n).unwrap());
                let late = engine.change_loop(early, None);
                assert!(late.is_err(), "seed {seed}");
            }
            for (node, frame, transport) in said.lock().unwrap().drain(..) {
                let (planned, nudge) = (&plan.nodes[node], graph.nodes[node].nudge);
                let played = RenderFrame::new(frame).occurrence(planned.input_latency);
                let played = played.unwrap().in_song(nudge).unwrap().get();
                let Transport::Rolling(moment) = transport else {
                    assert!(played < 0);
                    continue;
                };
                let beat = tempo.quarters_at(ProjectFrame::new(played));
                assert_eq!(route.place(beat), Ok(moment.position), "seed {seed}");
                let pass = u64::try_from(route.pass_at(beat).unwrap());
                assert_eq!(pass, Ok(moment.pass));
                told += moment.pass;
            }
        }
    }
    assert!(told > 10_000, "only {told}");
}

#[test]
fn a_change_of_the_loop_that_does_not_fit_is_refused() {
    let looping = |len| Loop::new(Quarters::ZERO, beat(120, len));
    for engine in prepare(0, || Flood(0), None, SMALL) {
        let mut engine = engine.unwrap();
        engine.render(64).unwrap();
        let at = Occurrence::new;
        let short = engine.change_loop(at(100), looping(8));
        assert_eq!(short, Err(ScheduleError::LoopTooShort));
        let late = engine.change_loop(at(63), None);
        assert_eq!(late, Err(ScheduleError::TooLate));
        assert_eq!(engine.change_loop(at(100), looping(9)), Ok(()));
        let earlier = engine.change_loop(at(99), None);
        assert_eq!(earlier, Err(ScheduleError::OutOfOrder));
        assert_eq!(engine.change_loop(at(64 + 100), None), Ok(()));
        assert_eq!(engine.render(64), Ok(()));
        while engine.change_loop(at(1_000), None).is_ok() {}
        assert_eq!(
            engine.change_loop(at(1_000), None),
            Err(ScheduleError::Full)
        );
    }
}

#[test]
fn a_loop_can_change_on_the_very_next_frame_and_before_an_engine_joins_in() {
    let graph = Graph {
        nodes: vec![node(&[], &[0])],
    };
    let said = Arc::<Mutex<Vec<_>>>::default();
    let devices = || -> Devices {
        let said = Arc::clone(&said);
        vec![Box::new(Where { node: 0, said })]
    };
    let late = Start {
        first: RenderFrame::new(1_000),
        ..start(None)
    };
    let looping = |from, to| Loop::new(beat(120, from), beat(120, to));
    for engine in every(&graph, devices, &late, SMALL) {
        let mut engine = engine.unwrap();
        // What happened before it joined in is told all at once. By then the song
        // has come back from 600 to 0 once.
        let at = Occurrence::new;
        assert_eq!(engine.change_loop(at(500), looping(0, 600)), Ok(()));
        assert_eq!(engine.change_loop(at(700), None), Ok(()));
        assert_eq!(engine.render(64), Ok(()));
        assert_eq!(engine.change_loop(at(1_064), looping(0, 474)), Ok(()));
        assert_eq!(engine.render(64), Ok(()));
        let places: Vec<_> = said
            .lock()
            .unwrap()
            .drain(..)
            .map(|(_, frame, transport)| match transport {
                Transport::Rolling(moment) => (frame, moment.position),
                Transport::Stopped => panic!("it plays"),
            })
            .collect();
        let expected = [(1_000, 400), (1_064, 464), (1_074, 0)];
        assert_eq!(places, expected.map(|(frame, on)| (frame, beat(120, on))));
    }
}
