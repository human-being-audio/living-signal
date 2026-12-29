//! Who has a lane while the song plays. No choice here belongs in a song.

use std::collections::HashSet;

use project::Id;

use super::{Ask, Studio};
use crate::show::{Finish, Hand};

/// What ends a turn made during playback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Automation {
    /// Return on lifting a fader. A turn with no lift still latches.
    Touch,
    /// Hold until Return or Stop.
    #[default]
    Latch,
    /// Take over from Start, even before the first turn.
    Write,
}

/// A single pull, bound to the lane and the run it began on. Pressing
/// down alone changes nothing. The last hand to move owns the lift.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Touch {
    pub(crate) lane: Id,
    run: u64,
    gesture: Id,
    before: Option<u64>,
}

impl Studio {
    /// How a particular lane is played.
    #[must_use]
    pub fn automation(&self, control: usize) -> Automation {
        let lane = self.project().controls.get(control);
        let mode = lane.and_then(|lane| self.modes.get(&lane.id));
        mode.copied().unwrap_or_default()
    }

    /// Whether the hand currently overrides the lane, including a
    /// turn the player has accepted but nobody has heard yet.
    #[must_use]
    pub fn is_held(&self, control: usize) -> bool {
        let held = self.now.as_ref().and_then(|now| now.held.get(control));
        self.is_playing() && held == Some(&true)
    }

    /// Take hold of a fader during playback. Only a movement will
    /// start a turn, even if someone else is already holding it.
    #[must_use]
    pub fn touch(&self, control: usize) -> Option<Touch> {
        let lane = self.project().controls.get(control)?;
        (self.is_playing() && !self.is_inactive(control)).then(|| Touch {
            lane: lane.id,
            run: self.run,
            gesture: Id::new(),
            before: self.control_value(control).map(f64::to_bits),
        })
    }

    pub(super) fn move_hand(&self, touch: Touch, value: f64) {
        if touch.run != self.run {
            return;
        }
        let mut lanes = self.project().controls.iter();
        if let Some(control) = lanes.position(|lane| lane.id == touch.lane)
            && !self.is_inactive(control)
        {
            self.ask(Ask::Hand(Hand::Move(touch, value)));
        }
    }

    pub(super) fn lift(&self, touch: Touch, cancelled: bool) {
        if touch.run != self.run {
            return;
        }
        let end = if self.modes.get(&touch.lane) == Some(&Automation::Touch) {
            Finish::Return
        } else if cancelled {
            touch
                .before
                .map(f64::from_bits)
                .map_or(Finish::Return, Finish::Restore)
        } else {
            Finish::Hold
        };
        self.ask(Ask::Hand(Hand::Lift(touch, end)));
    }

    pub(super) fn choose_mode(&mut self, lane: Id, mode: Automation) {
        let mut lanes = self.project().controls.iter();
        let Some(control) = lanes.position(|on| on.id == lane) else {
            return;
        };
        if self.is_inactive(control) || self.automation(control) == mode {
            return;
        }
        if mode == Automation::Write {
            if self.control_value(control).is_none() {
                return;
            }
            if self.is_playing() {
                self.ask(Ask::Hand(Hand::Write(lane)));
            }
        }
        if self.is_playing() {
            self.ask(Ask::Hand(Hand::EditorTouch(
                lane,
                mode == Automation::Touch,
            )));
        }
        if mode == Automation::Latch {
            self.modes.remove(&lane);
        } else {
            self.modes.insert(lane, mode);
        }
    }

    pub(super) fn give_back(&mut self, lane: Option<Id>) {
        self.modes
            .retain(|id, mode| *mode != Automation::Write || lane.is_some_and(|only| only != *id));
        if self.is_playing() {
            self.ask(Ask::Hand(Hand::Return(lane)));
        }
    }

    /// A lane can come back on Undo. Never rearm it then.
    pub(super) fn keep_modes(&mut self) {
        if !self.modes.is_empty() {
            let lanes: HashSet<_> = self.project().controls.iter().map(|c| c.id).collect();
            self.modes.retain(|id, _| lanes.contains(id));
        }
    }

    pub(super) fn writing(&self, song: &model::Song, run: u64) -> Vec<(usize, f64)> {
        if run == 0 || self.modes.is_empty() {
            return vec![];
        }
        (0..song.control_count())
            .filter(|&c| self.automation(c) == Automation::Write && !self.is_inactive(c))
            .filter_map(|c| Some((c, song.value_at(c, self.start)?)))
            .collect()
    }
}

impl Studio {
    /// One undo step per gesture in a plugin, even for a long
    /// pause half way through it. A different edit ends the group.
    pub(super) fn editor_turn(&mut self, turn: headless::EditorTurn) {
        if self.is_playing() {
            return;
        }
        let index = self
            .project()
            .controls
            .iter()
            .position(|c| c.id.get() == turn.lane);
        let Some(control) = index.filter(|&c| !self.is_inactive(c)) else {
            return;
        };
        let Some(edit) = self.turned_at_rest(control, turn.value) else {
            return;
        };
        let mut next = self.project().clone();
        next.apply(&edit);
        if next == *self.project() {
            return;
        }
        let continues = !turn.begins && self.editor_turn == Some((turn.lane, self.edits));
        let called = self.project().called(&edit);
        let before = self.edits;
        self.change(&next.clone(), |history| {
            if continues {
                history.go_on(|project| *project = next);
            } else {
                history.edit(called, |project| *project = next);
            }
        });
        if before != self.edits {
            self.editor_turn = Some((turn.lane, self.edits));
        }
    }
}
