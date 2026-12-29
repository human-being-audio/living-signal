//! Points that are pulled, typed, added and deleted.

use rune::{Drag, Key, KeyEvent, Phase, Tx};
use studio::Setting;
use timing::Quarters;

use super::{
    Change, Dot, Lane,
    drawn::{DRAWN, EDGE},
    number, small,
};
use crate::{
    Window,
    arrangement::SLIP,
    bars::Snap,
    mixer::{Knob, speed},
    notes::beats,
};

/// What can be taken of a mark, how far before its beat that begins, and how wide the
/// button beside it is.
pub(super) const GRIP: f32 = 10.0;

/// What a control goes by with one key, as a share of all of it.
const KEYED: f64 = 0.01;

/// A point that is being pulled or typed. The song has not changed yet.
pub(crate) struct Pulled {
    pub(super) lane: Lane,
    pub(super) point: usize,
    pub(super) before: Dot,
    pub(super) now: Dot,
    way: Option<Way>,
    pub(super) typed: String,
}

/// A point goes in one direction at a time, or no hand could move it without making it
/// a little faster as well.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Time,
    Value,
}

impl Window {
    pub(super) fn pulled(&self, lane: Lane) -> Option<&Pulled> {
        let pulled = self.arranged.pulled.as_ref();
        pulled.filter(|pulled| pulled.lane == lane)
    }

    /// Where a value goes that is pulled up this many points.
    fn raised(&self, lane: Lane, value: f64, points: f32, fine: bool) -> f64 {
        match lane {
            Lane::Tempo => {
                let before = speed(small(value));
                let pulled = Knob::Tempo.pulled(before, points, fine);
                if pulled == before {
                    value
                } else {
                    number(pulled)
                }
            }
            Lane::Control(_) if points == 0.0 => value,
            Lane::Control(control) => {
                let knob = self.knob(control);
                let by = f64::from(points / (DRAWN - 2.0 * EDGE)) * if fine { 0.1 } else { 1.0 };
                knob.at(knob.share(value) + by)
            }
        }
    }

    /// The same with one press of a key.
    fn stepped(&self, lane: Lane, value: f64, up: bool, fine: bool) -> f64 {
        let way = if up { 1.0 } else { -1.0 };
        match lane {
            Lane::Tempo => {
                let step = if fine { 0.1 } else { 1.0 };
                number(Knob::Tempo.within(small(value) + way * step))
            }
            Lane::Control(control) => {
                let knob = self.knob(control);
                knob.at(knob.share(value) + f64::from(way) * keyed(&knob, fine))
            }
        }
    }

    /// Put a point on a beat, in the middle of whatever goes on there.
    pub(super) fn add_point(&mut self, lane: Lane, at: Quarters, value: Option<f64>, tx: &mut Tx) {
        let dots = self.written(lane);
        let before = dots.partition_point(|dot| dot.at <= at).checked_sub(1);
        let mut point = before.unwrap_or(0);
        let is_there = before.is_some_and(|before| dots[before].at == at);
        if !is_there || value.is_some() {
            let there = match lane {
                // It is written to a hundredth, like whatever is typed.
                Lane::Tempo => Some(number(speed(beats(self.studio.speed_at(at))))),
                Lane::Control(control) => {
                    let control = self.studio.project().controls.get(control);
                    let there =
                        control.and_then(|control| self.studio.project().control_at(control, at));
                    there.or(dots.first().map(|first| first.value))
                }
            };
            let usual = || match lane {
                Lane::Tempo => 120.0,
                Lane::Control(control) => self.knob(control).usual,
            };
            let value = value.or(there).unwrap_or_else(usual);
            // If it is in a line, that goes on.
            let goes = before.or(Some(0)).and_then(|before| dots.get(before));
            let goes = goes.is_some_and(|before| before.goes);
            self.change_lane(lane, Change::Add(Dot { at, value, goes }));
            point = before.map_or(0, |before| before + usize::from(!is_there));
        }
        tx.focus(lane.mark(point, self), false);
    }

    fn remove_point(&mut self, lane: Lane, point: usize, tx: &mut Tx) {
        // The song always goes at some speed. A plugin can do without being told.
        if point > 0 || lane != Lane::Tempo {
            self.change_lane(lane, Change::Remove(point));
            tx.focus(lane.key(self), false);
        }
    }

    /// Where a point can go: as far as the ones before and after it. The first tempo is
    /// where the song begins.
    pub(super) fn within(&self, lane: Lane, point: usize, at: Quarters) -> Quarters {
        let dots = self.written(lane);
        if lane == Lane::Tempo && point == 0 {
            return Quarters::ZERO;
        }
        let before = point.checked_sub(1).map(|before| dots[before].at);
        let after = dots.get(point + 1).map(|after| after.at);
        at.min(after.unwrap_or(at))
            .max(before.unwrap_or(Quarters::ZERO))
    }

    pub(super) fn pull_point(&mut self, lane: Lane, point: usize, drag: &Drag, tx: &mut Tx) {
        let Some(&before) = self.written(lane).get(point) else {
            return;
        };
        match drag.phase {
            Phase::Down if drag.clicks == 2 => self.remove_point(lane, point, tx),
            Phase::Down => {
                self.arranged.selected.clear();
                self.hold_point(lane, point, before, String::new());
            }
            Phase::Move => {
                let fine = drag.press_mods.shift;
                let snap = if fine {
                    Snap::Sixteenth
                } else {
                    self.pointer_snap(drag.press_mods.alt)
                };
                let by = drag.dx / self.arranged.beat();
                let at = snap.pulled(self.studio.meters(), before.at, by);
                let at = self.within(lane, point, at);
                let value = self.raised(lane, before.value, -drag.dy, fine);
                let Some(pulled) = &mut self.arranged.pulled else {
                    return;
                };
                if pulled.way.is_none() && drag.dx.abs().max(drag.dy.abs()) >= SLIP {
                    let is_value = drag.dy.abs() > drag.dx.abs();
                    pulled.way = Some(if is_value { Way::Value } else { Way::Time });
                }
                pulled.now = match pulled.way {
                    None => before,
                    Some(Way::Time) => Dot { at, ..before },
                    Some(Way::Value) => Dot { value, ..before },
                };
            }
            Phase::Up => {
                let pulled = self.arranged.pulled.take();
                let pulled = pulled.filter(|pulled| pulled.now != pulled.before);
                if let Some(pulled) = pulled.filter(|_| !drag.cancelled()) {
                    let Dot { at, value, .. } = pulled.now;
                    self.change_lane(lane, Change::Move { point, at, value });
                }
            }
        }
    }

    /// Arrows, typing a number and deleting, for the mark that has the focus.
    pub(super) fn key_on_point(
        &mut self,
        lane: Lane,
        point: usize,
        key: &KeyEvent,
        tx: &mut Tx,
    ) -> bool {
        let Some(&before) = self.written(lane).get(point) else {
            return false;
        };
        let typed = self.arranged.pulled.take();
        let mut typed = typed.map_or_else(String::new, |pulled| pulled.typed);
        let (fine, Dot { at, value: now, .. }) = (key.mods.shift, before);
        let snap = if fine {
            Snap::Sixteenth
        } else {
            self.clip_snap()
        };
        let later = |steps| snap.later(self.studio.meters(), at, steps);
        let (at, value) = match &key.key {
            Key::Left => (self.within(lane, point, later(-1)), now),
            Key::Right => (self.within(lane, point, later(1)), now),
            Key::Up => (at, self.stepped(lane, now, true, fine)),
            Key::Down => (at, self.stepped(lane, now, false, fine)),
            Key::Enter if !typed.is_empty() => (at, self.understand(lane, &typed).unwrap_or(now)),
            Key::Text(text) if is_number(text) => {
                typed.push_str(text);
                self.hold_point(lane, point, before, typed);
                return true;
            }
            Key::Backspace if typed.pop().is_some() => {
                self.hold_point(lane, point, before, typed);
                return true;
            }
            Key::Delete | Key::Backspace => {
                self.remove_point(lane, point, tx);
                return true;
            }
            Key::Escape if !typed.is_empty() => return true,
            _ => return false,
        };
        self.change_lane(lane, Change::Move { point, at, value });
        true
    }

    fn hold_point(&mut self, lane: Lane, point: usize, before: Dot, typed: String) {
        self.arranged.pulled = Some(Pulled {
            lane,
            point,
            before,
            now: before,
            way: None,
            typed,
        });
    }

    /// Let go of a point that is not there any more, after an undo for one.
    pub(crate) fn tidy_lanes(&mut self) {
        let is_gone = self.arranged.pulled.as_ref().is_some_and(|pulled| {
            let written = self.written(pulled.lane);
            written.get(pulled.point) != Some(&pulled.before)
        });
        if is_gone {
            self.arranged.pulled = None;
        }
    }
}

/// How far one key turns something, as a share of all of it.
pub(crate) fn keyed(knob: &Setting, fine: bool) -> f64 {
    if knob.steps > 0 {
        1.0 / f64::from(knob.steps)
    } else if fine {
        KEYED / 10.0
    } else {
        KEYED
    }
}

/// Whether somebody types a number with it.
pub(crate) fn is_number(text: &str) -> bool {
    text.chars()
        .all(|letter| letter.is_ascii_digit() || letter == '.' || letter == '-')
}
