use std::sync::{Arc, LazyLock, Mutex};

use engine::{
    Buffers, Crew, Eagerness, Engine, Event, Frame, Inputs, Live, Now, Outputs, Payload,
    PrepareError, Processor, Renderer, Start, compile,
};
use timing::{
    AcceptedPlan, Connection, Graph, Latency, Loop, Node, NodeId, Nudge, Occurrence, Port,
    ProjectFrame, Pulse, Quarters, RenderFrame, Tempo, TempoMap,
};

use crate::compiling::ROOMY;

pub(crate) fn node(inputs: &[(u32, u32, u32)], outputs: &[u32]) -> Node {
    let connect = |&(node, output, transfer)| Connection {
        from: Port {
            node: NodeId::new(node),
            output,
        },
        transfer: Latency::new(transfer),
    };
    let outputs = outputs.iter().copied().map(Latency::new).collect();
    Node {
        waits: Latency::ZERO,
        inputs: inputs.iter().map(connect).collect(),
        outputs,
        nudge: Nudge::default(),
    }
}

/// A small deterministic generator, so a failure can be replayed from its seed.
pub(crate) struct Dice(pub(crate) u64);

impl Dice {
    pub(crate) fn below(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(sides)).expect("less than a u32")
    }
}

pub(crate) fn random_graph(dice: &mut Dice) -> Graph {
    let mut graph = Graph { nodes: vec![] };
    for n in 0..=dice.below(9) {
        let inputs: Vec<_> = (0..if n == 0 { 0 } else { dice.below(4) })
            .map(|_| {
                let from = dice.below(n);
                let outputs = u32::try_from(graph.nodes[from as usize].outputs.len());
                (
                    from,
                    dice.below(outputs.expect("few outputs")),
                    dice.below(3) * dice.below(50),
                )
            })
            .collect();
        let outputs: Vec<_> = (0..=dice.below(2))
            .map(|_| dice.below(2) * dice.below(600))
            .collect();
        graph.nodes.push(node(&inputs, &outputs));
    }
    graph
}

/// Every latency from any source to this node's inputs, found by walking each
/// route separately. Slow, and unlike the compiler.
pub(crate) fn routes(graph: &Graph, node: NodeId) -> Vec<u32> {
    let mut found = vec![];
    for input in &graph.nodes[node.index()].inputs {
        let from = &graph.nodes[input.from.node.index()];
        let own = from.outputs[input.from.output as usize].get() + input.transfer.get();
        let before = routes(graph, input.from.node);
        found.extend(before.iter().map(|route| route + own));
        if from.inputs.is_empty() {
            found.push(own);
        }
    }
    found
}

/// Sends one event for each scheduled occurrence, `own` frames late.
pub(crate) struct Clip {
    pub(crate) at: Vec<i64>,
    pub(crate) own: u32,
    pub(crate) payload: Payload,
}

impl Processor for Clip {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for occurrence in self.at.iter().copied().map(Occurrence::new) {
            let at = now.block.deliver(occurrence, Latency::new(self.own));
            if let Some(at) = at.expect("a short test") {
                outputs.send(
                    0,
                    Event {
                        occurrence,
                        at,
                        payload: self.payload,
                    },
                );
            }
        }
    }
}

/// Passes notes straight on.
pub(crate) struct Echo;

impl Processor for Echo {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        inputs.events(0).for_each(|event| outputs.send(0, event));
    }
}

/// Whether there is any sound in a frame.
pub(crate) fn is_loud(frame: Frame) -> bool {
    frame.iter().any(|&side| side != 0.0)
}

/// The two sides are never the same, so that mixing them up shows.
pub(crate) const fn sides(sample: f32) -> Frame {
    [sample, sample * -2.0]
}

/// Plays a single sample for each note.
pub(crate) struct Click(pub(crate) f32);

impl Processor for Click {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let wired = (0..inputs.count()).flat_map(|input| inputs.events(input));
        for note in wired.chain(inputs.scheduled()) {
            let out = &mut outputs.audio(0)[note.at.get() as usize];
            let [left, right] = sides(self.0);
            *out = [out[0] + left, out[1] + right];
        }
    }
}

/// Sums its audio inputs, then really holds each output back by its latency.
pub(crate) struct Lag(Vec<std::collections::VecDeque<Frame>>);

impl Lag {
    pub(crate) fn new(outputs: &[u32]) -> Self {
        Self(
            outputs
                .iter()
                .map(|&frames| {
                    // Each frame is pushed before its predecessor is
                    // removed, including when the delay is zero.
                    let mut held = std::collections::VecDeque::with_capacity(frames as usize + 1);
                    held.resize(frames as usize, [0.0; 2]);
                    held
                })
                .collect(),
        )
    }
}

impl Processor for Lag {
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for frame in 0..now.block.len() as usize {
            let mut sum = [0.0; 2];
            for input in 0..inputs.count() {
                let [left, right] = inputs.audio(input)[frame];
                sum = [sum[0] + left, sum[1] + right];
            }
            for (output, held) in self.0.iter_mut().enumerate() {
                held.push_back(sum);
                outputs.audio(output)[frame] = held.pop_front().expect("just pushed");
            }
        }
    }
}

/// Passes its first input through a gain that steps when told to. Its second
/// output is the same gain applied to a constant one.
pub(crate) struct Gate(pub(crate) f32);

impl Processor for Gate {
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for frame in 0..now.block.len() {
            for event in (0..inputs.count()).flat_map(|input| inputs.events(input)) {
                if let Payload::Set { value: gain, .. } = event.payload
                    && event.at.get() == frame
                {
                    #[expect(clippy::cast_possible_truncation, reason = "it is a gain")]
                    let gain = gain as f32;
                    self.0 = gain;
                }
            }
            outputs.audio(0)[frame as usize] =
                inputs.audio(0)[frame as usize].map(|side| side * self.0);
            outputs.audio(1)[frame as usize] = sides(self.0);
        }
    }
}

/// Something that reached a node's input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Heard {
    pub(crate) node: usize,
    pub(crate) input: usize,
    pub(crate) frame: i64,
    /// Counted from the start of the callback, not of the part cut from it.
    pub(crate) offset: u32,
    pub(crate) what: What,
    pub(crate) phase: Quarters,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum What {
    Sample(f32),
    Event(Occurrence, Payload),
}

/// Where scheduled events appear among a node's inputs.
pub(crate) const SCHEDULED: usize = usize::MAX;

pub(crate) type Log = Arc<Mutex<Vec<Heard>>>;

/// Writes down everything a node hears before passing it on.
struct Watched {
    node: usize,
    log: Log,
    inner: Box<dyn Processor>,
}

impl Processor for Watched {
    fn reserve_events(&mut self, count: usize) {
        self.inner.reserve_events(count);
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let write = |input, at, what| {
            let at = now.block.offset(at).expect("inside the block");
            let position = now.position_at(at).expect("the transport is rolling");
            self.log.lock().expect("one thread").push(Heard {
                node: self.node,
                input,
                frame: now.block.frame_at(at).expect("a short test").get(),
                offset: now.offset + at.get(),
                what,
                phase: position.phase(),
            });
        };
        for event in inputs.scheduled() {
            write(
                SCHEDULED,
                event.at.get(),
                What::Event(event.occurrence, event.payload),
            );
        }
        for input in 0..inputs.count() {
            let samples = (0..)
                .zip(inputs.audio(input))
                .filter(|&(_, &frame)| is_loud(frame));
            let samples = samples.map(|(at, &frame)| {
                assert_eq!(
                    frame.map(f32::to_bits),
                    sides(frame[0]).map(f32::to_bits),
                    "left and right"
                );
                (at, What::Sample(frame[0]))
            });
            let events = inputs.events(input);
            let events = events.map(|e| (e.at.get(), What::Event(e.occurrence, e.payload)));
            for (at, what) in samples.chain(events) {
                write(input, at, what);
            }
        }
        self.inner.process(now, inputs, outputs);
    }
}

/// Where a frame falls at 48 kHz, for loops given in frames.
pub(crate) fn beat(beats_per_minute: u32, frame: i64) -> Quarters {
    let tempo = Tempo::new(48_000, beats_per_minute, 1).expect("a real tempo");
    tempo.quarters_at(ProjectFrame::new(frame))
}

/// One tempo and 4/4, at 48 kHz.
pub(crate) fn steady(beats_per_minute: u32) -> Pulse {
    let tempo = Tempo::new(48_000, beats_per_minute, 1).expect("a real tempo");
    TempoMap::steady(tempo).expect("a playable tempo").into()
}

pub(crate) struct Song {
    /// Frames rendered before the song starts.
    pub(crate) pre_roll: u32,
    pub(crate) looping: Option<(Quarters, Quarters)>,
    pub(crate) beats_per_minute: u32,
}

pub(crate) const NOTE: Payload = Payload::on(60);

pub(crate) const BUFFERS: Buffers = Buffers {
    block: 1_024,
    events: 64,
    passes: 4_096,
};

/// Wrap every processor so that what it hears is written down.
pub(crate) fn watched(processors: Vec<Box<dyn Processor>>) -> (Vec<Box<dyn Processor>>, Log) {
    let log = Log::default();
    let watch = |(node, inner)| {
        Box::new(Watched {
            node,
            log: log.clone(),
            inner,
        }) as Box<_>
    };
    (processors.into_iter().enumerate().map(watch).collect(), log)
}

pub(crate) type Devices = Vec<Box<dyn Processor>>;

/// A device that anyone may work on.
pub(crate) struct Heavy(pub(crate) Box<dyn Processor>);

impl Processor for Heavy {
    fn reserve_events(&mut self, count: usize) {
        self.0.reserve_events(count);
    }

    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        self.0.process(now, inputs, outputs);
    }

    fn eagerness(&self) -> Eagerness {
        self.0.eagerness()
    }

    fn is_heavy(&self) -> bool {
        true
    }
}

pub(crate) fn heavy(devices: Devices) -> Devices {
    let heavy = |device| Box::new(Heavy(device)) as _;
    devices.into_iter().map(heavy).collect()
}

/// Three threads that help every test, except where there are no threads. They
/// are asked for anything at all.
pub(crate) fn crew() -> &'static Arc<Crew> {
    static CREW: LazyLock<Arc<Crew>> = LazyLock::new(|| {
        let crew = Crew::new(3, 0.0);
        #[cfg(not(target_family = "wasm"))]
        for helper in 0..crew.size() {
            let crew = Arc::clone(&crew);
            std::thread::spawn(move || crew.help(helper));
        }
        crew
    });
    &CREW
}

/// The live engine with all of its devices given to whoever is free.
pub(crate) fn helped(
    plan: AcceptedPlan,
    devices: Devices,
    start: &Start,
    buffers: Buffers,
) -> Result<Live, PrepareError> {
    let live = Live::new(plan, heavy(devices), start, buffers)?;
    live.hire(crew());
    Ok(live)
}

/// The reference, the live engine, and the live engine with helpers, set up the
/// same way.
pub(crate) fn every(
    graph: &Graph,
    devices: impl Fn() -> Devices,
    start: &Start,
    buffers: Buffers,
) -> [Result<Box<dyn Engine>, PrepareError>; 3] {
    let plan = compile(graph).expect("a valid graph");
    let plan = AcceptedPlan::check(graph.clone(), plan, ROOMY).expect("a valid plan");
    let reference = Renderer::new(plan.clone(), devices(), start, buffers);
    let live = Live::new(plan.clone(), devices(), start, buffers);
    let helped = helped(plan, devices(), start, buffers);
    [
        reference.map(|engine| Box::new(engine) as _),
        live.map(|engine| Box::new(engine) as _),
        helped.map(|engine| Box::new(engine) as _),
    ]
}

/// Render `blocks` through a graph on every engine, and insist that each device
/// heard the same things from all of them.
pub(crate) fn run(
    graph: &Graph,
    devices: impl Fn() -> Devices,
    song: &Song,
    blocks: &[u32],
) -> Vec<Heard> {
    let looping = song
        .looping
        .map(|(start, end)| Loop::new(start, end).expect("a real loop"));
    let start = Start {
        first: RenderFrame::new(0),
        pre_roll: song.pre_roll,
        from: Quarters::ZERO,
        looping,
        pulse: steady(song.beats_per_minute),
    };
    let plan = compile(graph).expect("a valid graph");
    let plan = AcceptedPlan::check(graph.clone(), plan, ROOMY).expect("a valid plan");
    let render = |engine: &mut dyn Engine| {
        for &frames in blocks {
            engine.render(frames).expect("nothing goes wrong");
        }
    };
    let (watching, reference) = watched(devices());
    render(&mut Renderer::new(plan.clone(), watching, &start, BUFFERS).expect("it fits"));
    let (watching, live) = watched(devices());
    render(&mut Live::new(plan.clone(), watching, &start, BUFFERS).expect("it fits"));
    let (watching, helped) = watched(devices());
    render(&mut self::helped(plan, watching, &start, BUFFERS).expect("it fits"));
    let [reference, live, helped] = [reference, live, helped].map(|log| {
        let mut heard = log.lock().expect("one thread").clone();
        // Devices that do not hear each other may run in any order.
        heard.sort_by_key(|heard| (heard.frame, heard.node, heard.input));
        heard
    });
    assert_eq!(live, reference, "the live engine against the reference");
    assert_eq!(helped, reference, "whoever does the work");
    reference
}

/// Block lengths that add up to `total`.
pub(crate) fn blocks(total: u32, mut next: impl FnMut() -> u32) -> Vec<u32> {
    let (mut blocks, mut left) = (vec![], total);
    while left > 0 {
        blocks.push(next().min(left));
        left -= blocks[blocks.len() - 1];
    }
    blocks
}
