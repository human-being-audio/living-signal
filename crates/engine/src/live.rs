//! The live engine: Leyline underneath, our contract on top. No Leyline type
//! leaves this file.

mod build;
mod node;
#[cfg(test)]
mod tests;

use std::{
    collections::VecDeque,
    fmt,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    time::Instant,
};

use leyline::{Io, SendError, Time};
use timing::{
    AcceptedPlan, Beat, Block, Latency, Loop, NodeId, Occurrence, OutOfRange, Pulse, RenderFrame,
};

use crate::{
    course::Course,
    crew::{Crew, Table},
    engine::{Buffers, Engine, PrepareError, RenderError, Schedule, ScheduleError, Start},
    processor::{Frame, Payload, Processor, SILENCE},
    render::due,
    rest::Rest,
    seat::Turns,
    stop::Stop,
};
use build::{build, entry, ours};
use node::Node;

/// Set an accepted plan up on Leyline, as one half that is told what to play and
/// one that plays it. The two can live on different threads and never wait for
/// each other. The audio half keeps sole ownership of each local processor.
/// A helper could be descheduled while holding its only copy.
///
/// Leyline works out its own delays. Before anything plays, they are compared
/// with the plan that our checker accepted.
///
/// # Errors
/// The processors or the buffers do not fit the plan, or Leyline would not play
/// it as the plan says.
pub fn split(
    plan: AcceptedPlan,
    processors: Vec<Box<dyn Processor>>,
    start: &Start,
    buffers: Buffers,
    speakers: NodeId,
) -> Result<(Controls, Sound), PrepareError> {
    let (controls, sound, _) = build(plan, processors, start, buffers, Some(speakers))?;
    Ok((controls, sound))
}

/// The half that is told what to play. It belongs on an ordinary thread.
pub struct Controls {
    plan: AcceptedPlan,
    control: leyline::Control<Node>,
    /// The latency of the whole graph, as Leyline counts it.
    total: Latency,
    /// When each node's scheduled events come due.
    waiting: Vec<VecDeque<RenderFrame>>,
    buffers: Buffers,
    first: RenderFrame,
    shared: Arc<Shared>,
    turns: Turns,
    /// The song has been asked to stop.
    is_stopping: bool,
    /// Which processors have a separate job entry in an offline graph.
    heavy: Box<[bool]>,
}

/// The audio half. A split engine runs its local devices here, without
/// handing mutable state to a helper.
pub struct Sound {
    audio: leyline::Audio<Node>,
    longest_block: usize,
    /// Leyline keeps the two sides apart.
    sides: [Box<[f32]>; 2],
    first: RenderFrame,
    /// The song as the speakers hear it. `None` offline, where nobody listens along.
    heard: Option<Heard>,
    /// What it played last.
    last: [RenderFrame; 2],
    stop: Arc<Stop>,
    rest: Arc<Rest>,
    /// How much had been sent to it before what it played last.
    sent: u32,
    shared: Arc<Shared>,
}

/// The song as the speakers hear it.
struct Heard {
    course: Course,
    /// How late that is.
    behind: Latency,
    /// How long after frame 0 the song starts.
    pre_roll: u32,
}

/// How it is going.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Health {
    /// Why it stopped, if it has. Everything is silent from then on.
    pub stopped: Option<RenderError>,
    /// The first device that was silenced, because what it put out was not a
    /// number.
    pub silenced: Option<NodeId>,
    /// Events that arrived too late to be exact, and were played at once.
    pub late: u32,
}

/// What both halves can see.
#[derive(Debug)]
struct Shared {
    /// Live, a late note is better than none. Offline, it is an error.
    strict: bool,
    stopped: OnceLock<RenderError>,
    silenced: OnceLock<NodeId>,
    late: AtomicU32,
    /// Per device, room for gestures that have not reached it yet.
    hands: Box<[AtomicU32]>,
}

/// Both halves together for offline rendering. Only here can a local
/// processor wait on another thread.
pub struct Live {
    controls: Controls,
    sound: Sound,
    silent: Box<[Frame]>,
    next: RenderFrame,
    failed: Option<RenderError>,
    table: Arc<Table>,
    /// How long a frame lasts, in seconds.
    frame: f32,
}

impl fmt::Debug for Live {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Live")
            .field("controls", &self.controls)
            .field("next", &self.next)
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Controls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("Controls");
        debug
            .field("plan", &self.plan)
            .field("shared", &self.shared)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Sound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sound")
            .field("shared", &self.shared)
            .finish_non_exhaustive()
    }
}

/// How many channels every connection has.
const CHANNELS: u16 = 2;

/// An event on its way, carrying the moment it belongs to.
#[derive(Clone, Copy)]
struct Moving {
    occurrence: Occurrence,
    payload: Payload,
    /// It stops with the song.
    is_of_song: bool,
    /// One place is returned when the device receives it.
    by_hand: bool,
}

impl Sound {
    /// The next frame to be played.
    #[must_use]
    pub fn next(&self) -> RenderFrame {
        ours(self.first, self.audio.frame()).unwrap_or(RenderFrame::new(i64::MAX))
    }

    /// Fill `out` with what comes next, whatever its length.
    pub fn play(&mut self, out: &mut [Frame]) {
        let (next, sent) = (self.next(), self.rest.sent());
        let has_stopped = self.stop.settle(next);
        if has_stopped || sent != self.sent {
            self.sent = sent;
            self.rest.keep_up(next);
        }
        self.follow(next, out.len());
        for block in out.chunks_mut(self.longest_block) {
            let [left, right] = &mut self.sides;
            let (left, right) = (&mut left[..block.len()], &mut right[..block.len()]);
            self.audio
                .process(Io::new(block.len(), &[], &mut [left, right]));
            let sides = left.iter().zip(right);
            for (frame, (left, right)) in block.iter_mut().zip(sides) {
                *frame = [*left, *right];
            }
        }
        if self.shared.stopped.get().is_some() {
            out.fill(SILENCE);
        }
    }

    /// Every beat of the song that is heard in what it played last: how many frames
    /// from the start of that, and which it is, counted from the song's own first beat.
    /// The speakers hear the song later than any device before them, and this is their
    /// time.
    pub fn beats(&self) -> impl Iterator<Item = (usize, Beat)> {
        let heard = self.heard.iter();
        let heard = heard.filter(|_| self.shared.stopped.get().is_none());
        heard.flat_map(|heard| {
            let [from, end] = self.last.map(|frame| frame.occurrence(heard.behind));
            let beats = from.ok().zip(end.ok()).map(|(from, end)| {
                let place = move |beat: Beat| {
                    let at = beat.on.get().checked_sub(from.get())?;
                    let on = beat.on.get().checked_sub(heard.pre_roll.into())?;
                    let on = Occurrence::new(on);
                    Some((usize::try_from(at).ok()?, Beat { on, ..beat }))
                };
                heard.course.beats(from, end).filter_map(place)
            });
            beats.into_iter().flatten()
        })
    }

    /// Come as far with the song as the speakers will have after so many frames.
    fn follow(&mut self, next: RenderFrame, frames: usize) {
        let end = i64::try_from(frames).unwrap_or(i64::MAX);
        let end = RenderFrame::new(next.get().saturating_add(end));
        self.last = [next, end];
        if let Some(Heard { course, behind, .. }) = &mut self.heard
            && let (Ok(first), Ok(end)) = (next.occurrence(*behind), end.occurrence(*behind))
        {
            course.forget_before(first);
            // What the speakers can't follow stops the engine, and then there is nothing
            // to hear.
            let _stops = course.follow(first, end);
        }
    }
}

#[expect(clippy::cast_precision_loss, reason = "it is only an estimate")]
const fn rate(frames: u32) -> f32 {
    frames as f32
}

impl Drop for Live {
    fn drop(&mut self) {
        if let Some(crew) = self.table.crew() {
            crew.leave(&self.table);
        }
    }
}

impl Sound {
    /// Whether the song has stopped.
    #[must_use]
    pub fn has_stopped(&self) -> bool {
        self.stop.is_asked()
    }

    /// Whether any of the song was played, or will be. One that was stopped before
    /// it played anything never rolls.
    #[must_use]
    pub fn rolls(&self) -> bool {
        self.stop.lets_roll(self.next())
    }

    /// Whether the song has stopped, nothing that was heard since can still come
    /// out, and nothing new has been sent. It would only play silence, so it can
    /// be left alone until this is no longer so.
    #[must_use]
    pub fn is_quiet(&self) -> bool {
        self.stop.at().is_some() && self.rest.sent() == self.sent && self.rest.is_quiet(self.next())
    }
}

impl Controls {
    /// Whether nothing has been heard or sent for so long that nothing can come
    /// of it. Only an engine whose song has stopped ever is.
    #[must_use]
    pub fn is_quiet(&self) -> bool {
        self.is_stopping && self.turns.rest.is_quiet(self.next())
    }

    #[must_use]
    pub fn health(&self) -> Health {
        Health {
            stopped: self.shared.stopped.get().copied(),
            silenced: self.shared.silenced.get().copied(),
            late: self.shared.late.load(Ordering::Relaxed),
        }
    }

    /// Free what the audio thread is done with.
    pub fn collect(&mut self) {
        self.control.collect();
    }

    fn send(
        &mut self,
        node: NodeId,
        occurrence: Occurrence,
        payload: Payload,
        next: RenderFrame,
    ) -> Result<(), ScheduleError> {
        let earliest = if self.shared.strict {
            next
        } else {
            RenderFrame::new(i64::MIN)
        };
        let due = due(&self.plan, node, occurrence, earliest)?;
        let waiting = &mut self.waiting[node.index()];
        while waiting.front().is_some_and(|&due| due < next) {
            waiting.pop_front();
        }
        if waiting.back().is_some_and(|&last| due < last) {
            return Err(ScheduleError::OutOfOrder);
        }
        if self
            .buffers
            .are_full((waiting.len(), |at| waiting[at]), due)
        {
            return Err(ScheduleError::Full);
        }
        // Said as the moment it is heard, so that it still belongs to the same
        // moment if the graph's latency changes before it arrives.
        let heard = occurrence
            .arrives(self.total)
            .map_err(|OutOfRange| ScheduleError::OutOfRange)?;
        let heard = heard
            .get()
            .checked_sub(self.first.get())
            .ok_or(ScheduleError::OutOfRange)?;
        let heard = u64::try_from(heard).map_err(|_| ScheduleError::TooLate)?;
        let moving = Moving {
            occurrence,
            payload,
            is_of_song: !self.is_stopping,
            by_hand: false,
        };
        self.deliver(node, moving, Time::Heard(heard))?;
        self.waiting[node.index()].push_back(due);
        Ok(())
    }
}

impl Controls {
    /// How many more things can be sent. Only what is sent from here takes up room, so
    /// there is no less of it until then.
    #[must_use]
    pub fn room(&self) -> u32 {
        self.control.room()
    }

    /// Can a key go down with room for all held keys to come up? Count the
    /// gestures still to be sent with the song too. Only the sender can spend
    /// a place. Two engines can therefore both be checked first.
    #[must_use]
    pub fn can_press(&self, node: NodeId, pending: usize) -> bool {
        let pending = u32::try_from(pending).unwrap_or(u32::MAX);
        let keep = pending.saturating_add(u32::from(touch::KEYS));
        self.room() >= 2
            && self
                .shared
                .hands
                .get(node.index())
                .is_some_and(|room| room.load(Ordering::Relaxed) > keep)
    }

    /// Like [`Self::play_now`], leaving room in the same block for the song
    /// and its stop, even at a remote device. Retry releases that do not fit.
    ///
    /// # Errors
    /// As for [`Self::play_now`]. When a key goes down it needs room to come up.
    pub fn play_by_hand(
        &mut self,
        node: NodeId,
        at: RenderFrame,
        payload: Payload,
    ) -> Result<(), ScheduleError> {
        let room = self
            .shared
            .hands
            .get(node.index())
            .ok_or(ScheduleError::UnknownNode)?;
        if room.load(Ordering::Relaxed) == 0
            || (matches!(payload, Payload::NoteOn { .. }) && !self.can_press(node, 0))
        {
            return Err(ScheduleError::Full);
        }
        room.fetch_sub(1, Ordering::Relaxed);
        let sent = self.now(node, at, payload, true);
        if sent.is_err() {
            self.shared.hands[node.index()].fetch_add(1, Ordering::Relaxed);
        }
        sent
    }

    /// Have a node receive something on a frame of its own, or as soon as it can
    /// if that has gone by. It may come before what is already waiting, so this
    /// is for hands, which can't be known ahead.
    ///
    /// # Errors
    /// The node cannot receive anything more yet. Nothing changes.
    pub fn play_now(
        &mut self,
        node: NodeId,
        at: RenderFrame,
        payload: Payload,
    ) -> Result<(), ScheduleError> {
        self.now(node, at, payload, false)
    }

    fn now(
        &mut self,
        node: NodeId,
        at: RenderFrame,
        payload: Payload,
        by_hand: bool,
    ) -> Result<(), ScheduleError> {
        let planned = self.plan.plan().nodes.get(node.index());
        let behind = planned.ok_or(ScheduleError::UnknownNode)?.input_latency;
        let occurrence = at
            .occurrence(behind)
            .map_err(|OutOfRange| ScheduleError::OutOfRange)?;
        let moving = Moving {
            occurrence,
            payload,
            is_of_song: !self.is_stopping,
            by_hand,
        };
        let frame = at.get().checked_sub(self.first.get());
        let when = match frame.and_then(|frame| u64::try_from(frame).ok()) {
            Some(frame) if at > self.next() => Time::Processing(frame),
            _ => Time::Now,
        };
        self.deliver(node, moving, when)
    }

    fn deliver(&mut self, node: NodeId, moving: Moving, when: Time) -> Result<(), ScheduleError> {
        let port = self.plan.graph().nodes[node.index()].inputs.len();
        let port = u16::try_from(port).map_err(|_| ScheduleError::OutOfRange)?;
        let entry = entry(node, &self.heavy);
        let sent = self.control.send(entry, port, moving, when);
        self.turns.rest.send();
        sent.map_err(|error| match error {
            SendError::QueueFull | SendError::RoomFull => ScheduleError::Full,
            _ => ScheduleError::UnknownNode,
        })
    }
}

impl Schedule for Controls {
    /// The audio thread can already be a block further on.
    fn next(&self) -> RenderFrame {
        ours(self.first, self.control.status().frame).unwrap_or(RenderFrame::new(i64::MAX))
    }

    fn plan(&self) -> &AcceptedPlan {
        &self.plan
    }

    /// An event for a moment that has passed is played at once, and counted.
    fn schedule(
        &mut self,
        node: NodeId,
        occurrence: Occurrence,
        payload: Payload,
    ) -> Result<(), ScheduleError> {
        self.send(node, occurrence, payload, self.next())
    }

    fn change_loop(
        &mut self,
        from: Occurrence,
        looping: Option<Loop>,
    ) -> Result<(), ScheduleError> {
        let (next, teller) = (self.next(), &mut self.turns.teller);
        teller.change_loop((from, looping), &self.plan, next)
    }

    fn change_pulse(&mut self, from: Occurrence, pulse: &Pulse) -> Result<(), ScheduleError> {
        let (next, teller) = (self.next(), &mut self.turns.teller);
        teller.change_pulse((from, pulse), &self.plan, next)
    }

    fn stop(&mut self) {
        self.is_stopping = true;
        self.turns.stop.ask();
    }
}

impl Live {
    /// Set everything up, so that rendering itself needs no memory.
    ///
    /// # Errors
    /// As for [`split`].
    pub fn new(
        plan: AcceptedPlan,
        processors: Vec<Box<dyn Processor>>,
        start: &Start,
        buffers: Buffers,
    ) -> Result<Self, PrepareError> {
        let (controls, sound, table) = build(plan, processors, start, buffers, None)?;
        Ok(Self {
            controls,
            sound,
            silent: vec![SILENCE; buffers.block as usize].into(),
            next: start.first,
            failed: None,
            table,
            frame: 1.0 / rate(start.pulse.tempo.sample_rate()),
        })
    }

    fn render_block(&mut self, frames: u32) -> Result<(), RenderError> {
        let silent = self
            .silent
            .get_mut(..frames as usize)
            .ok_or(RenderError::BlockTooLong)?;
        let block = Block::new(self.next, frames)?;
        let began = Instant::now();
        self.sound.play(silent);
        if let Some(crew) = self.table.crew() {
            self.table.clear();
            let time = self.frame * rate(frames.max(1));
            let share = began.elapsed().as_secs_f32() / time;
            let before = self.table.helped.load(Ordering::Relaxed);
            let is_worth_it = crew.is_worth_it(share, before);
            self.table.helped.store(is_worth_it, Ordering::Relaxed);
        }
        debug_assert!(
            silent.iter().flatten().all(|&sample| sample == 0.0),
            "nothing sounds here"
        );
        self.controls.collect();
        if let Some(error) = self.controls.health().stopped {
            return Err(error);
        }
        self.next = block.end();
        Ok(())
    }
}

impl Schedule for Live {
    fn next(&self) -> RenderFrame {
        self.next
    }

    fn plan(&self) -> &AcceptedPlan {
        &self.controls.plan
    }

    fn schedule(
        &mut self,
        node: NodeId,
        occurrence: Occurrence,
        payload: Payload,
    ) -> Result<(), ScheduleError> {
        self.controls.send(node, occurrence, payload, self.next)
    }

    fn change_loop(
        &mut self,
        from: Occurrence,
        looping: Option<Loop>,
    ) -> Result<(), ScheduleError> {
        self.controls.change_loop(from, looping)
    }

    fn change_pulse(&mut self, from: Occurrence, pulse: &Pulse) -> Result<(), ScheduleError> {
        self.controls.change_pulse(from, pulse)
    }

    fn stop(&mut self) {
        self.controls.stop();
    }
}

impl Engine for Live {
    fn render(&mut self, frames: u32) -> Result<(), RenderError> {
        let result = self.failed.map_or_else(|| self.render_block(frames), Err);
        self.failed = result.err();
        result
    }

    /// It is helped from the second block on.
    fn hire(&self, crew: &Arc<Crew>) {
        crew.join(&self.table);
    }
}
