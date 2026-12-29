//! Which node of the graph everything in a project becomes, and what it hears.

use std::sync::Arc;

use engine::{Processor, compile_for};
use project::Project;
use timing::{Graph, Latency, NodeId, Nudge, Port};

use crate::{
    Elsewhere, Instrument, Levels, Rig, Tape, Turned,
    build::{FindSound, Made},
    devices::{Air, Meters, Speakers, Sum},
    launches::{Join, Launches, Site},
    monitor::{Monitor, Monitors},
    ports::Key,
    reel::Table,
    rig::{Own, add, add_ports, output},
    strip::Strip,
};

/// The number of every node, before any is made, because a track can hear one
/// that comes after it. First come the chains with the master's last, then what
/// turns each of them up and down in the same order, and then the sends. Whatever plays
/// the sounds of a track comes after those.
pub(crate) struct Wiring<'a> {
    /// How many tracks there are. That is also the place of the master.
    count: usize,
    /// The first node of every chain, and of whatever comes after the chains.
    starts: Vec<u32>,
    plans: Vec<chain::Chain>,
    /// The nodes that bring something to each chain.
    brings: Vec<Vec<Port>>,
    /// A separate, solo-independent path through a source fader.
    after: Vec<Option<u32>>,
    /// One silent source for all keys whose tracks are absent.
    silent: bool,
    /// The track and every source its reel can play, in index order.
    reels: Vec<(usize, Table)>,
    /// The live sources, in node order after the reels.
    inputs: Vec<(usize, &'a Monitor)>,
}

/// The next device that adds delay and the largest delay on the same route.
#[derive(Clone, Copy, Default)]
struct Way<'a> {
    next: Option<usize>,
    largest: Option<(u32, &'a str)>,
}

fn number(at: usize) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}

/// Whether anything comes into each track beside what it plays itself, and into the
/// master.
pub(crate) fn brought(
    project: &Project,
    monitors: &Monitors,
    playback: &[project::Playback],
) -> Vec<bool> {
    let count = project.tracks.len();
    let mut brought: Vec<_> = playback.iter().map(|has| !has.sources.is_empty()).collect();
    brought.push(false);
    for (at, track) in project.tracks.iter().enumerate() {
        brought[at] |= monitors.contains_key(&track.id.get()) || !track.inputs.is_empty();
        let into = track.into.map_or(count, |into| into as usize);
        let sends = track.sends.iter().map(|send| send.to as usize);
        for to in sends.chain([into]) {
            brought[to] = true;
        }
    }
    brought
}

mod chain;
use chain::Step;

impl<'a> Wiring<'a> {
    pub(crate) fn of(
        project: &Project,
        chains: &[Vec<Made>],
        layouts: &[project::Layout],
        monitors: &'a Monitors,
        playback: Vec<project::Playback>,
    ) -> Self {
        let count = project.tracks.len();
        let brought = brought(project, monitors, &playback);
        let mut starts = vec![0_u32];
        let mut next = 0;
        let mut plans = vec![];
        for (at, track) in project.strips().enumerate() {
            let plan = chain::Chain::of(track, &chains[at], &layouts[at], next, brought[at]);
            next = plan.end;
            starts.push(next);
            plans.push(plan);
        }
        let mut wiring = Self {
            count,
            starts,
            plans,
            brings: vec![vec![]; count + 1],
            after: vec![None; count + 1],
            silent: false,
            reels: vec![],
            inputs: vec![],
        };
        for (at, track) in project.tracks.iter().enumerate() {
            let into = track.into.map_or(count, |into| into as usize);
            let node = wiring.stem(at);
            wiring.brings[into].push(output(node));
        }
        for (at, track) in project.tracks.iter().enumerate() {
            let node = NodeId::new(wiring.stem(at));
            for (output, send) in (1..).zip(&track.sends) {
                wiring.brings[send.to as usize].push(Port { node, output });
            }
        }
        wiring.additional(project, chains);
        for (at, sounds) in playback.into_iter().enumerate() {
            if !sounds.sources.is_empty() {
                let node = wiring.reel(wiring.reels.len());
                wiring.brings[at].push(output(node));
                wiring.reels.push((at, Table::new(sounds)));
            }
        }
        for (at, track) in project.tracks.iter().enumerate() {
            if let Some(monitor) = monitors.get(&track.id.get()) {
                let node = wiring.reel(wiring.reels.len() + wiring.inputs.len());
                wiring.brings[at].push(output(node));
                wiring.inputs.push((at, monitor));
            }
        }
        wiring
    }

    fn additional(&mut self, project: &Project, chains: &[Vec<Made>]) {
        for &key in chains.iter().flatten().flat_map(|made| &made.wires.keys) {
            match key {
                Key::After(track) => {
                    self.after[track] = Some(number(project.tracks[track].sends.len() + 1));
                }
                Key::Silent => self.silent = true,
                Key::Before(_) => {}
            }
        }
        for (at, track) in project.tracks.iter().enumerate() {
            for wire in track.inputs.routes() {
                let Some((from, device)) = project.device_at(wire.part) else {
                    continue;
                };
                let outputs = &chains[from][device].wires.outputs;
                if let Some(index) = outputs.iter().position(|&n| n == wire.port.number) {
                    // Only a running plugin has such an output. Its
                    // answer follows its request immediately.
                    let node = NodeId::new(self.plans[from].places[device] + 1);
                    self.brings[at].push(Port {
                        node,
                        output: number(index + 1),
                    });
                }
            }
        }
    }

    fn key(&self, key: Key) -> Port {
        match key {
            Key::Before(track) => output(self.end(track)),
            Key::After(track) => Port {
                node: NodeId::new(self.stem(track)),
                output: self.after[track].expect("a key has its own path after the fader"),
            },
            Key::Silent => output(self.reel(self.reels.len() + self.inputs.len())),
        }
    }

    /// What delays each track and the master on the longest way to the speakers.
    /// Monitors enter after the instrument. A sidechain joins at the device that
    /// listens to it. Both follow the same wiring as the song.
    pub(crate) fn paths(
        &self,
        rig: &Rig,
        names: &[Vec<(String, Latency)>],
    ) -> Vec<Vec<(String, Latency)>> {
        let empty = || vec![vec![]; names.len()];
        if self.inputs.is_empty() && rig.outlets.iter().all(|&(_, _, frames)| frames == 0) {
            return empty();
        }
        let Ok(plan) = compile_for(&mut rig.graph.clone(), rig.speakers) else {
            // Rig::check reports a graph that cannot play.
            return empty();
        };
        let mut devices = vec![None; plan.nodes.len()];
        for ((_, node, frames), device) in rig.outlets.iter().zip(names.iter().flatten()) {
            if *frames != 0 {
                devices[node.index()] = Some(device);
            }
        }
        // Exactly the longest routes have no padding between nodes. Keep one
        // when they tie, so that parallel devices never add up in the display.
        let mut after = vec![Way::default(); plan.nodes.len()];
        for node in plan.order.iter().rev().map(|node| node.index()) {
            let mut way = after[node];
            if let Some((name, latency)) = devices[node] {
                way.next = Some(node);
                way.largest = way.largest.max(Some((latency.get(), name.as_str())));
            }
            let inputs = &rig.graph.nodes[node].inputs;
            for (connection, pad) in inputs.iter().zip(&plan.nodes[node].pads) {
                let from = &mut after[connection.from.node.index()];
                if *pad == Latency::ZERO && way.largest > from.largest {
                    *from = way;
                }
            }
        }

        let total = plan.nodes[rig.speakers.index()].input_latency;
        for (at, &(_, monitor)) in self.inputs.iter().enumerate() {
            let node = self.reel(self.reels.len() + at) as usize;
            if let Some(length) = total.minus(plan.nodes[node].input_latency) {
                monitor.set_path(length.get(), after[node].largest);
            }
        }
        let delays = |&start: &u32| {
            let nodes = std::iter::successors(Some(start as usize), |&node| after[node].next);
            let mut all: Vec<_> = nodes.filter_map(|node| devices[node].cloned()).collect();
            all.sort_by_key(|&(_, latency)| std::cmp::Reverse(latency));
            all
        };
        self.starts.iter().take(names.len()).map(delays).collect()
    }

    /// The first node of a device.
    pub(crate) fn device(&self, track: usize, device: usize) -> NodeId {
        NodeId::new(self.plans[track].places[device])
    }

    /// The last node of a chain, before it is turned up or down. A track is
    /// listened to here, so that it can be heard by others while it is muted.
    fn end(&self, strip: usize) -> u32 {
        self.starts[strip + 1] - 1
    }

    /// Where a track goes on.
    pub(crate) fn stem(&self, strip: usize) -> u32 {
        self.starts[self.count + 1] + number(strip)
    }

    /// What plays the sounds of a track, by its place among those that do.
    fn reel(&self, place: usize) -> u32 {
        self.stem(self.count + 1) + number(place)
    }

    /// Put everything together. `shifts` are how many frames later than the song
    /// each chain counts.
    pub(crate) fn connect(
        &self,
        project: &Project,
        chains: Vec<Vec<Made>>,
        (nudges, shifts): (&[Nudge], &[i64]),
        (controls, sounds): (Vec<Turned>, &FindSound<'_>),
    ) -> Result<Rig, &'static str> {
        let devices = project.strips().flat_map(|strip| &strip.devices);
        let devices = devices.map(|device| device.id.get());
        let mut rig = Rig {
            graph: Graph::default(),
            devices: vec![],
            tracks: project
                .tracks
                .iter()
                .zip(&self.starts)
                .map(|(track, &node)| Instrument {
                    track: track.id.get(),
                    node: NodeId::new(node),
                })
                .collect(),
            receivers: std::collections::HashMap::new(),
            delays: std::collections::HashMap::new(),
            paths: std::collections::HashMap::new(),
            splits: std::collections::HashMap::new(),
            reels: vec![],
            launches: Launches::new(project, sounds),
            controls,
            macros: crate::macros::Bindings::default(),
            free: crate::bases::Free::new(project, self),
            strips: vec![],
            levels: Arc::new(Levels::new(self.count + 1, devices)),
            outlets: vec![],
            stems: vec![],
            speakers: NodeId::new(0),
            tape: Tape::default(),
            remotes: vec![],
            owns: vec![],
            slowest: None,
        };
        for (strip, chain) in chains.into_iter().enumerate() {
            let (nudge, shift) = (nudges[strip], shifts[strip]);
            if let Some(track) = project.tracks.get(strip)
                && !project.sounds.is_empty()
            {
                let join = self.join(strip);
                rig.launches
                    .sites
                    .insert(track.id.get(), Site { join, nudge, shift });
            }
            self.chain(&mut rig, strip, chain, (nudge, shift))?;
        }
        self.mixer(&mut rig, project, nudges);
        for &(track, ref table) in &self.reels {
            let id = project.tracks[track].id.get();
            rig.add_reel(id, (nudges[track], shifts[track]), table.clone())?;
        }
        for &(track, monitor) in &self.inputs {
            let on_stage = Arc::default();
            let made = (
                Some(0),
                Box::new(monitor.source(Arc::clone(&on_stage))) as _,
            );
            let node = add(&mut rig.graph, &mut rig.devices, nudges[track], &[], made);
            rig.owns.push(Own {
                node: NodeId::new(node),
                shift: shifts[track],
                like: monitor.likeness(project.tracks[track].id.get()),
                on_stage: Some(on_stage),
            });
        }
        if self.silent {
            add(
                &mut rig.graph,
                &mut rig.devices,
                Nudge::default(),
                &[],
                (Some(0), Box::new(Air)),
            );
        }
        let stems = (0..self.count).filter(|&track| project.tracks[track].into.is_none());
        rig.stems = stems
            .map(|track| output(self.stem(track)))
            .collect::<Vec<Port>>();
        // It is measured where it is heard, so that a meter moves with the sound.
        let hears = [self.count].into_iter().chain(0..self.count);
        let hears: Vec<_> = hears.map(|strip| self.stem(strip)).collect();
        let speakers = Speakers {
            tape: rig.tape.clone(),
            meters: Some(Meters::new(Arc::clone(&rig.levels), self.count + 1)),
        };
        let speakers = (None, Box::new(speakers) as Box<dyn Processor>);
        let still = Nudge::default();
        let speakers = add(&mut rig.graph, &mut rig.devices, still, &hears, speakers);
        rig.speakers = NodeId::new(speakers);
        if rig.graph.nodes.len() > crate::part::LIMITS.nodes {
            return Err("there are too many devices");
        }
        Ok(rig)
    }

    fn mixer(&self, rig: &mut Rig, project: &Project, nudges: &[Nudge]) {
        let paths = project.open_paths();
        let mut shares = paths[self.count + 1..].iter().copied();
        let mut sends = vec![];
        for (at, track) in project.strips().enumerate() {
            let key = self.after[at].map(|_| true);
            let gates = std::iter::once(paths[at])
                .chain(shares.by_ref().take(track.sends.len()))
                .chain(key);
            let processor = Strip::new(track, gates);
            let index = add(
                &mut rig.graph,
                &mut rig.devices,
                nudges[at],
                &[self.end(at)],
                (Some(0), Box::new(processor)),
            );
            let port = output(index);
            let outlets = &mut rig.graph.nodes[port.node.index()].outputs;
            outlets.resize(
                1 + track.sends.len() + usize::from(key.is_some()),
                Latency::ZERO,
            );
            let own = if at == self.count {
                project::Strip::Mix
            } else {
                project::Strip::Track(track.id)
            };
            rig.strips.push((own, port));
            for (output, send) in (1..).zip(&track.sends) {
                let name = project::Strip::Send {
                    from: track.id,
                    id: send.id,
                };
                sends.push((name, Port { output, ..port }));
            }
        }
        // The first outputs match the meters. Sends have no meters of their own.
        rig.strips.extend(sends);
    }

    /// A launched sound enters after the instrument's whole family.
    fn join(&self, track: usize) -> Join {
        let chain = &self.plans[track];
        let after = chain.after_instrument;
        if !chain.gather {
            return Join::Instrument(after - 1);
        }
        let first = self.reel(0);
        let routes = self.brings[track].partition_point(|port| port.node.get() < first);
        Join::Sum {
            node: after,
            place: routes + usize::from(after != self.starts[track]),
        }
    }

    fn chain(
        &self,
        rig: &mut Rig,
        strip: usize,
        chain: Vec<Made>,
        (nudge, shift): (Nudge, i64),
    ) -> Result<(), &'static str> {
        let first = rig.outlets.len();
        let outlets = chain
            .iter()
            .map(|made| (made.id, NodeId::new(0), made.latency));
        rig.outlets.extend(outlets);
        let mut devices: Vec<_> = chain.into_iter().map(Some).collect();
        let mut put = |hears: &[Port], made, more: usize| {
            let node = add_ports(
                &mut rig.graph,
                &mut rig.devices,
                nudge,
                hears.iter().copied(),
                made,
            );
            let ports = &mut rig.graph.nodes[node as usize].outputs;
            ports.resize(more + 1, ports[0]);
            node
        };
        for step in &self.plans[strip].steps {
            match step {
                Step::Gather(before) => {
                    let hears: Vec<_> = before.iter().chain(&self.brings[strip]).copied().collect();
                    put(&hears, (Some(0), Box::new(Sum)), 0);
                }
                Step::Join { at, hears, notes } => {
                    let join: Box<dyn Processor> = if *notes {
                        Box::new(crate::racks::Merge::new())
                    } else {
                        Box::new(Sum)
                    };
                    let node = put(hears, (Some(0), join), 0);
                    rig.outlets[first + at].1 = NodeId::new(node);
                }
                Step::Put {
                    at,
                    hears,
                    keys,
                    extra,
                } => {
                    let made = devices[*at]
                        .take()
                        .ok_or("a device occurs twice in a rack")?;
                    if let Some(strikes) = made.split {
                        rig.splits.insert(made.id, strikes);
                    }
                    let keys_in = made.wires.keys.into_iter().map(|key| self.key(key));
                    let mut hears: Vec<_> = hears.iter().copied().chain(keys_in).collect();
                    if *keys {
                        let node = self.device(strip, *at);
                        let track = rig.tracks[strip].track;
                        rig.receivers.insert(node, track);
                        rig.paths.insert(track, self.plans[strip].paths);
                    }
                    if let Some((asks, turn)) = made.asks {
                        let request = put(&hears, (Some(0), asks), 0);
                        hears = vec![output(request)];
                        let node = hears[0].node;
                        rig.remotes.push(Elsewhere { turn, node, shift });
                    }
                    let node = put(
                        &hears,
                        (Some(made.latency), made.processor),
                        made.wires.outputs.len() + extra,
                    );
                    let node = NodeId::new(node);
                    rig.outlets[first + at].1 = node;
                    if let Some(like) = made.like {
                        rig.owns.push(Own {
                            node,
                            shift,
                            like,
                            on_stage: None,
                        });
                    }
                }
            }
        }
        Ok(())
    }
}
