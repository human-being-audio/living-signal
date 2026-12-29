//! From a plan to a graph that can be played.

use std::{
    collections::{BTreeSet, VecDeque},
    fmt,
    sync::{Arc, Mutex, OnceLock, atomic::AtomicU32},
};

use leyline::{Config, Description, NodeId as Id, RunOrder, When};
use timing::{AcceptedPlan, Latency, NodeId, OutOfRange, RenderFrame};

use super::{
    CHANNELS, Controls, Heard, Shared, Sound,
    node::{Kind, Node, State},
};
use crate::{
    course::Course,
    crew::{Job, Table},
    engine::{Buffers, PrepareError, Start},
    processor::{Eagerness, Processor},
    seat::{Seat, Turns, seats},
    wire::{Signal, Wire},
};

/// Builds the description of one plan.
struct Builder {
    graph: Description<Node>,
    extra: u128,
    connections: u32,
    buffers: Buffers,
    speakers: Option<NodeId>,
    first: RenderFrame,
    shared: Arc<Shared>,
}

/// A frame that Leyline counted, as we count it.
pub(super) fn ours(first: RenderFrame, frame: u64) -> Result<RenderFrame, OutOfRange> {
    let frame = i64::try_from(frame)
        .ok()
        .and_then(|frame| frame.checked_add(first.get()));
    frame.map(RenderFrame::new).ok_or(OutOfRange)
}

impl Builder {
    pub(super) fn node(
        &mut self,
        (id, node): (Id, NodeId),
        kind: Kind,
        ports: [usize; 2],
        latency: Latency,
        state: State,
    ) {
        let [inputs, outputs] = ports.map(|count| vec![CHANNELS; count].into());
        let state = Mutex::new(Some(state));
        let shared = self.shared.clone();
        let heard = matches!(kind, Kind::Device | Kind::End) && self.speakers == Some(node);
        let latency = latency.get();
        self.graph.add(
            id,
            Node {
                inputs,
                outputs,
                latency,
                kind,
                owner: node,
                heard,
                first: self.first,
                state,
                shared,
            },
        );
    }

    /// Put something on the way between two ports, and return where it ends.
    fn via(
        &mut self,
        (from, sender): (leyline::PortRef, NodeId),
        kind: Kind,
        wait: Latency,
    ) -> leyline::PortRef {
        let id = Id((1 << 64) + self.extra);
        self.extra += 1;
        let signal = || Signal::new(self.buffers.block, self.buffers.events.saturating_mul(2));
        let state = match kind {
            Kind::Route => State::Route {
                wire: Wire::new(wait, self.buffers.events),
                sent: signal(),
                heard: signal(),
            },
            Kind::Declared | Kind::Device | Kind::Begin | Kind::End => State::Declared,
        };
        self.node((id, sender), kind, [1, 1], wait, state);
        self.connect(from, id.port(0));
        id.port(0)
    }

    fn connect(&mut self, from: leyline::PortRef, to: leyline::PortRef) {
        self.graph.connect(from, to).connect_events(from, to);
        self.connections += 1;
    }
}

pub(super) fn build(
    plan: AcceptedPlan,
    processors: Vec<Box<dyn Processor>>,
    start: &Start,
    buffers: Buffers,
    speakers: Option<NodeId>,
) -> Result<(Controls, Sound, Arc<Table>), PrepareError> {
    let turns = Turns::new(&plan, (start, buffers), &processors)?;
    let seats = seats(&plan, processors, start, buffers, &turns)?;
    // In one block the song can fill its own allowance, every hand event
    // still in flight can arrive, and every key can go up when the song stops.
    // Leyline has twice the song allowance. The remote limit includes stops.
    let free =
        crate::halves::EVENTS.saturating_sub(buffers.events.saturating_add(crate::seat::ENDS));
    let hands = u32::try_from(free.min(buffers.events)).map_err(|_| PrepareError::NoRoom)?;
    let shared = Arc::new(Shared {
        hands: seats.iter().map(|_| AtomicU32::new(hands)).collect(),
        strict: speakers.is_none(),
        stopped: OnceLock::new(),
        silenced: OnceLock::new(),
        late: AtomicU32::new(0),
    });
    let ports = seats
        .iter()
        .flat_map(|seat| &seat.outputs)
        .map(Signal::room);
    let events = ports.max().unwrap_or(buffers.events).max(buffers.events);
    let mut builder = Builder {
        graph: Description::new(),
        extra: 0,
        connections: 0,
        buffers: Buffers { events, ..buffers },
        speakers,
        first: start.first,
        shared: shared.clone(),
    };
    // A split engine runs on the audio callback. A job owns the only copy of
    // its processor until it returns, so only offline renders can use jobs.
    // Use this same choice for ordering, wiring and delivering events.
    let heavy: Box<[bool]> = seats
        .iter()
        .map(|seat| speakers.is_none() && seat.is_heavy())
        .collect();
    let table = describe(&mut builder, &plan, seats, &heavy)?;

    let sample_rate = start.pulse.tempo.sample_rate();
    let config = config(&builder, &plan, sample_rate, buffers)?;
    let (mut control, audio) = leyline::new(config).map_err(refused)?;
    let info = control
        .publish(builder.graph, When::AtFrame(0))
        .map_err(refused)?;
    let total = Latency::new(info.latency);
    for (node, planned) in (0..).map(NodeId::new).zip(&plan.plan().nodes) {
        let left = total
            .minus(planned.input_latency)
            .map(|left| u64::from(left.get()));
        if left.is_none() || control.lead(entry(node, &heavy)) != left {
            return Err(PrepareError::OutOfTime { node });
        }
    }
    let waiting = plan
        .graph()
        .nodes
        .iter()
        .map(|_| VecDeque::with_capacity(buffers.events));
    let (stop, rest) = (Arc::clone(&turns.stop), Arc::clone(&turns.rest));
    let heard = speakers.map(|speakers| {
        let planned = plan.plan().nodes.get(speakers.index());
        let behind = planned.ok_or(PrepareError::OutOfRange)?.input_latency;
        Ok::<_, PrepareError>(Heard {
            course: Course::new(start, buffers, &turns)?,
            behind,
            pre_roll: start.pre_roll,
        })
    });
    let heard = heard.transpose()?;
    let controls = Controls {
        control,
        total,
        waiting: waiting.collect(),
        buffers,
        first: start.first,
        shared: shared.clone(),
        plan,
        turns,
        is_stopping: false,
        heavy,
    };
    Ok((
        controls,
        Sound {
            audio,
            longest_block: buffers.block as usize,
            sides: [(); 2].map(|()| vec![0.0; buffers.block as usize].into()),
            first: start.first,
            heard,
            last: [start.first; 2],
            stop,
            rest,
            sent: 0,
            shared,
        },
        table,
    ))
}

fn id(node: NodeId) -> Id {
    Id(node.get().into())
}

/// The node of Leyline's that takes in what a node of ours hears. A heavy one has
/// a second one for it.
pub(super) fn entry(node: NodeId, heavy: &[bool]) -> Id {
    if heavy.get(node.index()) == Some(&true) {
        begin(node)
    } else {
        id(node)
    }
}

/// The first half of a heavy node.
fn begin(node: NodeId) -> Id {
    Id((2 << 64) + u128::from(node.get()))
}

fn refused(error: impl fmt::Display) -> PrepareError {
    PrepareError::Refused(error.to_string())
}

fn describe(
    builder: &mut Builder,
    plan: &AcceptedPlan,
    seats: Vec<Seat>,
    heavy: &[bool],
) -> Result<Arc<Table>, PrepareError> {
    let nodes = &plan.graph().nodes;
    let mut heard_by_someone = vec![false; nodes.len()];
    for connection in nodes.iter().flat_map(|node| &node.inputs) {
        heard_by_someone[connection.from.node.index()] = true;
    }
    let shortest = |node: &timing::Node| node.outputs.iter().min().copied().unwrap_or_default();
    let steps = order(plan, &seats, heavy);
    let (mut jobs, mut numbers) = (vec![], vec![None; seats.len()]);
    let mut light = vec![];
    for ((seat, number), &is_heavy) in seats.into_iter().zip(&mut numbers).zip(heavy) {
        if is_heavy {
            *number = Some(jobs.len());
            jobs.push(Job::new(seat));
            light.push(None);
        } else {
            light.push(Some(seat));
        }
    }
    let table = Arc::new(Table::new(jobs));
    // Leyline runs them in the order that they are described in.
    for step in steps {
        let place = step.place();
        let node = &nodes[place];
        let n = NodeId::new(u32::try_from(place).map_err(|_| PrepareError::OutOfRange)?);
        let outputs = node.outputs.len() + usize::from(!heard_by_someone[place]);
        // Leyline also works out arrival times. Where a wait sets the time,
        // give it a silent source with just that latency on a spare audio
        // port. Leave the event ports (including scheduled sends) alone.
        let needs_wait =
            node.waits != Latency::ZERO && !plan.plan().nodes[place].pads.contains(&Latency::ZERO);
        let inputs = node.inputs.len() + usize::from(needs_wait);
        let job = || numbers[place].ok_or(PrepareError::NoRoom);
        // Whatever is on the way comes before the node that it leads to.
        let mut sources = vec![];
        if !matches!(step, Step::End(_)) {
            for connection in &node.inputs {
                sources.push(source(builder, nodes, connection, shortest)?);
            }
        }
        let wait = (needs_wait && !matches!(step, Step::End(_))).then(|| {
            let silent = Id((3 << 64) + u128::from(n.get()));
            builder.node(
                (silent, n),
                Kind::Declared,
                [0, 1],
                node.waits,
                State::Silence,
            );
            silent
        });
        let end = id(n);
        let entry = match step {
            Step::Whole(_) => {
                let seat = light[place].take().ok_or(PrepareError::NoRoom)?;
                let state = State::Device(Box::new(seat));
                builder.node(
                    (end, n),
                    Kind::Device,
                    [inputs, outputs],
                    shortest(node),
                    state,
                );
                end
            }
            Step::Begin(_) => {
                let state = State::Begin(job()?, Arc::clone(&table));
                let begin = begin(n);
                builder.node((begin, n), Kind::Begin, [inputs, 1], Latency::ZERO, state);
                begin
            }
            Step::End(_) => {
                let state = State::End(job()?, Arc::clone(&table));
                builder.node((end, n), Kind::End, [1, outputs], shortest(node), state);
                // There is nothing on this wire. It only says what comes first.
                builder.connect(begin(n).port(0), end.port(0));
                end
            }
        };
        if !matches!(step, Step::End(_)) {
            for (input, from) in sources.into_iter().enumerate() {
                builder.connect(from, entry.port(port(input)?));
            }
            let spare = entry.port(port(node.inputs.len())?);
            if let Some(silent) = wait {
                builder.graph.connect(silent.port(0), spare);
                builder.connections += 1;
            }
            builder.graph.connect_sends(spare);
        }
        if !matches!(step, Step::Begin(_)) && outputs > node.outputs.len() {
            builder
                .graph
                .connect_output(end.port(port(node.outputs.len())?), 0);
        }
    }
    Ok(table)
}

/// Where a connection starts, after whatever has to be put on the way.
fn source(
    builder: &mut Builder,
    nodes: &[timing::Node],
    connection: &timing::Connection,
    shortest: impl Fn(&timing::Node) -> Latency,
) -> Result<leyline::PortRef, PrepareError> {
    let sender = &nodes[connection.from.node.index()];
    let output = connection.from.output as usize;
    let mut from = id(connection.from.node).port(port(output)?);
    let more = sender.outputs[output].minus(shortest(sender));
    let more = more.ok_or(OutOfRange)?;
    if more > Latency::ZERO {
        from = builder.via((from, connection.from.node), Kind::Declared, more);
    }
    if connection.transfer > Latency::ZERO {
        let sender = connection.from.node;
        from = builder.via((from, sender), Kind::Route, connection.transfer);
    }
    Ok(from)
}

/// One node of Leyline's that has to be run.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Whole(usize),
    Begin(usize),
    End(usize),
}

impl Step {
    const fn place(self) -> usize {
        match self {
            Self::Whole(place) | Self::Begin(place) | Self::End(place) => place,
        }
    }
}

/// The order in which the devices run. Each comes after those that it hears, and
/// of those that could be next, the most eager is. A heavy device begins as soon
/// as it can and ends as late as it can, so that many are under way at once.
///
/// Of two that have to be waited for, the one with fewer waits before it is
/// first. Otherwise one chain would be followed to its end, waiting each time,
/// while nobody works on the others.
fn order(plan: &AcceptedPlan, seats: &[Seat], heavy: &[bool]) -> Vec<Step> {
    let nodes = &plan.graph().nodes;
    let mut waits_for: Vec<_> = nodes.iter().map(|node| node.inputs.len()).collect();
    let mut heard_by = vec![vec![]; nodes.len()];
    for (place, node) in nodes.iter().enumerate() {
        for connection in &node.inputs {
            heard_by[connection.from.node.index()].push(place);
        }
    }
    let is_waited_for = |place: usize| heavy[place] || seats[place].eagerness() == Eagerness::Last;
    let first = |place: usize, waits: usize| {
        if heavy[place] {
            (Eagerness::First, waits, Step::Begin(place))
        } else {
            (seats[place].eagerness(), waits, Step::Whole(place))
        }
    };
    // How many waits come before each, on the way with the most of them.
    let mut waits = vec![0; nodes.len()];
    let ready = (0..nodes.len()).filter(|&place| waits_for[place] == 0);
    let mut ready: BTreeSet<_> = ready.map(|place| first(place, 0)).collect();
    let mut order = vec![];
    while let Some((_, before, step)) = ready.pop_first() {
        order.push(step);
        let place = step.place();
        if let Step::Begin(_) = step {
            ready.insert((Eagerness::Last, before, Step::End(place)));
            continue;
        }
        for &next in &heard_by[place] {
            waits[next] = waits[next].max(before + usize::from(is_waited_for(place)));
            waits_for[next] -= 1;
            if waits_for[next] == 0 {
                ready.insert(first(next, waits[next]));
            }
        }
    }
    order
}

pub(super) fn port(index: usize) -> Result<u16, PrepareError> {
    u16::try_from(index).map_err(|_| PrepareError::OutOfRange)
}

fn config(
    builder: &Builder,
    plan: &AcceptedPlan,
    sample_rate: u32,
    buffers: Buffers,
) -> Result<Config, PrepareError> {
    let count = |count: usize| u32::try_from(count).map_err(|_| PrepareError::OutOfRange);
    let nodes = &plan.graph().nodes;
    let planned = plan.plan().nodes.iter();
    let longest = planned.flat_map(|node| node.outputs.iter().chain([&node.input_latency]));
    let longest = longest.max().copied().unwrap_or_default().get().max(1);
    let widest = nodes
        .iter()
        .map(|node| (node.inputs.len() + 1).max(node.outputs.len()) + 1)
        .max();
    let widest = port(widest.unwrap_or(1))?;
    let (events, connections) = (count(buffers.events.max(1))?, builder.connections.max(1));
    let node_count = count(builder.graph.node_count().max(1))?;
    // Everything that waits, for a few blocks to come.
    let scheduled = count(nodes.len())?.saturating_mul(events).saturating_mul(4);
    let scheduled = scheduled.clamp(1, 1 << 16);

    let mut config = Config::new(sample_rate, buffers.block);
    config.run_order = RunOrder::Description;
    config.max_nodes = node_count;
    // Nodes at the end of the graph are connected to the output as well.
    config.max_connections = connections.saturating_add(node_count);
    config.max_delay_frames = longest;
    config.max_delay_lines = config.max_connections;
    let line = u64::from(longest.saturating_add(buffers.block)).next_power_of_two() * 4;
    let lines = u64::from(config.max_connections) * u64::from(CHANNELS);
    config.max_delay_bytes = line * 2 * lines;
    config.input_channels = 0;
    config.output_channels = CHANNELS;
    config.max_ports_per_node = widest;
    config.max_channels_per_port = CHANNELS;
    config.max_params_per_node = 0;
    config.max_event_ports_per_node = widest;
    config.max_event_connections = connections.saturating_add(node_count);
    let events = count(builder.buffers.events.max(1))?;
    config.max_events_per_output = events;
    config.max_events_per_input = events.saturating_mul(2);
    config.delayed_events_per_connection = events;
    config.max_event_delay_bytes =
        u64::from(events) * 128 * u64::from(config.max_event_connections);
    config.timed_send_capacity = scheduled;
    config.send_queue_len = scheduled;
    // A fade would change samples that the contract says are exact.
    config.fade_frames = 0;
    config.fade_first_plan = false;
    Ok(config)
}
