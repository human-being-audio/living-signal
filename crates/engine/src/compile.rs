use std::{error::Error, fmt};

use timing::{Graph, Latency, NodeId, NodePlan, OutOfRange, Plan};

/// Why a graph has no plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompileError {
    /// These nodes feed each other: each feeds the next, and the last feeds the first.
    Feedback(Vec<NodeId>),
    UnknownPort {
        node: NodeId,
        input: usize,
    },
    OutOfRange,
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Feedback(path) => {
                f.write_str("feedback without a delay through nodes")?;
                path.iter()
                    .try_for_each(|node| write!(f, " {}", node.get()))
            }
            Self::UnknownPort { node, input } => {
                write!(f, "node {} input {input} comes from nowhere", node.get())
            }
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl Error for CompileError {}

impl From<OutOfRange> for CompileError {
    fn from(OutOfRange: OutOfRange) -> Self {
        Self::OutOfRange
    }
}

/// Order the nodes and work out the least padding that keeps every input in time.
///
/// # Errors
/// The graph has feedback, a loose connection, or latency that does not fit.
pub fn compile(graph: &Graph) -> Result<Plan, CompileError> {
    in_order(graph, order(graph)?)
}

/// Wait until each processor is needed on its longest way to the speakers.
/// Other sinks, such as export taps, have no say. The graph keeps the waits
/// so that the checker can verify the plan independently.
///
/// # Errors
/// As for [`compile`], or the speakers are missing.
pub fn compile_for(graph: &mut Graph, speakers: NodeId) -> Result<Plan, CompileError> {
    let order = order(graph)?;
    let mut left = vec![None; graph.nodes.len()];
    *left.get_mut(speakers.index()).ok_or(OutOfRange)? = Some(Latency::ZERO);
    let mut total = Latency::ZERO;
    for &node in order.iter().rev() {
        let Some(after) = left[node.index()] else {
            continue;
        };
        let wiring = &graph.nodes[node.index()];
        total = total.max(wiring.waits.plus(after)?);
        for input in &wiring.inputs {
            let own = graph.own_latency(input.from).ok_or(OutOfRange)?;
            let way = own.plus(input.transfer)?.plus(after)?;
            let found = &mut left[input.from.node.index()];
            *found = (*found).max(Some(way));
        }
    }
    for (node, after) in graph.nodes.iter_mut().zip(left) {
        if let Some(after) = after {
            node.waits = total.minus(after).ok_or(OutOfRange)?;
        }
    }
    in_order(graph, order)
}

fn in_order(graph: &Graph, order: Vec<NodeId>) -> Result<Plan, CompileError> {
    let mut nodes = vec![NodePlan::default(); graph.nodes.len()];
    for node in &order {
        let wiring = &graph.nodes[node.index()];
        let mut arrivals = Vec::with_capacity(wiring.inputs.len());
        for (input, connection) in wiring.inputs.iter().enumerate() {
            let own = graph.own_latency(connection.from);
            let own = own.ok_or(CompileError::UnknownPort { node: *node, input })?;
            let behind = nodes[connection.from.node.index()].input_latency;
            arrivals.push(behind.plus(own)?.plus(connection.transfer)?);
        }
        let input_latency = arrivals.iter().copied().fold(wiring.waits, Latency::max);
        let pad = |arrival| {
            input_latency
                .minus(arrival)
                .expect("nothing arrives after the latest")
        };
        nodes[node.index()] = NodePlan {
            input_latency,
            pads: arrivals.into_iter().map(pad).collect(),
            outputs: wiring
                .outputs
                .iter()
                .map(|&own| input_latency.plus(own))
                .collect::<Result<_, _>>()?,
        };
    }
    Ok(Plan { order, nodes })
}

#[derive(Clone, Copy, PartialEq)]
enum Visit {
    New,
    Open,
    Done,
}

/// Every node after the ones it hears. The walk keeps its own stack, so a long
/// chain cannot overflow the thread's.
fn order(graph: &Graph) -> Result<Vec<NodeId>, CompileError> {
    let count = u32::try_from(graph.nodes.len()).map_err(|_| OutOfRange)?;
    let mut order = Vec::with_capacity(graph.nodes.len());
    let mut visits = vec![Visit::New; graph.nodes.len()];
    let mut open: Vec<(NodeId, usize)> = vec![];
    for root in (0..count).map(NodeId::new) {
        if visits[root.index()] == Visit::New {
            visits[root.index()] = Visit::Open;
            open.push((root, 0));
        }
        while let Some((node, next)) = open.last_mut() {
            let (node, input) = (*node, *next);
            let Some(connection) = graph.nodes[node.index()].inputs.get(input) else {
                visits[node.index()] = Visit::Done;
                order.push(node);
                open.pop();
                continue;
            };
            *next += 1;
            let from = connection.from;
            if graph.own_latency(from).is_none() {
                return Err(CompileError::UnknownPort { node, input });
            }
            match visits[from.node.index()] {
                Visit::Done => {}
                Visit::New => {
                    visits[from.node.index()] = Visit::Open;
                    open.push((from.node, 0));
                }
                Visit::Open => {
                    let path = open.iter().rev().map(|&(node, _)| node);
                    let mut path: Vec<_> = path.take_while(|&node| node != from.node).collect();
                    path.push(from.node);
                    return Err(CompileError::Feedback(path));
                }
            }
        }
    }
    Ok(order)
}
