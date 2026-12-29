//! A control turns one setting. Its lane holds the steps.
pub(crate) mod interval;

use timing::Quarters;

use crate::{Address, Control, Device, Id, Project, Step, What, Within, edit::one_line};

/// One edit of the lane of a control. A step is known by its number.
#[derive(Clone, Debug, PartialEq)]
pub enum LaneEdit {
    /// Put a step on a beat, in place of the last one that is there.
    Add(Step),
    /// Turn inside a line. Keep where the line arrived before the jump.
    Jump {
        at: Quarters,
        value: f64,
    },
    /// Move a step as far as the ones before and after it, and set its value.
    Change {
        step: usize,
        at: Quarters,
        value: f64,
    },
    /// Have it go in a line to the next step, or hold.
    Line {
        step: usize,
        line: bool,
    },
    Remove(usize),
}

impl LaneEdit {
    /// What undoing it is called.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Add(_) | Self::Jump { .. } => "Add point",
            Self::Change { .. } => "Move point",
            Self::Line { .. } => "Line",
            Self::Remove(_) => "Delete point",
        }
    }
}

impl Control {
    /// The lane by itself, before looking up the base. Use
    /// [`Project::control_at`] for the value that reaches a device.
    #[must_use]
    pub fn value_at(&self, at: Quarters) -> Option<f64> {
        let Some(index) = self.step_at(at) else {
            return self.setting().is_none().then_some(0.0);
        };
        let from = &self.steps[index];
        match self.steps.get(index + 1) {
            Some(to) if from.line && from.at < at => {
                model::lane_at(&[from.clone().into(), to.clone().into()], at)
            }
            _ => Some(from.value),
        }
    }

    /// The step that holds on a beat, or that a line begins with there.
    #[must_use]
    pub fn step_at(&self, at: Quarters) -> Option<usize> {
        let begun = self.steps.partition_point(|step| step.at <= at);
        begun.checked_sub(1)
    }
}

impl Project {
    pub(crate) fn automate(&mut self, at: &Address, name: &str, begins: Step) {
        let Some((track, part)) = self.part_at(at.part) else {
            return;
        };
        let device = match part {
            Within::Device(slot) => self.strip(track).and_then(|s| s.devices.get(slot)),
            _ => None,
        };
        let plugin = device.is_some_and(Device::is_plugin);
        let is_known = part.fader(&at.what).is_some()
            || part.amount(&at.what).is_some()
            || match &at.what {
                What::Number(_) => plugin,
                What::Name(name) => device.is_some_and(|d| d.parameter(name).is_some()),
            };
        let is_there = self.controls.iter().any(|control| control.turns == *at);
        if !is_known || is_there || !begins.value.is_finite() {
            return;
        }
        self.controls.push(Control {
            name: Some(one_line(name))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "Setting".into()),
            turns: at.clone(),
            base: plugin.then_some(begins.value),
            steps: vec![begins],
            ..Control::default()
        });
    }

    pub(crate) fn edit_lane(&mut self, control: Id, edit: LaneEdit) {
        let Some(control) = self.controls.iter_mut().find(|on| on.id == control) else {
            return;
        };
        let steps = &mut control.steps;
        match edit {
            LaneEdit::Jump { at, value } => {
                if at < Quarters::ZERO || !value.is_finite() {
                    return;
                }
                let Some(index) = control.step_at(at) else {
                    return;
                };
                let from = &control.steps[index];
                if !from.line || from.at == at || index + 1 == control.steps.len() {
                    return;
                }
                let Some(arrival) = control.value_at(at) else {
                    return;
                };
                if value.to_bits() != arrival.to_bits() {
                    let points = [Step::new(at, arrival), Step::line(at, value)];
                    let next = index + 1;
                    let start = model::Step::from(from.clone());
                    let Ok(line) = start.original(&control.steps[next].clone().into()) else {
                        return;
                    };
                    control.steps[index].source_line = Some(std::sync::Arc::new(line));
                    control.steps.splice(next..next, points);
                }
            }
            LaneEdit::Add(new) => {
                if new.at < Quarters::ZERO || !new.value.is_finite() {
                    return;
                }
                let after = steps.partition_point(|step| step.at <= new.at);
                match after.checked_sub(1).map(|last| &mut steps[last]) {
                    Some(last) if last.at == new.at => *last = new,
                    _ => steps.insert(after, new),
                }
            }
            LaneEdit::Change { step, at, value } => {
                if step >= steps.len() || !value.is_finite() {
                    return;
                }
                let before = step.checked_sub(1).map(|before| steps[before].at);
                let after = steps.get(step + 1).map(|after| after.at);
                let at = after.map_or(at, |after| at.min(after));
                let at = at.max(before.unwrap_or(Quarters::ZERO));
                let earlier = steps[..step].iter().map(|point| point.at);
                self.beside
                    .change_point(Some(control.id), &earlier, steps[step].at, Some(at));
                steps[step].at = at;
                steps[step].value = value;
            }
            LaneEdit::Line { step, line } => {
                if let Some(step) = steps.get_mut(step) {
                    step.line = line;
                }
            }
            LaneEdit::Remove(step) => {
                if step < steps.len() {
                    let earlier = steps[..step].iter().map(|point| point.at);
                    self.beside
                        .change_point(Some(control.id), &earlier, steps[step].at, None);
                    steps.remove(step);
                }
            }
        }
        control.clean_lines();
    }
}

impl Control {
    /// Only a numeric plugin address can carry the base in the lane.
    pub(crate) fn base_on(&self, device: &Device) -> Option<f64> {
        match &self.turns.what {
            What::Number(_) if device.is_plugin() => self.base,
            // A dormant name keeps its previous zero start until its
            // device can give it a meaning. Nothing receives that value.
            What::Name(key) => Some(
                device
                    .parameter(key)
                    .map_or(0.0, |knob| knob.base(&device.settings)),
            ),
            What::Number(_) => None,
        }
    }
}

impl Project {
    pub(crate) fn resting(&self, control: &Control, (track, part): (usize, Within)) -> Option<f64> {
        let strip = self.strip(track)?;
        if let Within::Device(slot) = part {
            return control.base_on(strip.devices.get(slot)?);
        }
        if let Within::Macro(slot, at) = part {
            part.amount(&control.turns.what)?;
            return Some(strip.devices.get(slot)?.macros().get(at)?.value);
        }
        let fader = part.fader(&control.turns.what)?;
        match part {
            Within::Send(slot) => Some(f64::from(strip.sends.get(slot)?.volume)),
            _ => match fader.key {
                What::VOLUME => Some(f64::from(strip.mix.volume)),
                What::PAN => Some(f64::from(strip.mix.pan)),
                What::MUTED => Some(f64::from(strip.mix.muted)),
                _ => None,
            },
        }
    }

    /// What the lane holds, falling back to the device setting before
    /// the first point. An unknown setting can still have points.
    #[must_use]
    pub fn control_at(&self, control: &Control, at: Quarters) -> Option<f64> {
        if control.step_at(at).is_none() {
            return self.resting(control, self.part_at(control.turns.part)?);
        }
        control.value_at(at)
    }
}
