//! A pad never has two independent copies of a knob. Read the
//! controls or lanes each time. Check the same addresses on release.
use super::Studio;
use crate::{Condition, Setting};
use project::{Address, Axis, Edit, Id, Parameter, What};

#[derive(Clone, Debug, PartialEq)]
pub enum Pad {
    /// Assigning a plugin control also creates its lane if absent.
    Assign {
        part: Id,
        axis: Axis,
        what: Option<What>,
    },
    /// During playback the hands on automated lanes travel separately
    /// through Touch. Only unautomated bases are previewed here.
    Move {
        part: Id,
        values: [Option<(What, f64)>; 2],
        preview: bool,
    },
}

/// A control presently reachable from one axis. Never look up a
/// replacement by position if the device has changed.
#[derive(Clone, Debug, PartialEq)]
pub struct PadControl {
    pub what: What,
    pub knob: Option<Parameter>,
    pub setting: Setting,
    pub lane: Option<usize>,
    pub value: f64,
}

impl PadControl {
    #[must_use]
    pub fn limited(&self, value: f64) -> f64 {
        if let Some(knob) = self.knob {
            return knob.limited(value);
        }
        if self.setting.steps == 0 {
            value.clamp(self.setting.least, self.setting.most)
        } else {
            self.setting.at(self.setting.share(value))
        }
    }
}

impl Studio {
    /// Resolve these only for the device being drawn or edited. Do not
    /// wait for a plugin to return a value while drawing a frame.
    #[must_use]
    pub fn pad_controls(&self, track: usize, at: usize) -> [Option<PadControl>; 2] {
        let Some(device) = self.project().strip(track).and_then(|t| t.devices.get(at)) else {
            return [None, None];
        };
        if !device.can_assign_axes()
            || (device.is_plugin() && self.condition(track, at) != Some(Condition::Running))
        {
            return [None, None];
        }
        let available = device.is_plugin().then(|| self.settings(track, at));
        device.axes().map(|what| {
            let what = what?;
            let lane = self
                .project()
                .controls
                .iter()
                .position(|c| c.turns.part == device.id && c.turns.what == what);
            let (knob, setting) = match &what {
                What::Name(name) => {
                    let knob = device.parameter(name).filter(|p| !p.is_switch())?;
                    (Some(knob), Setting::from(knob))
                }
                What::Number(id) => {
                    let known = available
                        .as_ref()?
                        .iter()
                        .find(|s| s.id == *id && s.steps != 1 && s.most > s.least)?;
                    (None, known.clone())
                }
            };
            let value = match lane {
                Some(i) if self.is_inactive(i) => return None,
                Some(i) => self.control_value(i)?,
                None => knob?.base(&device.settings),
            };
            value.is_finite().then_some(PadControl {
                what,
                knob,
                setting,
                lane,
                value,
            })
        })
    }

    pub(super) fn pad(&mut self, action: Pad) {
        match action {
            Pad::Assign { part, axis, what } => self.assign_axis(part, axis, what),
            Pad::Move {
                part,
                values,
                preview,
            } => self.move_pad(part, values, preview),
        }
    }

    fn assign_axis(&mut self, part: Id, axis: Axis, what: Option<What>) {
        let Some((track, index)) = self.project().device_at(part) else {
            return;
        };
        let Some(device) = self.project().device(part).filter(|d| d.can_assign_axes()) else {
            return;
        };
        let mut add = None;
        if let Some(What::Number(id)) = what {
            if !device.is_plugin() || self.condition(track, index) != Some(Condition::Running) {
                return;
            }
            let settings = self.settings(track, index);
            let Some(known) = settings
                .iter()
                .find(|s| s.id == id && s.steps != 1 && s.most > s.least)
            else {
                return;
            };
            let at = Address::new(part, id);
            if !self.project().controls.iter().any(|c| c.turns == at) {
                let Some(lane) = self.plugin_lane(device.plugged(), at, known) else {
                    return;
                };
                add = Some(lane);
            }
        }
        let change = Edit::AssignAxis { part, axis, what };
        self.edit("Assign X/Y", |song| {
            song.apply(&change);
            if let Some(lane) = add {
                song.apply(&lane);
            }
        });
    }

    fn move_pad(&mut self, part: Id, values: [Option<(What, f64)>; 2], preview: bool) {
        let Some((track, at)) = self.project().device_at(part) else {
            return;
        };
        let axes = self.pad_controls(track, at);
        let mut edits = Vec::with_capacity(2);
        for (original, value) in axes.iter().zip(values) {
            let Some((what, value)) = value else { continue };
            let Some(control) = original.as_ref().filter(|axis| axis.what == what) else {
                return;
            };
            if !value.is_finite() {
                return;
            }
            let value = control.limited(value);
            match (control.lane, control.knob) {
                (Some(i), _) if !self.is_playing() && !preview => {
                    edits.extend(self.turned_at_rest(i, value));
                }
                (None, Some(knob)) => {
                    if preview || value.to_bits() != control.value.to_bits() {
                        edits.push(Edit::set(part, knob.key, value));
                    }
                }
                _ => return,
            }
        }
        if preview {
            self.preview_bases(&edits);
        } else if !edits.is_empty() {
            self.edit("Move X/Y", |project| {
                for edit in &edits {
                    project.apply(edit);
                }
            });
        }
    }
}
