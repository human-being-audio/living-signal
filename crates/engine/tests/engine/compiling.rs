use engine::{CompileError, compile};
use timing::{AcceptedPlan, Connection, Graph, Latency, Limits, Node, NodeId, Plan};

use crate::support::{Dice, node, random_graph, routes};

pub(crate) const ROOMY: Limits = Limits {
    nodes: 64,
    connections: 512,
    latency: Latency::new(1 << 20),
    held: 1 << 30,
};

fn pads(plan: &Plan, node: usize) -> Vec<u32> {
    plan.nodes[node].pads.iter().map(|pad| pad.get()).collect()
}

#[test]
fn the_dry_arm_is_padded_to_match_the_late_one() {
    let nodes = vec![
        node(&[], &[0]),
        node(&[(0, 0, 0)], &[257]),
        node(&[(1, 0, 0), (0, 0, 0)], &[0]),
    ];
    let plan = compile(&Graph { nodes }).unwrap();
    assert_eq!(pads(&plan, 2), [0, 257]);
    assert_eq!(plan.nodes[2].input_latency, Latency::new(257));
}

#[test]
fn notes_and_audio_from_one_device_can_have_different_latency() {
    let nodes = vec![
        node(&[], &[0]),
        node(&[(0, 0, 0)], &[512, 100]),
        node(&[(1, 0, 0), (1, 1, 0), (0, 0, 40)], &[0]),
    ];
    let plan = compile(&Graph { nodes }).unwrap();
    assert_eq!(pads(&plan, 2), [0, 412, 472]);
}

#[test]
fn nodes_can_be_listed_in_any_order() {
    let nodes = vec![
        node(&[(1, 0, 0)], &[0]),
        node(&[(2, 0, 0)], &[5]),
        node(&[], &[0]),
    ];
    let plan = compile(&Graph { nodes }).unwrap();
    assert_eq!(plan.order, [2, 1, 0].map(NodeId::new));
    assert_eq!(plan.nodes[0].input_latency, Latency::new(5));
}

#[test]
fn a_loop_in_the_wiring_is_refused_and_named() {
    let nodes = vec![
        node(&[], &[0]),
        node(&[(0, 0, 0), (3, 0, 0)], &[0]),
        node(&[(1, 0, 0)], &[0]),
        node(&[(2, 0, 0)], &[0]),
    ];
    let Err(CompileError::Feedback(path)) = compile(&Graph {
        nodes: nodes.clone(),
    }) else {
        panic!("feedback was accepted");
    };
    assert_eq!(path.len(), 3);
    for (from, to) in path.iter().zip(path.iter().cycle().skip(1)) {
        let feeds = |input: &Connection| input.from.node == *from;
        assert!(
            nodes[to.index()].inputs.iter().any(feeds),
            "{from:?} does not feed {to:?}"
        );
    }
    let itself = Graph {
        nodes: vec![node(&[(0, 0, 0)], &[0])],
    };
    assert_eq!(
        compile(&itself),
        Err(CompileError::Feedback(vec![NodeId::new(0)]))
    );
}

#[test]
fn a_connection_from_nowhere_is_refused() {
    for from in [(9, 0, 0), (0, 1, 0)] {
        let graph = Graph {
            nodes: vec![node(&[], &[0]), node(&[from], &[0])],
        };
        let refused = CompileError::UnknownPort {
            node: NodeId::new(1),
            input: 0,
        };
        assert_eq!(compile(&graph), Err(refused));
    }
}

#[test]
fn latency_that_overflows_is_refused() {
    let graph = Graph {
        nodes: vec![node(&[], &[u32::MAX]), node(&[(0, 0, 0)], &[1])],
    };
    assert_eq!(compile(&graph), Err(CompileError::OutOfRange));
}

#[test]
fn a_very_long_chain_does_not_exhaust_the_stack() {
    let chain = (1..100_000).map(|n| node(&[(n - 1, 0, 0)], &[1]));
    let nodes: Vec<_> = [node(&[], &[0])].into_iter().chain(chain).rev().collect();
    let last = u32::try_from(nodes.len()).unwrap() - 1;
    let flip = |mut node: Node| {
        for input in &mut node.inputs {
            input.from.node = NodeId::new(last - input.from.node.get());
        }
        node
    };
    let plan = compile(&Graph {
        nodes: nodes.into_iter().map(flip).collect(),
    })
    .unwrap();
    assert_eq!(plan.nodes[0].outputs[0], Latency::new(99_999));
}

#[test]
fn random_graphs_match_the_longest_route_and_pass_the_checker() {
    for seed in 1..=2_000 {
        let graph = random_graph(&mut Dice(seed));
        let plan = compile(&graph).unwrap();
        for (id, planned) in (0..).map(NodeId::new).zip(&plan.nodes) {
            let longest = routes(&graph, id).into_iter().max().unwrap_or(0);
            assert_eq!(planned.input_latency.get(), longest, "seed {seed}, {id:?}");
        }
        AcceptedPlan::check(graph, plan, ROOMY).unwrap_or_else(|e| panic!("seed {seed}: {e:?}"));
    }
}

#[test]
fn changing_any_single_number_in_a_plan_gets_it_refused() {
    let mut tried = 0;
    for seed in 1..=300 {
        let graph = random_graph(&mut Dice(seed));
        let good = compile(&graph).unwrap();
        let numbers = |plan: &mut Plan, change: Option<(usize, i64)>| {
            let mut count = 0;
            for node in &mut plan.nodes {
                let rest = node.pads.iter_mut().chain(&mut node.outputs);
                for number in [&mut node.input_latency].into_iter().chain(rest) {
                    if let Some((at, by)) = change
                        && at == count
                        && let Ok(changed) = u32::try_from(i64::from(number.get()) + by)
                    {
                        *number = Latency::new(changed);
                    }
                    count += 1;
                }
            }
            count
        };
        for (at, by) in (0..numbers(&mut good.clone(), None)).flat_map(|at| [(at, 1), (at, -1)]) {
            let mut bad = good.clone();
            numbers(&mut bad, Some((at, by)));
            if bad != good {
                tried += 1;
                let result = AcceptedPlan::check(graph.clone(), bad, ROOMY);
                assert!(
                    result.is_err(),
                    "seed {seed}: number {at} changed by {by} was accepted"
                );
            }
        }
    }
    assert!(tried > 5_000, "only {tried} broken plans were tried");
}

#[test]
fn only_a_slow_route_from_the_guitar_holds_it_up() {
    let mut graph = Graph {
        nodes: vec![
            node(&[], &[0]),
            node(&[], &[6192]),
            node(&[(0, 0, 0)], &[48]),
            node(&[(0, 0, 0), (1, 0, 0), (2, 0, 0)], &[]),
            node(&[(0, 0, 0)], &[]),
        ],
    };
    let plan = engine::compile_for(&mut graph, NodeId::new(3)).unwrap();
    assert_eq!(plan.nodes[0].input_latency.get(), 6144);
    assert_eq!(pads(&plan, 3), [48, 0, 0]);
    assert_eq!(pads(&plan, 4), [0]);
    AcceptedPlan::check(graph, plan, ROOMY).unwrap();
}

#[test]
fn waiting_until_needed_matches_every_route_to_the_speakers() {
    fn paths(graph: &Graph, at: NodeId, left: u32, longest: &mut [Option<u32>]) {
        let seen = &mut longest[at.index()];
        *seen = Some(seen.unwrap_or(0).max(left));
        for input in &graph.nodes[at.index()].inputs {
            let from = input.from;
            let own = graph.nodes[from.node.index()].outputs[from.output as usize].get();
            paths(graph, from.node, left + own + input.transfer.get(), longest);
        }
    }
    for seed in 1..=2_000 {
        let mut graph = random_graph(&mut Dice(seed));
        let speakers = NodeId::new(u32::try_from(graph.nodes.len() - 1).unwrap());
        let mut lengths = vec![None; graph.nodes.len()];
        paths(&graph, speakers, 0, &mut lengths);
        let total = lengths.iter().flatten().max().copied().unwrap();
        let plan = engine::compile_for(&mut graph, speakers).unwrap();
        for (id, length) in lengths.into_iter().enumerate() {
            if let Some(length) = length {
                assert_eq!(
                    plan.nodes[id].input_latency.get(),
                    total - length,
                    "seed {seed}, {id}"
                );
            }
        }
        AcceptedPlan::check(graph, plan, ROOMY).unwrap();
    }
}
