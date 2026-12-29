use crate::{Latency, Nudge};

/// A node's place in [`Graph::nodes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u32);

impl NodeId {
    #[must_use]
    pub const fn new(node: u32) -> Self {
        Self(node)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// One output of one node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Port {
    pub node: NodeId,
    pub output: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Connection {
    pub from: Port,
    /// Technical latency of the route itself.
    pub transfer: Latency,
}

/// A processor as timing sees it. All its inputs represent the same moment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    /// The earliest the processor may run, even at a source with no inputs.
    pub waits: Latency,
    pub inputs: Vec<Connection>,
    /// The latency the processor adds, for each output. Notes and audio from
    /// one device can differ.
    pub outputs: Vec<Latency>,
    /// How its track is nudged, which moves the song position it works from.
    pub nudge: Nudge,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    pub nodes: Vec<Node>,
}

impl Graph {
    /// The latency an existing output adds.
    #[must_use]
    pub fn own_latency(&self, port: Port) -> Option<Latency> {
        let output = usize::try_from(port.output).ok()?;
        self.nodes
            .get(port.node.index())?
            .outputs
            .get(output)
            .copied()
    }
}
