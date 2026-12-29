//! A processor can confirm an editor movement inside sound already
//! handed over. Only a future lift uses the normal request path.

use std::collections::{HashMap, HashSet};

use engine::{Movement, Performed, Turn};
use timing::{Occurrence, Quarters};

use super::{Controls, Part, Player};
use crate::Quantize;

/// A change heard while the transport was stopped. Several values
/// in one gesture are one edit.
#[derive(Clone, Copy, Debug)]
pub struct EditorTurn {
    pub lane: u64,
    pub value: f64,
    pub begins: bool,
}

/// Since the last collection by the window or another controller.
#[derive(Debug, Default)]
pub struct EditorChanges {
    /// These controls were taken over by a plugin during playback.
    pub taken: HashSet<u64>,
    /// While stopped the owner of the project makes ordinary edits.
    pub stopped: Vec<EditorTurn>,
    /// At least one gesture could not be followed.
    pub lost: bool,
}

#[derive(Debug, Default)]
pub(super) struct Editors {
    /// A different device, even with the same knob number, cannot
    /// lift this one's hand.
    down: HashMap<u64, Turn>,
    lifting: HashMap<u64, Quarters>,
    touch: HashSet<u64>,
    ranges: HashMap<u64, [f64; 2]>,
    changes: EditorChanges,
}

impl Editors {
    pub(super) fn stopped(&mut self) {
        self.down.clear();
        self.lifting.clear();
        self.changes.taken.clear();
    }

    pub(super) fn yield_to(&mut self, lane: u64) {
        self.down.remove(&lane);
        self.lifting.remove(&lane);
    }

    fn valid(&self, lane: u64, value: f64) -> bool {
        let allowed = |&[lo, hi]: &[f64; 2]| (lo..=hi).contains(&value);
        self.ranges.get(&lane).is_none_or(allowed)
    }

    fn at_rest(&mut self, lane: u64, value: f64, begins: bool) {
        let changes = &mut self.changes;
        if !begins && let Some(last) = changes.stopped.last_mut().filter(|m| m.lane == lane) {
            last.value = value;
        } else if changes.stopped.len() < 1_024 {
            changes.stopped.push(EditorTurn {
                lane,
                value,
                begins,
            });
        } else {
            changes.lost = true;
        }
    }
}

struct Batch {
    turn: Turn,
    events: Vec<(u64, Performed)>,
    lost: bool,
}

fn collect(part: &Part<Controls>, batches: &mut Vec<Batch>) {
    let mut seen = vec![];
    for remote in &part.remotes {
        let turn = &remote.turn;
        let lost = !turn.collect(&mut seen);
        if !lost && seen.is_empty() {
            continue;
        }
        let events = seen
            .drain(..)
            .filter_map(|event| {
                let lane = part.entries.editor(remote.node, event.setting);
                if lane.is_none() {
                    turn.follow(event, i64::MIN);
                }
                Some((lane?, event))
            })
            .collect();
        batches.push(Batch {
            turn: turn.clone(),
            events,
            lost,
        });
    }
}

impl Player {
    /// Lift this lane when the plugin's own gesture ends, as in
    /// Touch. By default its last value holds until release.
    pub fn editor_touch(&mut self, lane: u64, touch: bool) {
        if touch {
            self.editors.touch.insert(lane);
        } else {
            self.editors.touch.remove(&lane);
        }
    }

    /// Limit editor movements to the offered range on each lane.
    /// Replaces the previous list when the song changes.
    pub fn editor_ranges(&mut self, ranges: impl IntoIterator<Item = (u64, [f64; 2])>) {
        self.editors.ranges = ranges.into_iter().collect();
    }

    /// Collect the effects of the editor, also between two calls
    /// to keep up, for example just before Capture.
    #[must_use]
    pub fn editor_changes(&mut self) -> EditorChanges {
        self.listen_to_editors();
        std::mem::take(&mut self.editors.changes)
    }

    pub(super) fn listen_to_editors(&mut self) {
        let mut batches = vec![];
        collect(&self.now, &mut batches);
        if let Some(coming) = &self.coming {
            collect(&coming.part, &mut batches);
        }
        for Batch { turn, events, lost } in batches {
            if lost {
                self.lost_editor(&turn);
            }
            for (lane, event) in events {
                self.receive(&turn, lane, event);
            }
        }
        // A worker can disappear with a hand down. Its last
        // message may never arrive.
        let gone = |(_, owner): &(&u64, &Turn)| {
            let remotes = self.now.remotes.iter();
            let more = self.coming.iter().flat_map(|c| &c.part.remotes);
            !remotes.chain(more).any(|r| r.turn.is_same(owner))
        };
        let missing: Vec<_> = self
            .editors
            .down
            .iter()
            .filter(gone)
            .map(|(&lane, _)| lane)
            .collect();
        for lane in missing {
            self.end_editor(lane, true);
        }
    }

    fn lost_editor(&mut self, turn: &Turn) {
        self.editors.changes.lost = true;
        let down = self.editors.down.iter();
        let held: Vec<_> = down
            .filter_map(|(&id, owner)| owner.is_same(turn).then_some(id))
            .collect();
        for id in held {
            self.end_editor(id, true);
        }
    }

    fn end_editor(&mut self, lane: u64, lost: bool) {
        self.editors.down.remove(&lane);
        self.editors.changes.lost |= lost;
        if !self.is_at_rest
            && (lost || self.editors.touch.contains(&lane))
            && let Some(control) = self.song.control_called(lane)
        {
            match self.change_control(control, None, Quantize::Off) {
                Ok(launch) => {
                    self.editors.lifting.insert(lane, launch.position);
                }
                Err(_) => self.editors.changes.lost = true,
            }
        }
    }

    fn receive(&mut self, turn: &Turn, lane: u64, event: Performed) {
        let own = self
            .editors
            .down
            .get(&lane)
            .is_some_and(|t| t.is_same(turn));
        let Movement::Value(value) = event.movement else {
            if own && event.movement == Movement::End {
                self.end_editor(lane, false);
            }
            return;
        };
        let Some(control) = self.song.control_called(lane) else {
            turn.follow(event, i64::MIN);
            return;
        };
        if !self.editors.valid(lane, value) {
            turn.follow(event, i64::MIN);
            self.lost_editor(turn);
            return;
        }
        if self.is_at_rest {
            self.editors.at_rest(lane, value, !own);
            turn.follow(event, i64::MIN);
        } else if let Some((until, later)) = self.remember(control, event.frame, value) {
            turn.follow(event, until.get());
            self.editors.changes.taken.insert(lane);
            if later {
                return;
            }
        } else {
            turn.follow(event, i64::MIN);
            self.lost_editor(turn);
            return;
        }
        self.editors.down.insert(lane, turn.clone());
    }

    /// The input time is already in performance frames. No part of
    /// the schedule before the common frontier can be withdrawn.
    fn remember(&mut self, control: usize, at: i64, value: f64) -> Option<(Occurrence, bool)> {
        let frame = Occurrence::new(at).max(self.from());
        let lift = self.editors.lifting.remove(&self.song.control_id(control));
        let now = &mut self.now.performance;
        let next = now.observed(control, frame, value, lift).ok()?;
        let mut open = now.control_played_to(control);
        if let Some(coming) = &mut self.coming {
            let other = &mut coming.part.performance;
            other.observed(control, frame, value, lift).ok()?;
            open = open.max(other.control_played_to(control));
        }
        Some((next.map_or(open, |next| open.min(next)), next.is_some()))
    }
}
