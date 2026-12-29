mod editor;
mod hands;
mod hit;
pub(crate) mod lanes;
mod room;
pub(crate) use hit::hit;

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};

use engine::{Buffers, Controls, Frame, Payload, Processor, Schedule, Start, compile_for};
use model::{Action, GRID, NoteEvent, Performance, Played, Released, Scene, Song, TurnError};
use project::Strip;
use timing::{
    AcceptedPlan, Grid, Latency, Launch, Limits, Loop, NodeId, Nudge, Occurrence, OutOfRange, Port,
    Pulse, Quarters, Reach, RenderFrame, Route, TempoMap, commit_launch,
};

use crate::{
    Elsewhere, LaunchError, Levels, Quantize, ReelInfo, Rig, SessionError, Setup, Tape, Traces,
    Turned, player::keeping::Keeps,
};

/// What any plan has to stay within.
pub(crate) const LIMITS: Limits = Limits {
    nodes: 1_024,
    connections: 4_096,
    latency: Latency::new(48_000),
    held: 1 << 24,
};

/// The longest block that a device works on.
pub(crate) const BLOCK: u32 = 1_024;

/// Room for everything that can happen, and for more if many controls turn one
/// device. Each of them can say something new every [`GRID`] frames.
fn buffers<'a>(controls: impl Iterator<Item = &'a Turned>) -> Buffers {
    let mut turned = HashMap::new();
    for control in controls {
        *turned.entry(control.node).or_insert(0) += 1;
    }
    let most: usize = turned.into_values().max().unwrap_or(0);
    let each = i64::from(BLOCK) / GRID + 1;
    Buffers {
        block: BLOCK,
        events: 1_024 + most * usize::try_from(each).unwrap_or(0),
        passes: 256,
    }
}

/// Where a track or a control enters the graph.
#[derive(Clone, Copy, Debug)]
struct Entry {
    node: NodeId,
    nudge: Nudge,
    /// How far behind the source the node already is.
    behind: Latency,
    /// What a control turns there.
    setting: u32,
}

/// Everything a rig needs to start playing a song.
pub(crate) struct Ready {
    pub(crate) plan: AcceptedPlan,
    pub(crate) buffers: Buffers,
    pub(crate) devices: Vec<Box<dyn Processor>>,
    pub(crate) start: Start,
    pub(crate) speakers: NodeId,
    pub(crate) strips: Vec<(Strip, Port)>,
    pub(crate) levels: Arc<Levels>,
    pub(crate) tape: Tape,
    pub(crate) remotes: Vec<Elsewhere>,
    pub(crate) slowest: Option<Quarters>,
    pub(crate) entries: Entries,
}

#[derive(Clone, Debug)]
pub(crate) struct Entries {
    /// By the id of each track and each control. A song can have some that these
    /// devices don't know yet, and they can have some that it no longer has.
    tracks: HashMap<u64, Entry>,
    pub(crate) delays: HashMap<u64, (Arc<str>, Latency)>,
    receivers: HashMap<NodeId, u64>,
    room: room::Room,
    pub(crate) splits: HashMap<u64, Arc<crate::racks::Strikes>>,
    /// Whatever plays the sounds of a track, by the id of that.
    reels: HashMap<u64, ReelInfo>,
    prepared: model::PreparedCuts,
    /// Originals whose clocks have outrun the filter on this play.
    pub(crate) too_fast: Arc<BTreeSet<u64>>,
    controls: HashMap<u64, Vec<Entry>>,
    pub(crate) free: crate::bases::Free,
    /// How long after render frame 0 the song starts.
    pre_roll: Latency,
    /// From a render frame until the same frame of the song is heard.
    pub(crate) wait: Latency,
    /// The frame of the song that it starts from.
    pub(crate) from: Occurrence,
}

/// How a song began, whatever has become of it since. New devices join in from here,
/// and are told of every change after that.
#[derive(Clone, Debug)]
pub(crate) struct Beginning {
    pub(crate) tempo: TempoMap,
    /// The frame of the song that it started from.
    pub(crate) from: Occurrence,
    pub(crate) looping: Option<Loop>,
}

impl Beginning {
    pub(crate) fn of(song: &Song, setup: Setup) -> Result<Self, OutOfRange> {
        let from = song.tempo().frame_at(setup.from)?.get();
        if from < 0 {
            return Err(OutOfRange);
        }
        Ok(Self {
            tempo: song.tempo().clone(),
            from: Occurrence::new(from),
            looping: setup.looping,
        })
    }
}

pub(crate) fn ready(song: &Song, mut rig: Rig, began: &Beginning) -> Result<Ready, SessionError> {
    let tracks = rig.tracks.iter().map(|on| on.track);
    let reels = rig.reels.iter().map(|on| on.track);
    if rig.tracks.len() != song.track_count()
        || tracks
            .chain(reels)
            .any(|id| song.track_called(id).is_none())
    {
        return Err(SessionError::WrongTracks);
    }
    let plan = compile_for(&mut rig.graph, rig.speakers)?;
    let plan = AcceptedPlan::check(std::mem::take(&mut rig.graph), plan, LIMITS)?;
    let buffers = buffers(rig.controls.iter().chain(&rig.macros.also));
    crate::macros::prepare(&mut rig)?;
    let room = room::Room::prepare(&mut rig, &plan, buffers)?;
    let entry = |node: NodeId, setting| {
        let entry = || {
            plan.lead(node, rig.speakers)?;
            Some(Entry {
                node,
                nudge: plan.graph().nodes.get(node.index())?.nudge,
                behind: plan.plan().nodes.get(node.index())?.input_latency,
                setting,
            })
        };
        entry().ok_or(SessionError::WrongTracks)
    };
    let reel_count = rig.reels.len();
    let reels = rig.reels.into_iter().map(|on| {
        entry(on.node, 0)?;
        Ok((on.track, on))
    });
    let reels = reels.collect::<Result<HashMap<_, _>, SessionError>>()?;
    let tracks = rig.tracks.iter().map(|on| {
        let mut entry = entry(on.node, 0)?;
        if let Some(reel) = reels.get(&on.track) {
            // Tell both kinds of clip in time for the earlier of them.
            entry.behind = entry
                .behind
                .min(plan.plan().nodes[reel.node.index()].input_latency);
        }
        Ok((on.track, entry))
    });
    let tracks = tracks.collect::<Result<HashMap<_, _>, SessionError>>()?;
    let controls = lanes::places(&rig.controls, &rig.macros.also, entry)?;
    // A repeated id would silently replace the first device at that id.
    // Check the song too. An unbound lane could take another lane's setting.
    let mut ids = HashSet::with_capacity(song.control_count());
    if tracks.len() != rig.tracks.len()
        || reels.len() != reel_count
        || (0..song.control_count()).any(|i| !ids.insert(song.control_id(i)))
    {
        return Err(SessionError::WrongTracks);
    }
    let speakers = plan.plan().nodes.get(rig.speakers.index());
    let lead = speakers.ok_or(SessionError::WrongTracks)?.input_latency;
    let early = plan.graph().nodes.iter().map(|node| node.nudge.early());
    let pre_roll = early.max().unwrap_or_default();
    let start = Start {
        first: RenderFrame::new(began.from.get()),
        pre_roll: pre_roll.get(),
        from: Quarters::ZERO,
        looping: began.looping,
        pulse: Pulse {
            tempo: began.tempo.clone(),
            meters: song.meters().clone(),
        },
    };
    let entries = Entries {
        room,
        delays: rig.delays,
        receivers: rig.receivers,
        splits: rig.splits,
        tracks,
        reels,
        prepared: model::PreparedCuts::of(song),
        too_fast: Arc::default(),
        controls,
        free: rig.free,
        pre_roll,
        wait: pre_roll.plus(lead)?,
        from: began.from,
    };
    Ok(Ready {
        plan,
        buffers,
        devices: rig.devices,
        start,
        speakers: rig.speakers,
        strips: rig.strips,
        levels: rig.levels,
        tape: rig.tape,
        remotes: rig.remotes,
        slowest: rig.slowest,
        entries,
    })
}

impl Entries {
    pub(crate) fn nudge(&self, track: u64) -> Option<Nudge> {
        self.tracks.get(&track).map(|entry| entry.nudge)
    }

    pub(crate) const fn pre_roll(&self) -> Latency {
        self.pre_roll
    }

    /// The first frame of the song that an entry has not heard before `end`.
    /// The performance counts from the first beat, the engine from its first
    /// frame.
    fn in_song(&self, end: RenderFrame, entry: Entry) -> Result<Occurrence, OutOfRange> {
        end.occurrence(entry.behind.plus(self.pre_roll)?)?
            .in_song(entry.nudge)
    }

    fn in_engine(&self, frame: Occurrence, entry: Entry) -> Result<Occurrence, OutOfRange> {
        frame
            .nudged(entry.nudge)?
            .arrives(self.pre_roll)?
            .occurrence(Latency::ZERO)
    }

    /// How far a track or a control of a song has been played once everything before
    /// `end` has. One that nothing here is for goes along with the song.
    fn reached(&self, end: RenderFrame, entry: Option<&Entry>) -> Result<Occurrence, OutOfRange> {
        match entry {
            Some(entry) => self.in_song(end, *entry),
            None => end.occurrence(self.pre_roll),
        }
    }

    /// A device cannot warm up from notes that an edit replaced and
    /// the player no longer has. Respect every track's clock.
    pub(crate) fn available(
        &self,
        performance: &Performance,
        song: &Song,
        mut first: RenderFrame,
    ) -> Result<RenderFrame, OutOfRange> {
        for track in 0..song.track_count() {
            let Some(at) = performance.earliest_history(track) else {
                continue;
            };
            if at <= self.from {
                continue;
            }
            let start = match self.tracks.get(&song.track_id(track)) {
                Some(entry) => self.in_engine(at, *entry)?.arrives(entry.behind)?,
                None => at.arrives(self.pre_roll)?,
            };
            first = first.max(start);
        }
        Ok(first)
    }

    /// The same performance of a song, for an engine that starts at `first`.
    pub(crate) fn picked_up(
        &self,
        performance: &Performance,
        song: &Song,
        first: RenderFrame,
    ) -> Result<Performance, OutOfRange> {
        let from = |entry| Ok(self.reached(first, entry)?.max(self.from));
        let tracks = (0..song.track_count()).map(|track| song.track_id(track));
        let tracks = tracks.map(|id| from(self.tracks.get(&id)));
        let tracks: Vec<_> = tracks.collect::<Result<_, OutOfRange>>()?;
        let controls = (0..song.control_count()).map(|control| song.control_id(control));
        let controls = controls.map(|id| self.pickup(id, first));
        let controls: Vec<_> = controls.collect::<Result<_, OutOfRange>>()?;
        Ok(performance.picked_up(&tracks, &controls))
    }
}

/// One engine and how far the performance has been handed to it.
#[derive(Debug)]
pub(crate) struct Part<E> {
    pub(crate) engine: E,
    pub(crate) performance: Performance,
    pub(crate) entries: Entries,
    pub(crate) later: lanes::Later,
    pub(crate) mixer: Mixer,
    pub(crate) remotes: Vec<Elsewhere>,
    pub(crate) keeps: Keeps,
    /// The slowest that its devices have room for.
    pub(crate) slowest: Option<Quarters>,
    /// What there was no room to say, and on which frame it was due. A key that has gone
    /// up would sound for ever without it, and a track would stay as loud as it was.
    pub(crate) owed: Vec<(NodeId, RenderFrame, Payload)>,
}

/// What a rig mixes with.
#[derive(Debug)]
pub(crate) struct Mixer {
    strips: Vec<(Strip, Port)>,
    levels: Arc<Levels>,
    traces: Traces,
}

impl Mixer {
    pub(crate) fn new(strips: Vec<(Strip, Port)>, levels: Arc<Levels>) -> Self {
        let ids = strips.iter().filter_map(|&(strip, _)| match strip {
            Strip::Track(id) => Some(Some(id.get())),
            Strip::Mix => Some(None),
            Strip::Send { .. } => None,
        });
        let traces = Traces::new(&levels, ids);
        Self {
            strips,
            levels,
            traces,
        }
    }
}

impl<E: hands::Delivery> Part<E> {
    /// Hand over everything that is heard before `end`.
    pub(crate) fn hand_over(
        &mut self,
        song: &Song,
        end: RenderFrame,
        played: impl FnMut(usize, Vec<(Occurrence, NoteEvent)>),
    ) -> Result<(), SessionError> {
        self.tell(song, |entries, entry| entries.reached(end, entry), played)
    }

    // A short chain may not yet have been told of notes that precede
    // the stop. Send through the next handover. The audio thread chooses
    // the exact cut and discards everything from there on.
    pub(crate) fn finish(&mut self, song: &Song, ahead: u32) -> Result<(), SessionError> {
        let end = self.engine.next().later_by(Latency::new(ahead))?;
        let until = end.occurrence(Latency::ZERO)?;
        self.tell(song, |_, _| Ok(until), |_, _| {})
    }

    fn tell(
        &mut self,
        song: &Song,
        through: impl Fn(&Entries, Option<&Entry>) -> Result<Occurrence, OutOfRange>,
        mut played: impl FnMut(usize, Vec<(Occurrence, NoteEvent)>),
    ) -> Result<(), SessionError> {
        // A plugin can be told of notes and of its settings, and wants all of it in
        // time order. Settings come first, so that a note on the same frame sounds
        // the way it is meant to.
        let mut told = vec![];
        self.entries.free.start(&self.engine, &mut told)?;
        self.lanes(song, &through, &mut told)?;
        for index in 0..song.track_count() {
            let entry = self.entries.tracks.get(&song.track_id(index));
            let end = through(&self.entries, entry)?;
            let reel = self.entries.reels.get(&song.track_id(index));
            let (Played { notes, sounds }, keys) = if let Some(on) = reel {
                self.performance.play_prepared(
                    song,
                    index,
                    end,
                    &mut self.entries.prepared,
                    &|cut| on.table.knows(cut),
                )?
            } else {
                self.performance.play_with_hands(song, index, end)?
            };
            let mut hands = keys.into_iter().peekable();
            // Its devices are still to come, and pick up what it plays then.
            let Some(entry) = entry else { continue };
            for (i, &(frame, event)) in notes.iter().enumerate() {
                let at = self.entries.in_engine(frame, *entry)?;
                let hand = hands.next_if_eq(&i).is_some();
                told.push((entry.node, at, payload(event), hand));
            }
            if let Some(reel) = reel {
                for (frame, cue) in sounds {
                    let at = self.entries.in_engine(frame, *entry)?;
                    if let model::Cue::Motion {
                        source: (id, _),
                        motion: None,
                        ..
                    } = cue
                        && !self.entries.too_fast.contains(&id)
                    {
                        Arc::make_mut(&mut self.entries.too_fast).insert(id);
                    }
                    reel.send(cue, |payload| told.push((reel.node, at, payload, false)));
                }
            }
            played(index, notes);
        }
        told.sort_by_key(|&(node, at, _, _)| (node, at));
        // A song that is too dense still owes the keys it accepted.
        self.entries.room.clear(self.engine.next());
        let mut sent = Ok(());
        for (node, at, payload, hand) in told {
            if sent.is_ok() || hand {
                let admitted = self.entries.room.admit(node, at, payload, hand);
                let heard = admitted
                    .and_then(|()| self.engine.tell(node, at, payload, hand, &mut self.owed));
                sent = sent.and(heard);
            }
        }
        sent.map_err(Into::into)
    }

    /// The first frame of the song that every device and every track can still be
    /// told of, when notes are handed over this far ahead.
    pub(crate) fn free(&self, ahead: u32) -> Result<Occurrence, OutOfRange> {
        let next = self.engine.next().later_by(Latency::new(ahead))?;
        let next = next.occurrence(self.entries.pre_roll)?;
        Ok(self.performance.furthest().max(next))
    }

    /// Tell the devices of a change of the loop that the performance knows of.
    pub(crate) fn tell_of(
        &mut self,
        from: Occurrence,
        looping: Option<Loop>,
    ) -> Result<(), SessionError> {
        let at = self.as_the_engine_counts(from)?;
        Ok(self.engine.change_loop(at, looping)?)
    }

    /// The same for the tempos and the time signatures.
    pub(crate) fn tell_pulse(
        &mut self,
        from: Occurrence,
        pulse: &Pulse,
    ) -> Result<(), SessionError> {
        let at = self.as_the_engine_counts(from)?;
        Ok(self.engine.change_pulse(at, pulse)?)
    }

    fn as_the_engine_counts(&self, frame: Occurrence) -> Result<Occurrence, OutOfRange> {
        let frame = frame.arrives(self.entries.pre_roll)?;
        frame.occurrence(Latency::ZERO)
    }

    /// Repeat another part of the song from a frame on.
    pub(crate) fn change_loop(
        &mut self,
        from: Occurrence,
        looping: Option<Loop>,
    ) -> Result<(), SessionError> {
        self.tell_of(from, looping)?;
        let changed = self.performance.change_loop(from, looping);
        changed.map_err(|_| SessionError::OutOfRange)
    }

    /// How much later than on its track something gets to a device that works
    /// somewhere else.
    pub(crate) fn reach(&self, remote: &Elsewhere) -> i64 {
        let planned = self.engine.plan().plan().nodes.get(remote.node.index());
        let behind = planned.map_or(Latency::ZERO, |planned| planned.input_latency);
        remote.shift + i64::from(behind.get())
    }

    /// The frame of the song that is being heard, counted from its first beat.
    pub(crate) fn heard(&self) -> Result<Occurrence, OutOfRange> {
        self.engine.next().occurrence(self.entries.wait)
    }

    /// What someone means by now, even if nothing is heard yet.
    pub(crate) fn now(&self) -> Result<Occurrence, OutOfRange> {
        Ok(self.heard()?.max(self.entries.from))
    }
}

const fn payload(event: NoteEvent) -> Payload {
    match event {
        NoteEvent::On {
            key,
            velocity,
            tuning,
        } => Payload::NoteOn {
            key,
            velocity,
            tuning,
        },
        NoteEvent::Off { key, velocity } => Payload::NoteOff { key, velocity },
    }
}

impl Part<Controls> {
    /// Turn every track, the whole mix and every send to these gains. What isn't in there
    /// is gone, and falls silent before its devices do.
    pub(crate) fn mix(&mut self, gains: &[(Strip, Frame)]) {
        let gains: HashMap<_, _> = gains.iter().copied().collect();
        for (strip, node) in self.mixer.strips.clone() {
            self.set(node, gains.get(&strip).copied().unwrap_or([0.0; 2]));
        }
        self.settle();
    }

    fn set(&mut self, port: Port, gains: Frame) {
        let Port { node, output } = port;
        // Only the newest matters.
        let is_older = |&(owed, _, payload): &(NodeId, RenderFrame, Payload)| {
            owed == node && matches!(payload, Payload::Gains { output: at, .. } if at == output)
        };
        self.owed.retain(|owed| !is_older(owed));
        let next = self.engine.next();
        self.owed
            .push((node, next, Payload::Gains { output, gains }));
    }

    /// Some tracks have been taken out of the song. Until there are new devices they
    /// say nothing more: every key goes up, and they are turned down.
    pub(crate) fn release(&mut self, song: &Song, released: &[Released]) {
        for Released { track, at, keys } in released {
            let Some(entry) = self.entries.tracks.get(track).copied() else {
                continue;
            };
            let at = self.entries.in_engine(*at, entry);
            let due = at.and_then(|at| at.arrives(entry.behind));
            let due = due.unwrap_or(self.engine.next());
            for &key in keys {
                let up = Payload::off(key);
                let sent = at.map(|at| self.engine.schedule(entry.node, at, up));
                if sent != Ok(Ok(())) {
                    self.owed.push((entry.node, due, up));
                }
            }
        }
        for (strip, node) in self.mixer.strips.clone() {
            if let Strip::Track(id) = strip
                && song.track_called(id.get()).is_none()
            {
                self.set(node, [0.0; 2]);
            }
        }
        self.settle();
    }

    /// What everything that is heard looks like.
    pub(crate) fn traces(&self) -> Traces {
        self.mixer.traces.clone()
    }

    /// How loud each track of a song has been since the last time, and then the whole
    /// mix.
    pub(crate) fn levels(&self, song: &Song) -> Vec<Frame> {
        let (levels, strips) = (self.mixer.levels.take(), &self.mixer.strips);
        if strips.is_empty() {
            return levels;
        }
        // They count the tracks and then the mix, and no sends.
        let known = strips.iter().zip(levels).map(|(&(strip, _), level)| {
            let id = match strip {
                Strip::Track(id) => Some(id.get()),
                Strip::Mix | Strip::Send { .. } => None,
            };
            (id, level)
        });
        let known: HashMap<_, _> = known.collect();
        let tracks = (0..song.track_count()).map(|track| Some(song.track_id(track)));
        let all = tracks.chain([None]);
        all.map(|strip| known.get(&strip).copied().unwrap_or_default())
            .collect()
    }
}

/// Launch a scene in every part at once, at the first allowed moment after what
/// is `heard` that all of them can still reach.
pub(crate) fn launch(
    song: &Song,
    heard: Occurrence,
    parts: &mut [&mut Performance],
    scene: &Scene,
    quantize: Quantize,
) -> Result<Launch, LaunchError> {
    let shared: Vec<_> = parts.iter().map(|part| &**part).collect();
    let launch = would_land(song, heard, &shared, scene, quantize)?;
    for part in parts {
        part.commit(song, scene, launch.position)?;
    }
    Ok(launch)
}

/// Where a scene would land if it were launched now.
pub(crate) fn would_land(
    song: &Song,
    heard: Occurrence,
    parts: &[&Performance],
    scene: &Scene,
    quantize: Quantize,
) -> Result<Launch, OutOfRange> {
    let actions = scene.0.iter().enumerate().take(song.track_count());
    let affected = actions.filter(|(_, action)| **action != Action::Leave);
    let affected: Vec<_> = affected.map(|(track, _)| track).collect();
    let open = |&track: &usize| parts.iter().map(|part| part.played_to(track)).max();
    let open: Vec<_> = affected.iter().filter_map(open).collect();
    // All parts play the same song in the same way.
    let route = parts.first().ok_or(OutOfRange)?.route();
    let mut launch = land(song, route, heard, &open, quantize)?;
    launch.held_by = launch.held_by.map(|path| affected[path]);
    Ok(launch)
}

/// Turn a control in every part at once, landing the way a launch does.
pub(crate) fn turn(
    song: &Song,
    heard: Occurrence,
    parts: &mut [&mut Performance],
    (control, value): (usize, Option<f64>),
    quantize: Quantize,
) -> Result<Launch, TurnError> {
    if control >= song.control_count() {
        return Err(TurnError::NoSuchControl);
    }
    let open = parts
        .iter()
        .map(|part| part.control_played_to(control))
        .max();
    let route = parts.first().ok_or(TurnError::OutOfRange)?.route();
    let landed = land(song, route, heard, open.as_slice(), quantize);
    let mut launch = landed.map_err(|OutOfRange| TurnError::OutOfRange)?;
    launch.held_by = launch.held_by.map(|_| control);
    for part in parts {
        match value {
            Some(value) => part.turn(song, control, value, launch.position)?,
            None => part.release(song, control, launch.position)?,
        }
    }
    Ok(launch)
}

/// When something asked for now can land, given the first frame of the song that
/// each part it touches has not played yet. Everything is counted from beat 0.
fn land(
    song: &Song,
    route: &Route,
    heard: Occurrence,
    open: &[Occurrence],
    quantize: Quantize,
) -> Result<Launch, OutOfRange> {
    let origin = RenderFrame::new(0);
    let grid = match quantize {
        Quantize::Off => Grid::every_frame(origin, route),
        Quantize::Beats(beats) => Grid::new(origin, route, beats).ok_or(OutOfRange)?,
        Quantize::Bar => Grid::bars(origin, route, song.meters()),
    };
    let reach = |open: &Occurrence| {
        Ok(Reach {
            first_editable: open.arrives(Latency::ZERO)?,
            lead: Latency::ZERO,
        })
    };
    let reaches: Vec<_> = open.iter().map(reach).collect::<Result<_, OutOfRange>>()?;
    commit_launch(&reaches, heard.arrives(Latency::ZERO)?, grid)
}

/// The same launch by the frames a listener counts, who hears this frame of the
/// song first.
pub(crate) fn as_heard(launch: Launch, first: Occurrence) -> Result<Launch, OutOfRange> {
    let heard = |frame: RenderFrame| {
        let frame = frame.get().checked_sub(first.get()).ok_or(OutOfRange)?;
        Ok(RenderFrame::new(frame))
    };
    Ok(Launch {
        frame: heard(launch.frame)?,
        earliest: launch.earliest.map(heard).transpose()?,
        ..launch
    })
}
