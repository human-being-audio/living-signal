use std::{error::Error, fmt};

use crate::{Graph, Latency, NodeId, OutOfRange};

/// A claim about how to run a graph. It counts for nothing until
/// [`AcceptedPlan::check`] agrees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Every node once, each after the nodes it hears.
    pub order: Vec<NodeId>,
    /// One entry per node, in the graph's order.
    pub nodes: Vec<NodePlan>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodePlan {
    /// How far behind the source the node's inputs are.
    pub input_latency: Latency,
    /// The wait added to each input so that all of them agree.
    pub pads: Vec<Latency>,
    /// How far behind the source each output is.
    pub outputs: Vec<Latency>,
}

/// The largest plan the engine agrees to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub nodes: usize,
    pub connections: usize,
    /// The furthest any input or output may fall behind the source.
    pub latency: Latency,
    /// Frames waiting on connections, summed over all of them.
    pub held: u64,
}

/// Why a plan may not run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    WrongShape,
    NotAnOrder,
    RunsTooEarly { node: NodeId, input: usize },
    UnknownPort { node: NodeId, input: usize },
    Misaligned { node: NodeId, input: usize },
    BeforeFloor { node: NodeId },
    Overpadded { node: NodeId },
    WrongOutput { node: NodeId, output: usize },
    TooLate { node: NodeId },
    TooBig,
    OutOfRange,
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::WrongShape => f.write_str("the plan does not cover the graph"),
            Self::NotAnOrder => f.write_str("the order does not run every node exactly once"),
            Self::RunsTooEarly { node, input } => {
                write!(f, "node {} runs before its input {input}", node.get())
            }
            Self::UnknownPort { node, input } => {
                write!(f, "node {} input {input} comes from nowhere", node.get())
            }
            Self::Misaligned { node, input } => {
                write!(f, "node {} input {input} is out of time", node.get())
            }
            Self::BeforeFloor { node } => {
                write!(f, "node {} runs before its wait is over", node.get())
            }
            Self::Overpadded { node } => {
                write!(f, "node {} waits longer than it needs to", node.get())
            }
            Self::WrongOutput { node, output } => {
                write!(
                    f,
                    "node {} output {output} misstates its latency",
                    node.get()
                )
            }
            Self::TooLate { node } => write!(f, "node {} is over the latency limit", node.get()),
            Self::TooBig => f.write_str("the plan is over a size limit"),
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl Error for Rejection {}

impl From<OutOfRange> for Rejection {
    fn from(OutOfRange: OutOfRange) -> Self {
        Self::OutOfRange
    }
}

/// A plan that has been checked against its graph. Nothing else can be rendered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcceptedPlan {
    graph: Graph,
    plan: Plan,
}

impl AcceptedPlan {
    /// Check every equation in the contract, without knowing how the plan was made.
    ///
    /// # Errors
    /// The first rule the plan breaks.
    pub fn check(graph: Graph, plan: Plan, limits: Limits) -> Result<Self, Rejection> {
        check_size(&graph, &plan, limits)?;
        let turns = turns(&plan)?;
        for &node in &plan.order {
            check_node(&graph, &plan, &turns, node, limits.latency)?;
        }
        Ok(Self { graph, plan })
    }

    #[must_use]
    pub const fn graph(&self) -> &Graph {
        &self.graph
    }

    #[must_use]
    pub const fn plan(&self) -> &Plan {
        &self.plan
    }

    /// How long something entering at `from` takes to be heard by `heard_at`.
    /// `None` if that node is not later, or either does not exist.
    #[must_use]
    pub fn lead(&self, from: NodeId, heard_at: NodeId) -> Option<Latency> {
        let behind = |node: NodeId| Some(self.plan.nodes.get(node.index())?.input_latency);
        behind(heard_at)?.minus(behind(from)?)
    }
}

fn check_size(graph: &Graph, plan: &Plan, limits: Limits) -> Result<(), Rejection> {
    let covered = plan.order.len() == graph.nodes.len()
        && plan.nodes.len() == graph.nodes.len()
        && graph.nodes.iter().zip(&plan.nodes).all(|(node, planned)| {
            node.inputs.len() == planned.pads.len() && node.outputs.len() == planned.outputs.len()
        });
    if !covered {
        return Err(Rejection::WrongShape);
    }
    let connections = graph
        .nodes
        .iter()
        .map(|node| node.inputs.len())
        .sum::<usize>();
    let pads = plan.nodes.iter().flat_map(|node| &node.pads);
    let routes = graph
        .nodes
        .iter()
        .flat_map(|node| &node.inputs)
        .map(|route| &route.transfer);
    let held = pads
        .chain(routes)
        .map(|wait| u64::from(wait.get()))
        .sum::<u64>();
    let fits = graph.nodes.len() <= limits.nodes
        && connections <= limits.connections
        && held <= limits.held;
    if fits { Ok(()) } else { Err(Rejection::TooBig) }
}

/// When each node runs.
fn turns(plan: &Plan) -> Result<Vec<usize>, Rejection> {
    let mut turns = vec![None; plan.nodes.len()];
    for (turn, node) in plan.order.iter().enumerate() {
        match turns.get_mut(node.index()) {
            Some(slot @ None) => *slot = Some(turn),
            _ => return Err(Rejection::NotAnOrder),
        }
    }
    turns
        .into_iter()
        .collect::<Option<_>>()
        .ok_or(Rejection::NotAnOrder)
}

fn check_node(
    graph: &Graph,
    plan: &Plan,
    turns: &[usize],
    node: NodeId,
    limit: Latency,
) -> Result<(), Rejection> {
    let (wiring, planned) = (&graph.nodes[node.index()], &plan.nodes[node.index()]);
    if planned.input_latency < wiring.waits {
        return Err(Rejection::BeforeFloor { node });
    }
    let mut exact = planned.input_latency == wiring.waits;
    for (input, (connection, &pad)) in wiring.inputs.iter().zip(&planned.pads).enumerate() {
        let from = connection.from;
        if graph.own_latency(from).is_none() {
            return Err(Rejection::UnknownPort { node, input });
        }
        if turns[from.node.index()] >= turns[node.index()] {
            return Err(Rejection::RunsTooEarly { node, input });
        }
        let output = usize::try_from(from.output).map_err(|_| OutOfRange)?;
        let sent = plan.nodes[from.node.index()].outputs[output];
        if sent.plus(connection.transfer)?.plus(pad)? != planned.input_latency {
            return Err(Rejection::Misaligned { node, input });
        }
        exact |= pad == Latency::ZERO;
    }
    if !exact {
        return Err(Rejection::Overpadded { node });
    }
    for (output, (&own, &claimed)) in wiring.outputs.iter().zip(&planned.outputs).enumerate() {
        if planned.input_latency.plus(own)? != claimed {
            return Err(Rejection::WrongOutput { node, output });
        }
    }
    let latest = planned
        .outputs
        .iter()
        .fold(planned.input_latency, |a, &b| a.max(b));
    if latest > limit {
        Err(Rejection::TooLate { node })
    } else {
        Ok(())
    }
}
