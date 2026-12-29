#[cfg(not(target_family = "wasm"))]
mod helped;
mod live;
mod loops;

use engine::{
    Buffers, Engine, Event, Inputs, Now, Outputs, PrepareError, Processor, RenderError,
    ScheduleError, Start,
};
use timing::{
    Block, Graph, Loop, NodeId, Nudge, Occurrence, ProjectFrame, Quarters, RenderFrame, Tempo,
};

use crate::support::{
    Click, Clip, Devices, Dice, Echo, Lag, NOTE, Song, What, beat, blocks, every, node,
    random_graph, routes, run, steady,
};

/// How many separate routes carry sound to a node's output.
fn copies(graph: &Graph, node: NodeId) -> u32 {
    let inputs = &graph.nodes[node.index()].inputs;
    if inputs.is_empty() {
        1
    } else {
        inputs.iter().map(|i| copies(graph, i.from.node)).sum()
    }
}

#[test]
fn random_graphs_deliver_every_note_where_the_longest_route_says() {
    for seed in 1..=300 {
        let mut dice = Dice(seed);
        let mut graph = random_graph(&mut dice);
        let ids: Vec<_> = (0..).map(NodeId::new).take(graph.nodes.len()).collect();
        let notes = [i64::from(dice.below(40)), 40 + i64::from(dice.below(90))];
        let mut expected = vec![];
        for &id in &ids {
            let late = routes(&graph, id).into_iter().max().map(i64::from);
            for (input, wire) in graph.nodes[id.index()].inputs.iter().enumerate() {
                let sample = (0..copies(&graph, wire.from.node)).map(|_| 1.0).sum();
                let late = late.expect("it has an input");
                expected.extend(notes.map(|q| (id.index(), input, q + late, What::Sample(sample))));
            }
        }

        // Give every source a clip of its own, after the nodes under test.
        let mut devices: Vec<Box<dyn Fn() -> Box<dyn Processor>>> = vec![];
        for id in &ids {
            let own: Vec<_> = graph.nodes[id.index()]
                .outputs
                .iter()
                .map(|o| o.get())
                .collect();
            devices.push(Box::new(move || Box::new(Lag::new(&own))));
        }
        for &id in &ids {
            if graph.nodes[id.index()].inputs.is_empty() {
                let clip = u32::try_from(graph.nodes.len()).unwrap();
                graph.nodes.push(node(&[], &[0]));
                graph.nodes.push(node(&[(clip, 0, 0)], &[0]));
                graph.nodes[id.index()].inputs = node(&[(clip + 1, 0, 0)], &[]).inputs;
                let at = notes.to_vec();
                devices.push(Box::new(move || {
                    Box::new(Clip {
                        at: at.clone(),
                        own: 0,
                        payload: NOTE,
                    })
                }));
                devices.push(Box::new(|| Box::new(Click(1.0))));
                expected.extend(notes.map(|q| (id.index(), 0, q, What::Sample(1.0))));
            }
        }
        let song = Song {
            pre_roll: 0,
            looping: Some((beat(174, 3), beat(174, 23 + i64::from(dice.below(700))))),
            beats_per_minute: 174,
        };
        let blocks = blocks(8_000, || 1 + dice.below(300));
        let devices = || devices.iter().map(|device| device()).collect();
        let heard = run(&graph, devices, &song, &blocks);
        let mut heard: Vec<_> = heard
            .iter()
            .filter(|h| h.node < ids.len())
            .map(|h| (h.node, h.input, h.frame, h.what))
            .collect();
        let place = |&(node, input, frame, _): &(usize, usize, i64, What)| (node, input, frame);
        heard.sort_by_key(place);
        expected.sort_by_key(place);
        assert_eq!(heard, expected, "seed {seed}");
    }
}

#[test]
fn notes_keep_their_frame_and_phase_around_every_boundary() {
    // A 64-frame loop and an input 100 frames late, longer than the loop.
    let at: Vec<_> = [63, 64, 65, 127, 128, 129].into();
    for size in [1, 63, 64, 65, 128] {
        let nodes = vec![
            node(&[], &[0]),
            node(&[], &[0]),
            node(&[(1, 0, 100), (0, 0, 0)], &[]),
        ];
        let devices = || -> Devices {
            vec![
                Box::new(Clip {
                    at: at.clone(),
                    own: 0,
                    payload: NOTE,
                }),
                Box::new(Lag::new(&[0])),
                Box::new(Lag::new(&[])),
            ]
        };
        let song = Song {
            pre_roll: 0,
            looping: Some((Quarters::ZERO, beat(120, 64))),
            beats_per_minute: 120,
        };
        let heard = run(&Graph { nodes }, devices, &song, &blocks(320, || size));
        let heard: Vec<_> = heard.iter().map(|h| (h.frame, h.what, h.phase)).collect();
        let expected = |&q: &i64| {
            let phase = Quarters::new(q % 64, 24_000).unwrap();
            (q + 100, What::Event(Occurrence::new(q), NOTE), phase)
        };
        assert_eq!(
            heard,
            at.iter().map(expected).collect::<Vec<_>>(),
            "blocks of {size}"
        );
    }
}

struct Flood(u32);

impl Processor for Flood {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let at = now.block.offset(0).expect("a block is never empty");
        for _ in 0..self.0 {
            outputs.send(
                0,
                Event {
                    occurrence: now.occurrence,
                    at,
                    payload: NOTE,
                },
            );
        }
    }
}

const SMALL: Buffers = Buffers {
    block: 64,
    events: 4,
    passes: 8,
};

fn start(looping: Option<Loop>) -> Start {
    Start {
        first: RenderFrame::new(0),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping,
        pulse: steady(120),
    }
}

fn prepare<P: Processor + 'static>(
    latency: u32,
    first: impl Fn() -> P,
    looping: Option<Loop>,
    buffers: Buffers,
) -> [Result<Box<dyn Engine>, PrepareError>; 3] {
    let graph = Graph {
        nodes: vec![node(&[], &[0]), node(&[(0, 0, latency)], &[])],
    };
    let devices = || -> Devices { vec![Box::new(first()), Box::new(Lag::new(&[]))] };
    every(&graph, devices, &start(looping), buffers)
}

#[test]
fn a_device_with_no_event_space_can_still_render_audio() {
    let buffers = Buffers { events: 0, ..SMALL };
    for engine in prepare(0, || Flood(0), None, buffers) {
        let mut engine = engine.unwrap();
        assert_eq!(
            engine.schedule(NodeId::new(0), Occurrence::new(0), NOTE),
            Err(ScheduleError::Full)
        );
        engine.render(64).unwrap();
    }
}

#[test]
fn a_full_event_queue_stops_the_render_instead_of_dropping_notes() {
    for fits in prepare(0, || Flood(4), None, SMALL) {
        let mut fits = fits.unwrap();
        assert_eq!((fits.render(64), fits.render(64)), (Ok(()), Ok(())));
    }
    let full = RenderError::EventsFull {
        node: NodeId::new(0),
    };
    for floods in prepare(0, || Flood(5), None, SMALL) {
        let mut floods = floods.unwrap();
        assert_eq!(floods.render(64), Err(full));
        assert_eq!(
            floods.render(64),
            Err(full),
            "a failed render cannot simply carry on"
        );
    }
    // The first block's notes are still waiting on the wire when more arrive.
    for waits in prepare(128, || Flood(3), None, SMALL) {
        let mut waits = waits.unwrap();
        assert_eq!(waits.render(64), Ok(()));
        let stopped = waits.render(64).unwrap_err();
        assert!(
            matches!(stopped, RenderError::EventsFull { .. }),
            "{stopped}"
        );
    }
}

#[test]
fn notes_waiting_to_be_in_time_are_never_dropped_either() {
    // Here the wait is padding, which each engine holds in a queue of its own.
    let nodes = vec![
        node(&[], &[0]),
        node(&[(0, 0, 0)], &[640]),
        node(&[(0, 0, 0), (1, 0, 0)], &[]),
    ];
    let devices = || -> Devices {
        vec![
            Box::new(Flood(4)),
            Box::new(Lag::new(&[640])),
            Box::new(Lag::new(&[])),
        ]
    };
    for engine in every(&Graph { nodes }, devices, &start(None), SMALL) {
        let mut engine = engine.unwrap();
        let stopped = (0..10).find_map(|_| engine.render(64).err());
        assert!(
            matches!(stopped, Some(RenderError::EventsFull { .. })),
            "{stopped:?}"
        );
    }
}

struct Backwards;

impl Processor for Backwards {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for at in [3, 1].map(|at| now.block.offset(at).expect("a long enough block")) {
            outputs.send(
                0,
                Event {
                    occurrence: now.occurrence,
                    at,
                    payload: NOTE,
                },
            );
        }
    }
}

#[test]
fn events_sent_out_of_order_stop_the_render() {
    for engine in prepare(0, || Backwards, None, SMALL) {
        assert_eq!(
            engine.unwrap().render(64),
            Err(RenderError::EventsOutOfOrder {
                node: NodeId::new(0)
            })
        );
    }
}

/// Handed the first part of a block, sends an event on the first frame after it.
struct Overrun;

impl Processor for Overrun {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        if now.offset > 0 {
            return;
        }
        let len = now.block.len();
        let longer = Block::new(now.block.start(), len + 1).expect("a short test");
        let at = longer.offset(len).expect("inside the longer block");
        outputs.send(
            0,
            Event {
                occurrence: now.occurrence,
                at,
                payload: NOTE,
            },
        );
    }
}

#[test]
fn an_event_past_a_cut_in_the_block_stops_the_render() {
    let looping = Loop::new(Quarters::ZERO, beat(120, 40));
    for engine in prepare(0, || Overrun, looping, SMALL) {
        assert_eq!(
            engine.unwrap().render(64),
            Err(RenderError::EventsOutOfOrder {
                node: NodeId::new(0)
            })
        );
    }
}

#[test]
fn a_block_longer_than_the_buffers_is_refused() {
    for engine in prepare(0, || Flood(0), None, SMALL) {
        let mut engine = engine.unwrap();
        assert_eq!(engine.render(64), Ok(()));
        assert_eq!(engine.render(65), Err(RenderError::BlockTooLong));
    }
}

#[test]
fn a_loop_too_short_for_the_history_is_refused_before_it_plays() {
    let looping = |len| Loop::new(Quarters::ZERO, beat(120, len));
    // A 64-frame block can touch 8 passes of 9 frames, however late it is.
    for latency in [0, 100, 5_000] {
        for engine in prepare(latency, || Flood(0), looping(9), SMALL) {
            let mut engine = engine.unwrap();
            assert!(
                [64, 1, 64, 63, 64, 5]
                    .iter()
                    .all(|&size| engine.render(size).is_ok())
            );
        }
        let refused = prepare(latency, || Flood(0), looping(8), SMALL).map(Result::err);
        assert_eq!(refused, [const { Some(PrepareError::LoopTooShort) }; 3]);
    }
}

#[test]
fn every_node_needs_a_processor_and_every_buffer_some_room() {
    let graph = Graph {
        nodes: vec![node(&[], &[0])],
    };
    let missing = every(&graph, Vec::new, &start(None), SMALL).map(Result::err);
    assert_eq!(
        missing,
        [const { Some(PrepareError::WrongProcessorCount) }; 3]
    );
    let empty = Buffers { block: 0, ..SMALL };
    let empty = prepare(0, || Flood(0), None, empty).map(Result::err);
    assert_eq!(empty, [const { Some(PrepareError::NoRoom) }; 3]);
}

#[test]
fn a_nudged_track_takes_its_place_in_the_song_with_it() {
    let tempo = Tempo::new(48_000, 174, 1).unwrap();
    for seed in 1..=200 {
        let mut dice = Dice(seed);
        // Loops end on sixteenths, which at 174 BPM fall between frames.
        let (from, until) = (dice.below(4), 4 + dice.below(5));
        let [from, until] = [from, until].map(|n| Quarters::new(n.into(), 256).unwrap());
        let nudge = i32::try_from(dice.below(601)).unwrap() - 300;
        let latency = dice.below(300);
        // The nudged device hears the source late, and another one hears it.
        let mut nodes = vec![
            node(&[], &[0]),
            node(&[(0, 0, latency)], &[0]),
            node(&[(1, 0, 0), (0, 0, 0)], &[]),
        ];
        nodes[1].nudge = Nudge::new(nudge);
        let played: Vec<_> = (0..6).map(|n| 700 + 137 * n).collect();
        let devices = || -> Devices {
            vec![
                Box::new(Clip {
                    at: played.clone(),
                    own: 0,
                    payload: NOTE,
                }),
                Box::new(Echo),
                Box::new(Lag::new(&[])),
            ]
        };
        let song = Song {
            pre_roll: 300,
            looping: Some((from, until)),
            beats_per_minute: 174,
        };
        let blocks = blocks(2_400, || 1 + dice.below(500));
        let heard = run(&Graph { nodes }, devices, &song, &blocks);
        let position = |occurrence: i64| {
            let mut beat = tempo.quarters_at(ProjectFrame::new(occurrence - 300));
            while beat >= until {
                beat = beat.minus(until.minus(from).unwrap()).unwrap();
            }
            beat.phase()
        };
        let mut expected = vec![];
        for &q in &played {
            let frame = q + i64::from(latency);
            expected.push((1, 0, frame, position(q - i64::from(nudge))));
            expected.push((2, 0, frame, position(q)));
            expected.push((2, 1, frame, position(q)));
        }
        let mut heard: Vec<_> = heard
            .iter()
            .map(|h| (h.node, h.input, h.frame, h.phase))
            .collect();
        heard.sort_by_key(|&(node, input, frame, _)| (frame, node, input));
        expected.sort_by_key(|&(node, input, frame, _)| (frame, node, input));
        assert_eq!(heard, expected, "seed {seed}, nudged by {nudge}");
    }
}

/// Plays a steady tone until a frame, and nonsense from then on.
struct Breaks(i64);

impl Processor for Breaks {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for (frame, out) in (now.block.start().get()..).zip(outputs.audio(0)) {
            // Half of it is enough to spoil it.
            *out = [0.25, if frame < self.0 { 0.25 } else { f32::NAN }];
        }
    }
}

#[test]
fn a_device_that_stops_making_sense_stops_an_offline_render() {
    for engine in prepare(0, || Breaks(100), None, SMALL) {
        let mut engine = engine.unwrap();
        assert_eq!(engine.render(64), Ok(()));
        let broken = Err(RenderError::NotANumber {
            node: NodeId::new(0),
        });
        assert_eq!([engine.render(64), engine.render(64)], [broken; 2]);
    }
}
