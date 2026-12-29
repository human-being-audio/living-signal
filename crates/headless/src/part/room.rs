//! A note rack turns one strike into several. A release is free
//! because each possible strike has paid for its own already.

use std::collections::{HashMap, VecDeque};

use engine::{Buffers, Payload, ScheduleError};
use timing::{AcceptedPlan, NodeId, Occurrence, RenderFrame};

use crate::{Rig, SessionError, devices::Air};

#[derive(Clone, Debug, Default)]
pub(super) struct Room(HashMap<NodeId, Split>);

#[derive(Clone, Debug)]
struct Split {
    behind: i64,
    width: i64,
    all: Group,
    hand: Group,
    /// Pressed before the song was handed over. Already counted.
    pending: VecDeque<i64>,
}

#[derive(Clone, Debug)]
struct Group {
    maximum: usize,
    strikes: VecDeque<i64>,
}

impl Group {
    fn new(maximum: usize) -> Self {
        Self {
            maximum,
            strikes: VecDeque::new(),
        }
    }

    /// Consider every window containing the proposed attack. A hand
    /// can play between two events scheduled by the song already.
    fn fits(&self, due: i64, width: i64) -> bool {
        if self.maximum == 0 {
            return false;
        }
        let times = &self.strikes;
        if times.len() < self.maximum {
            return true;
        }
        let first = times.partition_point(|&t| due.saturating_sub(t) >= width);
        let end = times.partition_point(|&t| t.saturating_sub(due) < width);
        (first + self.maximum..=end)
            .all(|past| times[past - 1].saturating_sub(times[past - self.maximum]) >= width)
    }

    fn add(&mut self, due: i64) {
        let at = self.strikes.partition_point(|&at| at <= due);
        self.strikes.insert(at, due);
    }
}

impl Split {
    fn clear(&mut self, next: RenderFrame) {
        let past = next
            .get()
            .saturating_sub(self.behind)
            .saturating_sub(self.width);
        for times in [
            &mut self.hand.strikes,
            &mut self.all.strikes,
            &mut self.pending,
        ] {
            let delivered = times.partition_point(|&at| at <= past);
            times.drain(..delivered);
        }
    }
}

impl Room {
    pub(super) fn prepare(
        rig: &mut Rig,
        plan: &AcceptedPlan,
        buffers: Buffers,
    ) -> Result<Self, SessionError> {
        let mut latest: HashMap<u64, i64> = HashMap::new();
        let latency = |id: NodeId| {
            plan.plan()
                .nodes
                .get(id.index())
                .map(|node| i64::from(node.input_latency.get()))
                .ok_or(SessionError::WrongTracks)
        };
        for (&node, &track) in &rig.receivers {
            let device = rig
                .devices
                .get_mut(node.index())
                .ok_or(SessionError::WrongTracks)?;
            let inner = std::mem::replace(device, Box::new(Air));
            *device = engine::receive(inner);
            let last = latest.entry(track).or_default();
            *last = (*last).max(latency(node)?);
        }

        let mut room = Self::default();
        for on in &rig.tracks {
            let Some(&paths) = rig.paths.get(&on.track) else {
                continue;
            };
            let available =
                engine::EVENTS.saturating_sub(buffers.events + usize::from(touch::KEYS));
            let count = available / (2 * paths.max(1));
            let first = latency(on.node)?;
            let last = latest.get(&on.track).copied().unwrap_or(first);
            room.0.insert(
                on.node,
                Split {
                    behind: last,
                    width: (last - first).max(i64::from(super::BLOCK)),
                    all: Group::new(count),
                    pending: VecDeque::new(),
                    hand: Group::new(count.div_ceil(2)),
                },
            );
        }
        Ok(room)
    }

    pub(super) fn clear(&mut self, next: RenderFrame) {
        for split in self.0.values_mut() {
            split.clear(next);
        }
    }

    pub(super) fn can_press(&mut self, node: NodeId, when: Occurrence, now: RenderFrame) -> bool {
        let Some(split) = self.0.get_mut(&node) else {
            return true;
        };
        split.clear(now);
        split.hand.fits(when.get(), split.width) && split.all.fits(when.get(), split.width)
    }

    /// Both parts have room and the key was accepted. A note played
    /// ahead of the song will come back through admit as well.
    pub(super) fn pressed(&mut self, node: NodeId, when: Occurrence, pending: bool) {
        if let Some(split) = self.0.get_mut(&node) {
            split.hand.add(when.get());
            split.all.add(when.get());
            if pending {
                split.pending.push_back(when.get());
            }
        }
    }

    pub(super) fn admit(
        &mut self,
        node: NodeId,
        when: Occurrence,
        payload: Payload,
        hand: bool,
    ) -> Result<(), ScheduleError> {
        if let Payload::NoteOn { .. } = payload
            && let Some(split) = self.0.get_mut(&node)
        {
            let at = when.get();
            if hand {
                while split.pending.front().is_some_and(|&due| due < at) {
                    split.pending.pop_front();
                }
                if split.pending.front() == Some(&at) {
                    split.pending.pop_front();
                    return Ok(());
                }
            }
            if !split.all.fits(at, split.width) {
                return Err(ScheduleError::Full);
            }
            split.all.add(at);
        }
        Ok(())
    }
}
