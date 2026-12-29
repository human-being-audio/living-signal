//! What each engine costs, with a thousand devices that do almost nothing.
//!
//! `cargo run --release -p engine --example speed`

#![expect(clippy::print_stdout, reason = "printing is what this example is for")]

use std::{error::Error, time::Instant};

use engine::{Buffers, Engine, Inputs, Live, Now, Outputs, Processor, Renderer, Start, compile};
use timing::{
    AcceptedPlan, Connection, Graph, Latency, Limits, Node, NodeId, Nudge, Port, Quarters,
    RenderFrame, Tempo, TempoMap,
};

const BLOCK: u32 = 128;

struct Mix;

impl Processor for Mix {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let out = outputs.audio(0);
        out.fill([0.5; 2]);
        for input in 0..inputs.count() {
            for (o, i) in out.iter_mut().zip(inputs.audio(input)) {
                *o = [o[0] + i[0] * 0.5, o[1] + i[1] * 0.5];
            }
        }
    }
}

fn graph(nodes: impl Iterator<Item = (u32, Vec<u32>)>) -> Graph {
    let hear = |node| Connection {
        from: Port {
            node: NodeId::new(node),
            output: 0,
        },
        transfer: Latency::ZERO,
    };
    let node = |(latency, hears): (u32, Vec<u32>)| Node {
        waits: Latency::ZERO,
        inputs: hears.into_iter().map(hear).collect(),
        outputs: vec![Latency::new(latency)],
        nudge: Nudge::default(),
    };
    Graph {
        nodes: nodes.map(node).collect(),
    }
}

fn time(name: &str, engine: &mut dyn Engine) -> Result<(), Box<dyn Error>> {
    let mut spent = vec![];
    for _ in 0..3_000 {
        let began = Instant::now();
        engine.render(BLOCK)?;
        spent.push(began.elapsed().as_secs_f64());
    }
    spent.drain(..300);
    spent.sort_by(f64::total_cmp);
    let share = |thousandth: usize| {
        spent[(spent.len() - 1) * thousandth / 1_000] * 48_000.0 / f64::from(BLOCK) * 100.0
    };
    println!(
        "  {name:<10} median {:4.1}%   99.9% {:4.1}%",
        share(500),
        share(999)
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let into_one = |latency: fn(u32) -> u32| {
        let sources = (0..999).map(move |n| (latency(n), vec![]));
        sources.chain([(0, (0..999).collect())])
    };
    for (name, graph) in [
        (
            "a chain of 1,000",
            graph((0..1_000).map(|n: u32| (0, n.checked_sub(1).into_iter().collect()))),
        ),
        ("999 into one", graph(into_one(|_| 0))),
        (
            "999 into one, each padded differently",
            graph(into_one(|n| n * 6)),
        ),
    ] {
        println!("{name}, as a share of the time there is");
        let limits = Limits {
            nodes: 1_000,
            connections: 1_000,
            latency: Latency::new(1 << 16),
            held: 1 << 32,
        };
        let plan = AcceptedPlan::check(graph.clone(), compile(&graph)?, limits)?;
        let tempo = Tempo::new(48_000, 174, 1).ok_or("a real tempo")?;
        let start = Start {
            first: RenderFrame::new(0),
            pre_roll: 0,
            from: Quarters::ZERO,
            looping: None,
            pulse: TempoMap::steady(tempo)?.into(),
        };
        let buffers = Buffers {
            block: BLOCK,
            events: 16,
            passes: 4,
        };
        let mixes = || {
            graph
                .nodes
                .iter()
                .map(|_| Box::new(Mix) as Box<dyn Processor>)
                .collect()
        };
        time(
            "reference",
            &mut Renderer::new(plan.clone(), mixes(), &start, buffers)?,
        )?;
        time("live", &mut Live::new(plan, mixes(), &start, buffers)?)?;
    }
    Ok(())
}
