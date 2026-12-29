//! Run the same stereo arithmetic on the reference, the live adapter and
//! the graph library alone. Check the settled output before reporting.

use std::{
    hint::black_box,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Instant,
};

use engine::{Buffers, Engine, Inputs, Live, Now, Outputs, Processor, Renderer, Start, compile};
use leyline::{Config, Description, Env, Io, Node, NodeId, Offline, Ports, Process, When};
use timing::{AcceptedPlan, Connection, Graph, Latency, Limits, Nudge, Port, Quarters, Tempo};

const BLOCK: u32 = 128;
const BLOCKS: usize = 3_000;
const STEREO: [u16; 1_000] = [2; 1_000];
const SOURCE: [f32; 2] = [0.5, -0.25];

struct Mix {
    inputs: usize,
    latency: u32,
    // The engine API has no app outputs. Observe its last device.
    sink: Option<Arc<[AtomicU32; 2]>>,
}

impl Processor for Mix {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let out = outputs.audio(0);
        out.fill(SOURCE);
        for input in 0..inputs.count() {
            for (o, i) in out.iter_mut().zip(inputs.audio(input)) {
                *o = [o[0] + i[0] * 0.5, o[1] + i[1] * 0.5];
            }
        }
        if let Some(sink) = &self.sink {
            for (value, sample) in sink.iter().zip(out[out.len() - 1]) {
                value.store(sample.to_bits(), Ordering::Relaxed);
            }
        }
    }
}

impl Node for Mix {
    type State = ();
    type Event = ();

    fn ports(&self) -> Ports<'_> {
        Ports::new(&STEREO[..self.inputs], &STEREO[..1])
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn compatible_with(&self, _: &Self) -> bool {
        true
    }

    fn make_state(&self, _: &Env) {}

    fn process(&self, (): &mut (), cx: &mut Process<'_>) {
        let (inputs, mut outputs) = cx.split();
        let mut port = outputs.port(0);
        for (side, initial) in SOURCE.into_iter().enumerate() {
            let out = port.channel(side);
            out.fill(initial);
            for input in inputs.iter() {
                out.iter_mut()
                    .zip(input.channel(side))
                    .for_each(|(o, i)| *o += i * 0.5);
            }
        }
    }
}

/// Each node's latency and the nodes it hears.
type Shape = Vec<(u32, Vec<u32>)>;

fn report(engine: &str, mut spent: Vec<f64>) {
    spent.sort_by(f64::total_cmp);
    let budget = f64::from(BLOCK) / 48_000.0 * 1e6;
    let at = |share: f64| spent[((spent.len() - 1) as f64 * share) as usize];
    println!(
        "  {engine:<8} median {:7.1} µs ({:4.1}% of a block)   p99 {:7.1}   p99.9 {:7.1}",
        at(0.5),
        at(0.5) / budget * 100.0,
        at(0.99),
        at(0.999)
    );
}

fn ours(shape: &Shape, expected: [f32; 2], live: bool) -> Vec<f64> {
    let connect = |&node: &u32| Connection {
        from: Port {
            node: timing::NodeId::new(node),
            output: 0,
        },
        transfer: Latency::ZERO,
    };
    let nodes = shape.iter().map(|(latency, hears)| timing::Node {
        inputs: hears.iter().map(connect).collect(),
        outputs: vec![Latency::new(*latency)],
        nudge: Nudge::default(),
        waits: Latency::ZERO,
    });
    let graph = Graph {
        nodes: nodes.collect(),
    };
    let plan = compile(&graph).expect("an acyclic graph");
    let limits = Limits {
        nodes: 2_000,
        connections: 10_000,
        latency: Latency::new(1 << 20),
        held: 1 << 32,
    };
    let plan = AcceptedPlan::check(graph, plan, limits).expect("the plan fits");
    let sink = Arc::new([AtomicU32::new(0), AtomicU32::new(0)]);
    let mixes = shape.iter().enumerate().map(|(id, (latency, hears))| {
        Box::new(Mix {
            inputs: hears.len(),
            latency: *latency,
            sink: (id + 1 == shape.len()).then(|| sink.clone()),
        }) as Box<dyn Processor>
    });
    let tempo = Tempo::new(48_000, 174, 1).expect("a tempo");
    let start = Start {
        first: timing::RenderFrame::new(0),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping: None,
        pulse: timing::TempoMap::steady(tempo)
            .expect("steady tempo")
            .into(),
    };
    let buffers = Buffers {
        block: BLOCK,
        events: 16,
        passes: 4,
    };
    let mut renderer: Box<dyn Engine> = if live {
        Box::new(Live::new(plan, mixes.collect(), &start, buffers).expect("the live graph fits"))
    } else {
        Box::new(
            Renderer::new(plan, mixes.collect(), &start, buffers)
                .expect("the reference graph fits"),
        )
    };
    let block = |_| {
        let began = Instant::now();
        renderer.render(BLOCK).expect("a full block");
        began.elapsed().as_secs_f64() * 1e6
    };
    let times = (0..BLOCKS).map(block).skip(BLOCKS / 10).collect();
    let last = sink
        .each_ref()
        .map(|s| f32::from_bits(s.load(Ordering::Relaxed)));
    assert_eq!(last, expected);
    times
}

fn theirs(shape: &Shape, expected: [f32; 2]) -> Vec<f64> {
    let mut config = Config::new(48_000, BLOCK);
    config.max_ports_per_node = 1_000;
    config.output_channels = 2;
    let mut graph = Description::new();
    for (id, (latency, hears)) in (0_u128..).zip(shape) {
        graph.add(
            NodeId(id),
            Mix {
                inputs: hears.len(),
                latency: *latency,
                sink: None,
            },
        );
        for (input, &from) in (0..).zip(hears) {
            graph.connect(NodeId(from.into()).port(0), NodeId(id).port(input));
        }
    }
    graph.connect_output(NodeId(shape.len() as u128 - 1).port(0), 0);
    let mut engine = Offline::new(config).expect("offline graph");
    engine
        .control
        .publish(graph, When::Asap)
        .expect("publish the graph");
    let mut left = [0.0; BLOCK as usize];
    let mut right = left;
    let block = |_| {
        let began = Instant::now();
        engine.render(Io::new(BLOCK as usize, &[], &mut [&mut left, &mut right]));
        let spent = began.elapsed().as_secs_f64() * 1e6;
        black_box((&left, &right));
        spent
    };
    let times = (0..BLOCKS).map(block).skip(BLOCKS / 10).collect();
    assert_eq!(
        [left[BLOCK as usize - 1], right[BLOCK as usize - 1]],
        expected
    );
    times
}

fn main() {
    let chain = (0..1_000)
        .map(|n: u32| (0, n.checked_sub(1).into_iter().collect()))
        .collect();
    let mut wide: Shape = (0..999).map(|_| (0, vec![])).collect();
    wide.push((0, (0..999).collect()));
    let mut delayed: Shape = (0..999).map(|n| (n * 6, vec![])).collect();
    delayed.push((0, (0..999).collect()));
    // Each stage adds half its input. A long chain reaches twice the
    // source in f32. Each of 999 independent sources adds half once.
    for (name, shape, expected) in [
        ("a chain of 1,000", chain, [1.0, -0.5]),
        ("999 into one", wide, [250.25, -125.125]),
        (
            "999 into one, each padded differently",
            delayed,
            [250.25, -125.125],
        ),
    ] {
        println!("{name}");
        report("reference", ours(&shape, expected, false));
        report("live", ours(&shape, expected, true));
        report("leyline", theirs(&shape, expected));
    }
}
