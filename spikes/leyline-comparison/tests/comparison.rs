use std::sync::{Arc, Mutex};

use leyline::{Config, Description, Io, NodeId, Offline, When};
use leyline_comparison::{Device, Heard, Host, Payload, Watched, What};
use serde_json::Value;
use timing::{Loop, Occurrence, ProjectFrame, Quarters, Tempo, TransportHistory};

struct Rig {
    engine: Offline<Watched>,
    host: Host,
    outputs: Vec<Vec<f32>>,
    rendered: i64,
}

impl Rig {
    fn new(total: u32, tempo: u32, looping: Option<(i64, i64)>) -> Self {
        let mut config = Config::new(48_000, 1_024);
        config.output_channels = 3;
        config.fixed_latency = Some(total);
        // Fades would hide the exact frames this looks for.
        config.fade_frames = 0;
        config.fade_first_plan = false;
        let tempo = Tempo::new(48_000, tempo, 1).unwrap();
        let beat = |frame| tempo.quarters_at(ProjectFrame::new(frame));
        let looping = looping.map(|(start, end)| Loop::new(beat(start), beat(end)).unwrap());
        let (start, song) = (Occurrence::new(0), Quarters::ZERO);
        let history = TransportHistory::new(
            start,
            song,
            timing::TempoMap::steady(tempo).unwrap(),
            looping,
            1 << 16,
        )
        .unwrap();
        let host = Host {
            log: Arc::default(),
            history: Arc::new(Mutex::new(history)),
            tempo,
            total,
        };
        let engine = Offline::new(config).unwrap();
        Self {
            engine,
            host,
            outputs: vec![vec![]; 3],
            rendered: 0,
        }
    }

    fn device(&self, id: u128, device: Device) -> Watched {
        Watched {
            id,
            device,
            host: self.host.clone(),
        }
    }

    fn render(&mut self, blocks: impl IntoIterator<Item = u32>) {
        for frames in blocks {
            self.rendered += i64::from(frames);
            let end = Occurrence::new(self.rendered);
            self.host.history.lock().unwrap().record_to(end).unwrap();
            let mut block = vec![vec![0.0; frames as usize]; 3];
            let mut channels: Vec<&mut [f32]> = block.iter_mut().map(|b| &mut b[..]).collect();
            self.engine
                .render(Io::new(frames as usize, &[], &mut channels));
            for (all, block) in self.outputs.iter_mut().zip(block) {
                all.extend(block);
            }
        }
    }

    fn heard(&self, node: u128) -> Vec<Heard> {
        let log = self.host.log.lock().unwrap();
        log.iter()
            .copied()
            .filter(|heard| heard.node == node)
            .collect()
    }
}

fn hits(output: &[f32]) -> Vec<(usize, f32)> {
    output
        .iter()
        .copied()
        .enumerate()
        .filter(|&(_, sample)| sample != 0.0)
        .collect()
}

fn even(total: u32, size: u32) -> Vec<u32> {
    let mut blocks = vec![size; (total / size) as usize];
    blocks.extend((!total.is_multiple_of(size)).then_some(total % size));
    blocks
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(sides)).unwrap()
    }

    fn blocks(&mut self, total: u32, longest: u32) -> Vec<u32> {
        let (mut blocks, mut left) = (vec![], total);
        while left > 0 {
            blocks.push((1 + self.below(longest)).min(left));
            left -= blocks[blocks.len() - 1];
        }
        blocks
    }
}

fn lag(inputs: usize, latency: u32) -> Device {
    Device::Lag {
        inputs,
        outputs: vec![latency],
    }
}

fn clip(at: &[i64], own: u32, payload: Payload) -> Device {
    Device::Clip {
        at: at.into(),
        own,
        payload,
    }
}

const CONTROL: u128 = 13;
const TOTAL: u32 = 54_288;

fn fixture(trigger_latency: u32, blocks: Vec<u32>) -> Rig {
    let mut rig = Rig::new(6_175, 174, Some((0, 48_000)));
    let q = &[48_013];
    let mut graph = Description::new();
    for (id, device) in [
        (1, clip(q, 0, Payload::Note)),
        (2, Device::Click(1.0)),
        (3, lag(1, 257)),
        (4, clip(q, 0, Payload::Note)),
        (5, Device::Click(-1.0)),
        (6, lag(1, 0)),
        (7, lag(2, 0)),
        (8, lag(1, 5_887)),
        (9, clip(q, 0, Payload::Note)),
        (10, Device::Click(1.0)),
        (11, clip(q, trigger_latency, Payload::Note)),
        (12, clip(q, 0, Payload::Set(1.0))),
        (CONTROL, Device::Gate),
        (14, lag(1, 31)),
    ] {
        graph.add(NodeId(id), rig.device(id, device));
    }
    let port = |node, port| NodeId(node).port(port);
    for (from, to) in [(1, 2), (4, 5), (9, 10)] {
        graph.connect_events(port(from, 0), port(to, 0));
    }
    graph
        .connect(port(2, 0), port(3, 0))
        .connect(port(5, 0), port(6, 0))
        .connect(port(3, 0), port(7, 0))
        .connect(port(6, 0), port(7, 1))
        .connect(port(3, 0), port(8, 0))
        .connect(port(8, 0), port(CONTROL, 0))
        .connect(port(10, 0), port(CONTROL, 1))
        .connect_events(port(11, 0), port(CONTROL, 0))
        .connect_events(port(12, 0), port(CONTROL, 1))
        .connect(port(CONTROL, 0), port(14, 0))
        .connect_output(port(7, 0), 0)
        .connect_output(port(CONTROL, 1), 1)
        .connect_output(port(14, 0), 2);
    rig.engine.control.publish(graph, When::AtFrame(0)).unwrap();
    rig.render(blocks);
    rig
}

fn check(rig: &Rig) {
    let json = include_str!("../../../tests/reference/compensated_chain.json");
    let case: Value = serde_json::from_str(json).unwrap();
    let expected = |point: &str| case["expected"][point]["frame"].as_i64().unwrap();
    let frames = |node| {
        rig.heard(node)
            .iter()
            .map(|h| (h.input, h.frame))
            .collect::<Vec<_>>()
    };

    assert_eq!(frames(3), [(0, expected("source"))]);
    assert_eq!(frames(7), [(0, expected("join")), (1, expected("join"))]);
    assert_eq!(hits(&rig.outputs[0]), [], "the null bus");
    let control = rig.heard(CONTROL);
    assert_eq!(
        frames(CONTROL),
        [0, 1, 10, 11].map(|input| (input, expected("control")))
    );
    let phase = Quarters::new(377, 480_000);
    assert!(
        control
            .iter()
            .all(|h| h.occurrence == 48_013 && h.phase == phase),
        "{control:?}"
    );
    let sink = usize::try_from(expected("sink")).unwrap();
    assert_eq!(hits(&rig.outputs[2]), [(sink, 1.0)]);
    // Leyline lines every output up with the latest, so the bare gain opens here too.
    let open: Vec<_> = (sink..TOTAL as usize).map(|frame| (frame, 1.0)).collect();
    assert_eq!(hits(&rig.outputs[1]), open);
}

#[test]
fn the_fixture_is_exact_at_every_block_size() {
    for size in [1, 16, 32, 64, 127, 128, 256, 512, 1_024] {
        check(&fixture(0, even(TOTAL, size)));
    }
}

#[test]
fn the_fixture_is_exact_however_the_blocks_fall() {
    for seed in 1..=20 {
        check(&fixture(0, Dice(seed).blocks(TOTAL, 1_024)));
    }
}

#[test]
fn a_trigger_reporting_its_own_delay_moves_nothing() {
    check(&fixture(1_000, even(TOTAL, 128)));
}

/// One device sends audio 512 frames late and notes 100 frames late. A listener
/// hears both, and a second instrument plays only the notes.
fn two_speeds(declared: u32, shim: Option<u32>) -> (Vec<Heard>, Vec<Heard>) {
    let mut rig = Rig::new(2_000, 120, None);
    let mut graph = Description::new();
    let device = Device::TwoSpeeds {
        audio: 512,
        notes: 100,
        declared,
    };
    graph
        .add(NodeId(1), rig.device(1, clip(&[1_000], 0, Payload::Note)))
        .add(NodeId(2), rig.device(2, device))
        .add(NodeId(3), rig.device(3, Device::Listener))
        .add(NodeId(4), rig.device(4, Device::Click(1.0)))
        .connect_events(NodeId(1).port(0), NodeId(2).port(0))
        .connect_events(NodeId(2).port(0), NodeId(3).port(0))
        .connect_events(NodeId(2).port(0), NodeId(4).port(0))
        .connect_output(NodeId(3).port(0), 0)
        .connect_output(NodeId(4).port(0), 1);
    if let Some(rest) = shim {
        graph
            .add(NodeId(5), rig.device(5, Device::Shim(rest)))
            .connect(NodeId(2).port(0), NodeId(5).port(0))
            .connect(NodeId(5).port(0), NodeId(3).port(0));
    } else {
        graph.connect(NodeId(2).port(0), NodeId(3).port(0));
    }
    rig.engine.control.publish(graph, When::AtFrame(0)).unwrap();
    rig.render(even(3_000, 128));
    (rig.heard(3), rig.heard(4))
}

#[test]
fn one_declared_latency_cannot_describe_a_device_with_two() {
    let arrivals = |heard: &[Heard]| heard.iter().map(|h| (h.input, h.frame)).collect::<Vec<_>>();
    let (both, _) = two_speeds(512, None);
    assert_eq!(
        arrivals(&both),
        [(10, 1_100), (0, 1_512)],
        "412 frames apart"
    );
}

#[test]
fn a_shim_node_describes_the_second_latency_exactly() {
    let (both, notes_only) = two_speeds(100, Some(412));
    let seen: Vec<_> = both
        .iter()
        .map(|h| (h.input, h.frame, h.occurrence))
        .collect();
    assert_eq!(seen, [(0, 1_512, 1_000), (10, 1_512, 1_000)]);
    let seen: Vec<_> = notes_only.iter().map(|h| (h.frame, h.occurrence)).collect();
    assert_eq!(seen, [(1_100, 1_000)], "notes alone wait for nothing");
}

/// The same random graph on both engines, with a shim for each extra latency.
#[test]
fn random_graphs_land_where_our_compiler_says() {
    let mut inputs_checked = 0;
    for seed in 1..=300 {
        let mut dice = Dice(seed);
        let mut ours = timing::Graph::default();
        for n in 0..=dice.below(9) {
            let inputs = (0..if n == 0 { 0 } else { dice.below(4) }).map(|_| {
                let node = dice.below(n);
                let outputs = u32::try_from(ours.nodes[node as usize].outputs.len()).unwrap();
                let from = timing::Port {
                    node: timing::NodeId::new(node),
                    output: dice.below(outputs),
                };
                let transfer = timing::Latency::new(dice.below(3) * dice.below(50));
                timing::Connection { from, transfer }
            });
            let inputs = inputs.collect();
            let outputs = (0..=dice.below(2)).map(|_| dice.below(2) * dice.below(600));
            let outputs = outputs.map(timing::Latency::new).collect();
            ours.nodes.push(timing::Node {
                inputs,
                outputs,
                ..Default::default()
            });
        }
        let plan = engine::compile(&ours).unwrap();
        let latest = plan
            .nodes
            .iter()
            .flat_map(|n| &n.outputs)
            .max()
            .unwrap()
            .get();
        let looping = Some((3, 23 + i64::from(dice.below(700))));
        let mut rig = Rig::new(latest + 100, 174, looping);
        let mut graph = Description::new();
        let mut shims = 1_000;
        let mut wire = |graph: &mut Description<Watched>, from: leyline::PortRef, wait: u32, to| {
            if wait == 0 {
                graph.connect(from, to);
            } else {
                shims += 1;
                let shim = rig.device(shims, Device::Shim(wait));
                graph
                    .add(NodeId(shims), shim)
                    .connect(from, NodeId(shims).port(0));
                graph.connect(NodeId(shims).port(0), to);
            }
        };
        let q = 40 + i64::from(dice.below(90));
        // A route with latency of its own has to add it for real.
        let mut transfers = 5_000;
        for (n, node) in (0_u128..).zip(&ours.nodes) {
            let own: Vec<u32> = node.outputs.iter().map(|o| o.get()).collect();
            let wires = node.inputs.len().max(1);
            graph.add(
                NodeId(n),
                rig.device(
                    n,
                    Device::Lag {
                        inputs: wires,
                        outputs: own,
                    },
                ),
            );
            if node.inputs.is_empty() {
                let (notes, click) = (NodeId(100 + n), NodeId(200 + n));
                graph
                    .add(notes, rig.device(notes.0, clip(&[q], 0, Payload::Note)))
                    .add(click, rig.device(click.0, Device::Click(1.0)))
                    .connect_events(notes.port(0), click.port(0))
                    .connect(click.port(0), NodeId(n).port(0));
            }
            for (input, connection) in (0..).zip(&node.inputs) {
                let sender = &ours.nodes[connection.from.node.index()];
                let shortest = sender.outputs.iter().min().unwrap().get();
                let output = connection.from.output as usize;
                let rest = sender.outputs[output].get() - shortest;
                let from = NodeId(u128::from(connection.from.node.get()))
                    .port(u16::try_from(output).unwrap());
                let to = NodeId(n).port(input);
                if connection.transfer.get() == 0 {
                    wire(&mut graph, from, rest, to);
                } else {
                    transfers += 1;
                    let route = NodeId(transfers);
                    graph.add(
                        route,
                        rig.device(transfers, lag(1, connection.transfer.get())),
                    );
                    wire(&mut graph, from, rest, route.port(0));
                    graph.connect(route.port(0), to);
                }
            }
            // Every node has to reach an output, or Leyline gives it no lead.
            graph.connect_output(NodeId(n).port(0), 0);
        }
        rig.engine.control.publish(graph, When::AtFrame(0)).unwrap();
        // Known before the plan plays, so our own checker could refuse it here.
        for (n, planned) in (0_u128..).zip(&plan.nodes) {
            let left = u64::from(latest + 100 - planned.input_latency.get());
            assert_eq!(
                rig.engine.control.lead(NodeId(n)),
                Some(left),
                "seed {seed}, node {n}"
            );
        }
        rig.render(dice.blocks(latest + 400, 300));
        for (n, planned) in (0_u128..).zip(&plan.nodes) {
            let heard = rig.heard(n);
            let wires = ours.nodes[usize::try_from(n).unwrap()].inputs.len().max(1);
            assert_eq!(heard.len(), wires, "seed {seed}, node {n}");
            for heard in heard {
                let expected = (q + i64::from(planned.input_latency.get()), q);
                assert_eq!(
                    (heard.frame, heard.occurrence),
                    expected,
                    "seed {seed}, node {n}"
                );
                inputs_checked += 1;
            }
        }
    }
    assert!(inputs_checked > 1_500, "only {inputs_checked}");
}

#[test]
fn a_latency_change_loses_and_repeats_nothing_and_says_what_moved() {
    let notes: Vec<i64> = (0..4_500).step_by(7).collect();
    let mut rig = Rig::new(1_000, 120, None);
    let publish = |rig: &mut Rig, latency: u32, at: u64| {
        let mut graph = Description::new();
        graph
            .add(NodeId(1), rig.device(1, clip(&notes, 0, Payload::Note)))
            .add(NodeId(2), rig.device(2, Device::Click(1.0)))
            .add(NodeId(3), rig.device(3, lag(1, latency)))
            .add(NodeId(4), rig.device(4, Device::Listener))
            .connect_events(NodeId(1).port(0), NodeId(2).port(0))
            .connect(NodeId(2).port(0), NodeId(3).port(0))
            .connect(NodeId(3).port(0), NodeId(4).port(0))
            .connect_events(NodeId(1).port(0), NodeId(4).port(0))
            .connect_output(NodeId(4).port(0), 0);
        rig.engine
            .control
            .publish(graph, When::AtFrame(at))
            .unwrap();
    };
    publish(&mut rig, 0, 0);
    rig.render(even(1_408, 128));
    publish(&mut rig, 300, 1_500);
    rig.render(even(1_408, 128));
    publish(&mut rig, 50, 3_000);
    rig.render(even(2_304, 128));

    let heard = rig.heard(4);
    let events: Vec<_> = heard
        .iter()
        .filter_map(|h| match h.what {
            What::Event(q, _) => Some((q, h.frame, h.occurrence)),
            What::Sample(_) => None,
        })
        .collect();
    let delivered: Vec<_> = events.iter().map(|&(q, ..)| q).collect();
    assert_eq!(delivered, notes, "every note once, in order");

    let wrong: Vec<_> = events
        .iter()
        .filter(|&&(q, _, occurrence)| q != occurrence)
        .collect();
    let samples: Vec<_> = heard
        .iter()
        .filter(|h| matches!(h.what, What::Sample(_)))
        .collect();
    let stats = rig.engine.control.status().delivery;
    println!("notes: {}, samples heard: {}", events.len(), samples.len());
    println!(
        "notes heard at another moment than their own: {}",
        wrong.len()
    );
    println!("first {:?}, last {:?}", wrong.first(), wrong.last());
    println!(
        "held for order: {}, late: {}",
        stats.events_held_for_order, stats.events_late
    );
    // Growing leaves a gap. Shrinking squeezes what is in flight.
    assert!(
        events
            .iter()
            .filter(|&&(q, ..)| q < 1_500)
            .all(|&(q, frame, _)| frame == q)
    );
    assert!(
        events
            .iter()
            .filter(|&&(q, ..)| q >= 3_300)
            .all(|&(q, frame, _)| frame == q + 50)
    );
}

#[test]
fn feedback_and_too_much_latency_are_refused_and_playback_goes_on() {
    let mut rig = Rig::new(100, 120, None);
    let mut graph = Description::new();
    graph
        .add(NodeId(1), rig.device(1, clip(&[10, 500], 0, Payload::Note)))
        .add(NodeId(2), rig.device(2, Device::Click(1.0)))
        .connect_events(NodeId(1).port(0), NodeId(2).port(0))
        .connect_output(NodeId(2).port(0), 0);
    rig.engine.control.publish(graph, When::AtFrame(0)).unwrap();
    rig.render([128]);
    let mut late = Description::new();
    late.add(NodeId(2), rig.device(2, lag(0, 101)))
        .connect_output(NodeId(2).port(0), 0);
    println!(
        "{}",
        rig.engine.control.publish(late, When::Asap).unwrap_err()
    );
    let mut feedback = Description::new();
    feedback
        .add(NodeId(1), rig.device(1, lag(1, 0)))
        .add(NodeId(2), rig.device(2, lag(1, 0)))
        .connect(NodeId(1).port(0), NodeId(2).port(0))
        .connect(NodeId(2).port(0), NodeId(1).port(0));
    println!(
        "{}",
        rig.engine
            .control
            .publish(feedback, When::Asap)
            .unwrap_err()
    );
    rig.render(even(600, 128));
    assert_eq!(hits(&rig.outputs[0]), [(110, 1.0), (600, 1.0)]);
}
