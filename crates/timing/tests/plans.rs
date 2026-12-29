use timing::{
    AcceptedPlan, Connection, Graph, Latency, Limits, Node, NodeId, NodePlan, Nudge, Plan, Port,
    Rejection,
};

const ROOMY: Limits = Limits {
    nodes: 16,
    connections: 16,
    latency: Latency::new(10_000),
    held: 10_000,
};

fn latencies(frames: &[u32]) -> Vec<Latency> {
    frames.iter().copied().map(Latency::new).collect()
}

fn node(inputs: &[(u32, u32, u32)], outputs: &[u32]) -> Node {
    let connect = |&(node, output, transfer)| Connection {
        from: Port {
            node: NodeId::new(node),
            output,
        },
        transfer: Latency::new(transfer),
    };
    Node {
        waits: Latency::ZERO,
        inputs: inputs.iter().map(connect).collect(),
        outputs: latencies(outputs),
        nudge: Nudge::default(),
    }
}

fn planned(input_latency: u32, pads: &[u32], outputs: &[u32]) -> NodePlan {
    NodePlan {
        input_latency: Latency::new(input_latency),
        pads: latencies(pads),
        outputs: latencies(outputs),
    }
}

/// A source feeds a join twice: through 257 frames of latency, and directly
/// with 3 frames of transfer.
fn graph() -> Graph {
    Graph {
        nodes: vec![
            node(&[], &[0]),
            node(&[(0, 0, 0)], &[257]),
            node(&[(1, 0, 0), (0, 0, 3)], &[31, 0]),
        ],
    }
}

fn plan() -> Plan {
    Plan {
        order: [0, 1, 2].map(NodeId::new).to_vec(),
        nodes: vec![
            planned(0, &[], &[0]),
            planned(0, &[0], &[257]),
            planned(257, &[0, 254], &[288, 257]),
        ],
    }
}

fn rejected(change: impl FnOnce(&mut Plan)) -> Rejection {
    let mut plan = plan();
    change(&mut plan);
    AcceptedPlan::check(graph(), plan, ROOMY).expect_err("the plan was broken")
}

#[test]
fn an_aligned_plan_is_accepted_unchanged() {
    let accepted = AcceptedPlan::check(graph(), plan(), ROOMY).unwrap();
    assert_eq!((accepted.graph(), accepted.plan()), (&graph(), &plan()));
}

#[test]
fn padding_that_is_one_frame_off_is_misaligned() {
    let join = NodeId::new(2);
    let off = |frames| rejected(|plan| plan.nodes[2].pads[1] = Latency::new(frames));
    assert_eq!(
        off(253),
        Rejection::Misaligned {
            node: join,
            input: 1
        }
    );
    assert_eq!(
        off(255),
        Rejection::Misaligned {
            node: join,
            input: 1
        }
    );
}

#[test]
fn aligned_but_later_than_necessary_is_refused() {
    let late = rejected(|plan| plan.nodes[2] = planned(258, &[1, 255], &[289, 258]));
    assert_eq!(
        late,
        Rejection::Overpadded {
            node: NodeId::new(2)
        }
    );
    let source = rejected(|plan| plan.nodes[0] = planned(1, &[], &[1]));
    assert_eq!(
        source,
        Rejection::Overpadded {
            node: NodeId::new(0)
        }
    );
}

#[test]
fn an_output_carries_its_input_latency_plus_its_own() {
    let wrong = rejected(|plan| plan.nodes[2].outputs[1] = Latency::new(288));
    assert_eq!(
        wrong,
        Rejection::WrongOutput {
            node: NodeId::new(2),
            output: 1
        }
    );
}

#[test]
fn a_node_runs_once_and_after_everything_it_hears() {
    let order = |order: &[u32]| {
        rejected(|plan| plan.order = order.iter().copied().map(NodeId::new).collect())
    };
    let early = Rejection::RunsTooEarly {
        node: NodeId::new(1),
        input: 0,
    };
    assert_eq!(order(&[1, 0, 2]), early);
    assert_eq!(order(&[0, 1, 1]), Rejection::NotAnOrder);
    assert_eq!(order(&[0, 1, 3]), Rejection::NotAnOrder);
    assert_eq!(order(&[0, 1]), Rejection::WrongShape);
}

#[test]
fn a_plan_has_to_cover_the_whole_graph() {
    assert_eq!(
        rejected(|plan| plan.nodes.truncate(1)),
        Rejection::WrongShape
    );
    assert_eq!(
        rejected(|plan| plan.nodes[2].pads.truncate(1)),
        Rejection::WrongShape
    );
    assert_eq!(
        rejected(|plan| plan.nodes[2].outputs.truncate(1)),
        Rejection::WrongShape
    );
}

#[test]
fn a_connection_has_to_come_from_a_real_output() {
    for (from, output) in [(7, 0), (1, 1)] {
        let mut graph = graph();
        graph.nodes[2].inputs[0].from = Port {
            node: NodeId::new(from),
            output,
        };
        let refused = AcceptedPlan::check(graph, plan(), ROOMY).unwrap_err();
        assert_eq!(
            refused,
            Rejection::UnknownPort {
                node: NodeId::new(2),
                input: 0
            }
        );
    }
}

#[test]
fn a_plan_over_any_limit_is_refused_and_one_at_the_limit_is_not() {
    let exact = Limits {
        nodes: 3,
        connections: 3,
        latency: Latency::new(288),
        held: 257,
    };
    let check = |limits| AcceptedPlan::check(graph(), plan(), limits).map(|_| ());
    assert_eq!(check(exact), Ok(()));
    assert_eq!(check(Limits { nodes: 2, ..exact }), Err(Rejection::TooBig));
    assert_eq!(
        check(Limits {
            connections: 2,
            ..exact
        }),
        Err(Rejection::TooBig)
    );
    assert_eq!(check(Limits { held: 256, ..exact }), Err(Rejection::TooBig));
    let late = Rejection::TooLate {
        node: NodeId::new(2),
    };
    assert_eq!(
        check(Limits {
            latency: Latency::new(287),
            ..exact
        }),
        Err(late)
    );
}

#[test]
fn latency_that_overflows_is_refused() {
    let endless = Limits {
        latency: Latency::new(u32::MAX),
        held: u64::MAX,
        ..ROOMY
    };
    let mut graph = graph();
    graph.nodes[2].inputs[1].transfer = Latency::new(u32::MAX);
    graph.nodes[0].outputs[0] = Latency::new(1);
    let mut plan = plan();
    plan.nodes[0].outputs[0] = Latency::new(1);
    plan.nodes[1] = planned(1, &[0], &[258]);
    plan.nodes[2] = planned(258, &[0, 0], &[289, 258]);
    assert_eq!(
        AcceptedPlan::check(graph, plan, endless).unwrap_err(),
        Rejection::OutOfRange
    );
}

#[test]
fn a_rejection_names_the_node_people_can_look_up() {
    assert_eq!(NodeId::new(7).get(), 7);
    let refused = rejected(|plan| plan.nodes[2].pads[1] = Latency::ZERO);
    assert_eq!(refused.to_string(), "node 2 input 1 is out of time");
}

#[test]
fn the_lead_is_what_is_left_before_the_sound_is_heard() {
    let accepted = AcceptedPlan::check(graph(), plan(), ROOMY).unwrap();
    let lead = |from, heard| accepted.lead(NodeId::new(from), NodeId::new(heard));
    assert_eq!(lead(0, 2), Some(Latency::new(257)));
    assert_eq!(lead(2, 2), Some(Latency::ZERO));
    assert_eq!(lead(2, 0), None, "the source is heard before the join");
    assert_eq!(lead(0, 9), None);
}

#[test]
fn a_wait_is_an_exact_floor_even_when_an_input_has_no_padding() {
    let mut graph = graph();
    graph.nodes[2].waits = Latency::new(258);
    let check = |join| {
        let mut plan = plan();
        plan.nodes[2] = join;
        AcceptedPlan::check(graph.clone(), plan, ROOMY)
    };
    check(planned(258, &[1, 255], &[289, 258])).unwrap();
    let node = NodeId::new(2);
    assert_eq!(
        check(planned(257, &[0, 254], &[288, 257])).unwrap_err(),
        Rejection::BeforeFloor { node }
    );
    assert_eq!(
        check(planned(259, &[2, 256], &[290, 259])).unwrap_err(),
        Rejection::Overpadded { node }
    );
}
