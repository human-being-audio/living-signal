//! The same knob reaches several devices, each with its own program
//! and its own clock. An instrument can go on playing across an edit
//! even when the program changes.

use std::collections::{HashMap, HashSet};

use project::{
    Project, What,
    macros::{FIRST, Program},
    parameter::AMOUNT,
};
use timing::NodeId;

use crate::{Rig, SessionError, Turned, Unheard, devices::Air, wiring::Wiring};

#[derive(Default)]
pub(crate) struct Bindings {
    programs: Vec<(NodeId, Program)>,
    /// `Rig::controls` has one entry per active lane, as usual.
    pub(crate) also: Vec<Turned>,
}

struct Assignment(Program);

impl engine::Assignment for Assignment {
    fn width(&self) -> usize {
        self.0.width()
    }

    fn set(&mut self, setting: u32, value: f64) {
        self.0.set(setting, value);
    }

    fn resolve(&mut self, emit: &mut dyn FnMut(u32, f64)) {
        self.0.resolve(emit);
    }
}

pub(crate) fn bind(
    project: &Project,
    wiring: &Wiring<'_>,
    rig: &mut Rig,
    unheard: &mut Vec<Unheard>,
) -> Result<(), &'static str> {
    let plan = project.macro_plan()?;
    if plan.devices.is_empty() && plan.missing.is_empty() {
        return Ok(());
    }
    let lanes: HashMap<_, _> = project
        .controls
        .iter()
        .filter_map(|c| {
            matches!(&c.turns.what, What::Name(name) if name == AMOUNT.key)
                .then_some((c.turns.part, c.id.get()))
        })
        .collect();
    let missing: HashSet<_> = plan.missing.into_iter().collect();
    let mut values = HashMap::new();
    for track in project.strips() {
        for knob in track.devices.iter().flat_map(project::Device::macros) {
            values.insert(knob.id, knob.value);
            for push in &knob.routes {
                if missing.contains(&push.id) {
                    unheard.push(Unheard {
                        device: None,
                        name: format!(
                            "mapping from {} to {} on {}",
                            knob.name, push.what, track.name
                        ),
                    });
                }
            }
        }
    }
    let mut bound = HashSet::new();
    for binding in plan.devices {
        let node = wiring.device(binding.track, binding.slot);
        for (setting, source) in (FIRST..).zip(binding.sources) {
            if let Some(&control) = lanes.get(&source) {
                let on = Turned {
                    control,
                    node,
                    setting,
                };
                if bound.insert(control) {
                    rig.controls.push(on);
                } else {
                    rig.macros.also.push(on);
                }
            } else {
                let &value = values.get(&source).ok_or("a macro is missing")?;
                rig.free.add_macro(source.get(), node, setting, value);
            }
        }
        rig.macros.programs.push((node, binding.program));
    }
    Ok(())
}

/// After deciding which devices to share and before giving them keys.
pub(crate) fn prepare(rig: &mut Rig) -> Result<(), SessionError> {
    for (node, program) in rig.macros.programs.drain(..) {
        let device = rig
            .devices
            .get_mut(node.index())
            .ok_or(SessionError::WrongTracks)?;
        let inner = std::mem::replace(device, Box::new(Air));
        *device = engine::assigned(inner, Assignment(program));
    }
    Ok(())
}
