//! Points along the Arrangement, and what happens up to the next one. The tempo is one
//! such lane, and every control has another. All of them are edited in the same way.

mod drawn;
mod pulled;

use project::{Edit, LaneEdit, Step, TempoEdit, TempoPoint};
use studio::{Command, Setting, tempo};
use timing::Quarters;

use crate::{
    Window,
    mixer::{Knob, speed},
    notes::beats,
};

pub(crate) use drawn::{DRAWN, control, height, under};
pub(crate) use pulled::{Pulled, is_number, keyed};

/// Whose points they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lane {
    Tempo,
    Control(usize),
}

impl Lane {
    /// What the lane is known by, one of its points, and the button beside that.
    fn key(self, window: &Window) -> String {
        match self {
            Self::Tempo => "tempo-lane".into(),
            Self::Control(control) => format!("control-lane-{}", window.control_id(control)),
        }
    }

    fn mark(self, point: usize, window: &Window) -> String {
        match self {
            Self::Tempo => format!("tempo-{point}"),
            Self::Control(control) => format!("point-{}-{point}", window.control_id(control)),
        }
    }

    fn ramp(self, point: usize, window: &Window) -> String {
        match self {
            Self::Tempo => format!("ramp-{point}"),
            Self::Control(control) => format!("line-{}-{point}", window.control_id(control)),
        }
    }
}

/// One point of any lane. A speed is in quarter notes per minute, and a control has
/// whatever its device counts in.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dot {
    at: Quarters,
    value: f64,
    /// It goes to the next one evenly instead of holding.
    goes: bool,
}

/// What can be done to them.
#[derive(Clone, Copy, Debug)]
enum Change {
    Add(Dot),
    Move {
        point: usize,
        at: Quarters,
        value: f64,
    },
    Go {
        point: usize,
        goes: bool,
    },
    Remove(usize),
}

/// A speed as a number to draw. It is written to a hundredth, or finer in a file.
fn number(speed: Quarters) -> f64 {
    beats(speed).into()
}

#[expect(clippy::cast_possible_truncation, reason = "it is a place on screen")]
const fn small(value: f64) -> f32 {
    value as f32
}

impl Window {
    /// Every point as it is in the song.
    fn written(&self, lane: Lane) -> Vec<Dot> {
        let project = self.studio.project();
        match lane {
            Lane::Tempo => {
                let dot = |point: &TempoPoint| Dot {
                    at: point.at,
                    value: number(point.speed),
                    goes: point.ramp,
                };
                project.tempo_points().iter().map(dot).collect()
            }
            Lane::Control(control) => {
                let dot = |step: &Step| Dot {
                    at: step.at,
                    value: step.value,
                    goes: step.line,
                };
                let control = project.controls.get(control);
                control.map_or_default(|control| control.steps.iter().map(dot).collect())
            }
        }
    }

    /// The same with the one that is being pulled where it is by now.
    fn dots(&self, lane: Lane) -> Vec<Dot> {
        let mut dots = self.written(lane);
        if let Some(pulled) = self.pulled(lane)
            && let Some(dot) = dots.get_mut(pulled.point)
        {
            *dot = pulled.now;
        }
        dots
    }

    fn change_lane(&mut self, lane: Lane, change: Change) {
        self.arranged.pulled = None;
        let edit = match lane {
            Lane::Tempo => {
                let points = self.studio.project().tempo_points();
                // One that is only moved stays as fast as it was, also if that is
                // finer than anyone can write it here.
                let same = |point: usize, value: f64| {
                    let before = points.get(point).map(|before| before.speed);
                    let same = before.filter(|&before| number(before).to_bits() == value.to_bits());
                    same.unwrap_or_else(|| speed(small(value)))
                };
                Edit::Tempo(match change {
                    Change::Add(Dot { at, value, goes }) => TempoEdit::Add(TempoPoint {
                        at,
                        speed: speed(small(value)),
                        ramp: goes,
                    }),
                    Change::Move { point, at, value } => TempoEdit::Change {
                        point,
                        at,
                        speed: same(point, value),
                    },
                    Change::Go { point, goes } => TempoEdit::Ramp { point, ramp: goes },
                    Change::Remove(point) => TempoEdit::Remove(point),
                })
            }
            Lane::Control(control) => {
                let edit = match change {
                    Change::Add(Dot { at, value, goes }) => LaneEdit::Add(Step {
                        at,
                        value,
                        line: goes,
                        source_line: None,
                    }),
                    Change::Move { point, at, value } => LaneEdit::Change {
                        step: point,
                        at,
                        value,
                    },
                    Change::Go { point, goes } => LaneEdit::Line {
                        step: point,
                        line: goes,
                    },
                    Change::Remove(point) => LaneEdit::Remove(point),
                };
                let Some(on) = self.studio.project().controls.get(control) else {
                    return;
                };
                let control = on.id;
                Edit::Lane { control, edit }
            }
        };
        self.act(Command::Edit(edit));
    }

    /// What a value of a lane reads like.
    fn read(&self, lane: Lane, value: f64) -> String {
        match lane {
            Lane::Tempo => tempo(speed(small(value))),
            Lane::Control(control) => self.studio.control_words(control, value),
        }
    }

    /// What somebody has typed, if it means anything.
    fn understand(&self, lane: Lane, typed: &str) -> Option<f64> {
        match lane {
            Lane::Tempo => {
                let typed = typed.parse().ok()?;
                Some(number(Knob::Tempo.within(typed)))
            }
            Lane::Control(control) => self.studio.understand(control, typed),
        }
    }

    /// The controls that turn something on a track, or on the mix after the last.
    pub(crate) fn controls_of(&self, track: usize) -> impl Iterator<Item = usize> {
        self.labels
            .by_track
            .get(track)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .copied()
    }

    /// The ones whose lanes are shown.
    pub(crate) fn lanes_of(&self, track: usize) -> Vec<usize> {
        let whose = self.studio.project().strip(track).map(|track| track.id);
        if whose.is_none_or(|id| self.arranged.closed.contains(&id)) {
            return vec![];
        }
        self.controls_of(track).collect()
    }

    /// What a control turns. Ours are switches, which are up or down.
    pub(crate) fn knob(&self, control: usize) -> Setting {
        let is_switch = self.studio.is_switch(control);
        let knob = self.studio.knob(control);
        let steps = if is_switch { 1 } else { knob.steps };
        Setting { steps, ..knob }
    }

    /// What tells a control from all others: what it is on, what it turns, and a
    /// number if there is another like that.
    pub(crate) fn control_name(&self, control: usize) -> String {
        self.labels
            .controls
            .get(control)
            .cloned()
            .unwrap_or_default()
    }
}
