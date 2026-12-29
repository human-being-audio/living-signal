//! The player settles ownership in the same order as the requests.
//! That includes a knob whose pickup is known only here.

use std::collections::HashSet;

use headless::Quantize;
use project::Id;

use super::{Reply, Run};
use crate::Touch;

#[derive(Clone, Copy)]
pub(crate) enum Finish {
    Return,
    Restore(f64),
    Hold,
}

#[derive(Clone, Copy)]
pub(crate) enum Hand {
    Move(Touch, f64),
    Lift(Touch, Finish),
    Write(Id),
    EditorTouch(Id, bool),
    Return(Option<Id>),
}

impl Run {
    pub(super) fn hand(&mut self, hand: Hand) {
        let song = self.player.song();
        match hand {
            Hand::EditorTouch(id, touch) => self.player.editor_touch(id.get(), touch),
            Hand::Move(touch, value) => {
                if let Some(control) = song.control_called(touch.lane.get()) {
                    self.take(control, value, Some(touch));
                }
            }
            Hand::Lift(touch, end) => {
                let id = touch.lane.get();
                if self.owners.get(&id) == Some(&touch)
                    && let Some(control) = song.control_called(id)
                {
                    self.owners.remove(&id);
                    match end {
                        Finish::Return => self.release(control),
                        Finish::Restore(value) => self.turn(control, value),
                        Finish::Hold => {}
                    }
                }
            }
            Hand::Write(id) => {
                if let Some(control) = song.control_called(id.get())
                    && let Some(value) = self.player.knob(control)
                {
                    self.turn(control, value);
                }
            }
            Hand::Return(Some(id)) => {
                if let Some(control) = song.control_called(id.get()) {
                    self.release(control);
                }
            }
            Hand::Return(None) => {
                for control in 0..song.control_count() {
                    self.release(control);
                }
            }
        }
    }

    pub(super) fn turn(&mut self, control: usize, value: f64) {
        self.take(control, value, None);
    }

    fn take(&mut self, control: usize, value: f64, touch: Option<Touch>) {
        if control >= self.player.song().control_count() {
            return;
        }
        match self.player.turn(control, value, Quantize::Off) {
            Ok(_) => {
                let id = self.player.song().control_id(control);
                self.touched = true;
                if let Some(touch) = touch {
                    self.owners.insert(id, touch);
                } else {
                    self.owners.remove(&id);
                }
            }
            Err(error) => self.reply(Reply::Refused(error.to_string())),
        }
    }

    fn release(&mut self, control: usize) {
        if self.player.held_control(control).is_none() {
            return;
        }
        match self.player.release(control, Quantize::Off) {
            Ok(_) => {
                self.owners.remove(&self.player.song().control_id(control));
            }
            Err(error) => self.reply(Reply::Refused(error.to_string())),
        }
    }

    /// Let go while both versions of the player can still take the
    /// release. Undo will find the earlier turns, with no hand down.
    pub(super) fn let_go_of_missing(&mut self, next: &model::Song) {
        if !self.touched {
            return;
        }
        let ids = (0..next.control_count()).map(|i| next.control_id(i));
        let keep: HashSet<_> = ids.collect();
        for control in 0..self.player.song().control_count() {
            if self.player.held_control(control).is_some()
                && !keep.contains(&self.player.song().control_id(control))
            {
                self.release(control);
            }
        }
    }
}

impl Run {
    pub(crate) fn set_editors(&mut self, touch: Vec<u64>) {
        self.editor_ranges();
        for lane in touch {
            self.player.editor_touch(lane, true);
        }
    }

    pub(super) fn editor_ranges(&mut self) {
        let song = self.player.song();
        let knobs = self.knobs.iter().take(song.control_count()).enumerate();
        let ranges: Vec<_> = knobs
            .map(|(i, k)| (song.control_id(i), [k.least, k.most]))
            .collect();
        self.player.editor_ranges(ranges);
    }

    pub(super) fn editors(&mut self) {
        let changes = self.player.editor_changes();
        if changes.lost {
            self.reply(Reply::Refused(
                "Some plugin movements could not be recorded.".into(),
            ));
        }
        for lane in changes.taken {
            self.touched = true;
            self.owners.remove(&lane);
        }
        for turn in changes.stopped {
            self.reply(Reply::Editor(turn));
        }
    }
}
