//! A song that stops while its engine goes on.

use std::sync::{Arc, Mutex};

use engine::{Buffers, Inputs, Now, Outputs, Payload, Processor, Schedule, Start, compile, split};
use timing::{
    AcceptedPlan, Graph, Loop, NodeId, Nudge, Occurrence, Quarters, RenderFrame, Transport,
};

use crate::{
    compiling::ROOMY,
    support::{BUFFERS, Devices, Dice, beat, blocks, every, node, random_graph, steady},
};

/// The node, the render frame of its own, and what there was.
type Diary<T> = Arc<Mutex<Vec<(usize, i64, T)>>>;

/// Writes down where in the song it is, for every stretch that it plays.
struct Where {
    node: usize,
    diary: Diary<(u32, Transport)>,
}

impl Processor for Where {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, _: &mut Outputs<'_>) {
        let mut diary = self.diary.lock().expect("nobody panics");
        let what = (now.block.len(), now.transport);
        diary.push((self.node, now.block.start().get(), what));
    }
}

/// Writes down what it is told, by hand or by the song.
struct Told {
    node: usize,
    diary: Diary<Payload>,
}

impl Processor for Told {
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, _: &mut Outputs<'_>) {
        let mut diary = self.diary.lock().expect("nobody panics");
        for event in inputs.scheduled() {
            let frame = now.block.frame_at(event.at).expect("a short test");
            diary.push((self.node, frame.get(), event.payload));
        }
    }
}

fn start(looping: Option<Loop>) -> Start {
    Start {
        first: RenderFrame::new(0),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping,
        pulse: steady(120),
    }
}

const fn on(key: u8) -> Payload {
    Payload::on(key)
}

const fn off(key: u8) -> Payload {
    Payload::off(key)
}

/// Whatever their latency, and however their tracks are nudged. The one that is
/// furthest into the song decides, so that nobody has to go back.
#[test]
fn every_device_stops_at_the_same_moment_of_the_song() {
    let mut stopped = 0;
    for seed in 1..=150 {
        let mut dice = Dice(seed);
        let mut graph = random_graph(&mut dice);
        for node in &mut graph.nodes {
            node.nudge = Nudge::new(i32::try_from(dice.below(600)).unwrap() - 300);
        }
        let plan = compile(&graph).unwrap();
        // How far into the song a device is on some frame.
        let played = |node: usize, frame: i64| {
            let behind = i64::from(plan.nodes[node].input_latency.get());
            let nudge = graph.nodes[node].nudge;
            let late = Occurrence::new(0).nudged(nudge).unwrap().get();
            frame - behind - late
        };
        let furthest = |frame| {
            let nudges = graph.nodes.iter().map(|node| node.nudge.early().get());
            frame + i64::from(nudges.max().unwrap())
        };
        let looping = Loop::new(beat(120, 0), beat(120, 70 + i64::from(dice.below(900))));
        let sizes = blocks(3_000, || 1 + dice.below(400));
        // One that stops before it has played anything never rolls.
        let stops = 1 + dice.below(u32::try_from(sizes.len()).unwrap() - 1) as usize;
        let diary = Diary::default();
        let devices = || -> Devices {
            let device = |node| {
                let diary = Arc::clone(&diary);
                Box::new(Where { node, diary }) as Box<dyn Processor>
            };
            (0..graph.nodes.len()).map(device).collect()
        };
        for engine in every(&graph, devices, &start(looping), BUFFERS) {
            let mut engine = engine.unwrap();
            let mut at = 0;
            for (n, &size) in sizes.iter().enumerate() {
                if n == stops {
                    at = furthest(engine.next().get());
                    engine.stop();
                }
                engine.render(size).unwrap();
            }
            let mut after = vec![None; graph.nodes.len()];
            for (node, frame, (_, transport)) in diary.lock().unwrap().drain(..) {
                let here = played(node, frame);
                let rolls = matches!(transport, Transport::Rolling(_));
                assert_eq!(rolls, (0..at).contains(&here), "seed {seed}, {here}");
                if here >= at {
                    after[node] = after[node].or(Some(here));
                }
            }
            // Each comes to it on that very frame, if it gets that far.
            for (node, after) in after.into_iter().enumerate() {
                let gets_there = played(node, 2_999) >= at;
                assert_eq!(after, gets_there.then_some(at), "seed {seed}");
                stopped += u32::from(gets_there);
            }
        }
    }
    assert!(stopped > 500, "only {stopped}");
}

/// A source, and then a device 100 frames behind it.
fn pair() -> Graph {
    Graph {
        nodes: vec![node(&[], &[100]), node(&[(0, 0, 0)], &[0])],
    }
}

fn diaries(graph: &Graph, diary: &Diary<Payload>) -> Devices {
    let device = |node| {
        let diary = Arc::clone(diary);
        Box::new(Told { node, diary }) as Box<dyn Processor>
    };
    (0..graph.nodes.len()).map(device).collect()
}

#[test]
fn a_stop_lets_go_of_every_key_and_drops_what_would_have_come() {
    let (source, deep) = (NodeId::new(0), NodeId::new(1));
    for seed in 1..=30 {
        let mut dice = Dice(seed);
        let sizes = blocks(120, || 1 + dice.below(60));
        let later = blocks(400, || 1 + dice.below(90));
        let (graph, diary) = (pair(), Diary::default());
        let devices = || diaries(&graph, &diary);
        for engine in every(&graph, devices, &start(None), BUFFERS) {
            let mut engine = engine.unwrap();
            for to in [source, deep] {
                for (at, what) in [
                    (10, on(60)),
                    (50, off(60)),
                    (80, on(255)),
                    (90, on(64)),
                    (119, on(65)),
                    // The song stops here.
                    (120, on(66)),
                    (130, off(65)),
                    (
                        140,
                        Payload::Set {
                            setting: 0,
                            value: 1.0,
                        },
                    ),
                    (300, off(255)),
                ] {
                    engine.schedule(to, Occurrence::new(at), what).unwrap();
                }
            }
            for &size in &sizes {
                engine.render(size).unwrap();
            }
            engine.stop();
            // What is said from now on is meant for later, wherever it lands.
            for to in [source, deep] {
                let at = Occurrence::new(300);
                engine
                    .schedule(
                        to,
                        at,
                        Payload::Set {
                            setting: 0,
                            value: 0.5,
                        },
                    )
                    .unwrap();
            }
            for &size in &later {
                engine.render(size).unwrap();
            }
            let mut told = std::mem::take(&mut *diary.lock().unwrap());
            told.sort_by_key(|&(node, frame, _)| (node, frame));
            let mut expected = vec![];
            for (node, late) in [(0, 0), (1, 100)] {
                let of_it = [
                    (10, on(60)),
                    (50, off(60)),
                    (80, on(255)),
                    (90, on(64)),
                    (119, on(65)),
                    (120, off(64)),
                    (120, off(65)),
                    (120, off(255)),
                    (
                        300,
                        Payload::Set {
                            setting: 0,
                            value: 0.5,
                        },
                    ),
                ];
                expected.extend(of_it.map(|(at, what)| (node, at + late, what)));
            }
            assert_eq!(told, expected, "seed {seed}");
        }
    }
}

#[test]
fn a_full_block_at_the_stop_releases_the_old_key_before_the_new_one() {
    let graph = pair();
    let diary = Diary::default();
    let devices = || diaries(&graph, &diary);
    for engine in every(&graph, devices, &start(None), BUFFERS) {
        let mut engine = engine.unwrap();
        let source = NodeId::new(0);
        engine.schedule(source, Occurrence::new(0), on(60)).unwrap();
        engine.render(64).unwrap();
        let at = Occurrence::new(64);
        for _ in 1..BUFFERS.events {
            engine.schedule(source, at, on(61)).unwrap();
        }
        engine.stop();
        engine.schedule(source, at, on(60)).unwrap();
        engine.render(64).unwrap();
        let told = std::mem::take(&mut *diary.lock().unwrap());
        assert_eq!(told, [(0, 0, on(60)), (0, 64, off(60)), (0, 64, on(60))]);
    }
}

/// Two halves on two threads, as far as each can know of the other.
#[test]
fn hands_play_on_after_a_stop() {
    let graph = pair();
    let plan = compile(&graph).unwrap();
    let plan = AcceptedPlan::check(graph.clone(), plan, ROOMY).unwrap();
    let diary = Diary::default();
    let devices = diaries(&graph, &diary);
    let (deep, tempo) = (NodeId::new(1), start(None));
    let (mut controls, mut sound) = split(plan, devices, &tempo, BUFFERS, deep).unwrap();
    let mut go_on = |frames: usize| sound.play(&mut vec![[0.0; 2]; frames]);
    let at = RenderFrame::new;
    go_on(100);
    controls.play_now(deep, at(110), on(40)).unwrap();
    controls.play_now(deep, at(180), on(41)).unwrap();
    // Said before the stop, but meant for after it. The gains stay.
    controls.play_now(deep, at(310), on(42)).unwrap();
    let gains = Payload::Gains {
        output: 0,
        gains: [0.5; 2],
    };
    controls.play_now(deep, at(320), gains).unwrap();
    // A gain at the stop cannot carry another event over with it.
    controls.play_now(deep, at(320), on(47)).unwrap();
    go_on(100);
    controls.stop();
    // The song stops on frame 200, which gets there on 300.
    controls.play_now(deep, at(250), on(43)).unwrap();
    controls.play_now(deep, at(350), on(41)).unwrap();
    controls.play_now(deep, at(360), off(41)).unwrap();
    go_on(300);
    let told = diary.lock().unwrap().clone();
    let told: Vec<_> = told.into_iter().map(|(_, at, what)| (at, what)).collect();
    let expected = [
        (110, on(40)),
        (180, on(41)),
        // It was pressed after the stop, so nothing lets go of it.
        (250, on(43)),
        (300, off(40)),
        (300, off(41)),
        (320, gains),
        (350, on(41)),
        (360, off(41)),
    ];
    assert_eq!(told, expected);
}

/// That is what an engine at rest is.
#[test]
fn an_engine_that_is_stopped_before_it_plays_never_rolls() {
    let diary = Diary::default();
    let graph = pair();
    let devices = || -> Devices {
        let device = |node| {
            let diary = Arc::clone(&diary);
            Box::new(Where { node, diary }) as Box<dyn Processor>
        };
        (0..2).map(device).collect()
    };
    let late = Start {
        first: RenderFrame::new(70),
        ..start(Loop::new(beat(120, 0), beat(120, 90)))
    };
    let small = Buffers {
        block: 64,
        ..BUFFERS
    };
    for engine in every(&graph, devices, &late, small) {
        let mut engine = engine.unwrap();
        engine.stop();
        // A change of the loop makes no difference to it.
        let looping = Loop::new(beat(120, 0), beat(120, 500));
        engine.change_loop(Occurrence::new(200), looping).unwrap();
        for _ in 0..10 {
            engine.render(64).unwrap();
        }
        let all = std::mem::take(&mut *diary.lock().unwrap());
        let frames: u32 = all.iter().map(|(_, _, (frames, _))| frames).sum();
        assert_eq!(frames, 2 * 640);
        // Not even for a device that is behind, and hears what came before.
        let mut transports = all.iter().map(|(_, _, (_, transport))| transport);
        assert!(transports.all(|&transport| transport == Transport::Stopped));
    }
}
