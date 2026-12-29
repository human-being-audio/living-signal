//! Translate the song's lasting names to the running device's order.
//! A different assignment can have exactly the same cost and shape.

use engine::{AudioPort, AudioPorts};
use project::{Device, Format, Patch, Port, Project, Within};

#[derive(Clone, Copy)]
pub(crate) enum Key {
    Before(usize),
    After(usize),
    Silent,
}

#[derive(Default)]
pub(crate) struct Wires {
    pub(crate) keys: Vec<Key>,
    /// Number of the plugin output at each additional pair.
    pub(crate) outputs: Vec<u32>,
}

fn matches(ports: &[AudioPort], wanted: &[Port], format: Format) -> bool {
    ports.iter().filter(|p| p.connected).all(|p| {
        let seen = Port {
            number: p.number,
            name: p.name.clone(),
            channels: p.channels,
            auxiliary: p.auxiliary,
        };
        wanted.iter().any(|port| port.matches(&seen, format))
    })
}

impl Wires {
    /// The worker or the song may have changed since the other
    /// was ready. Never send a key to the previous assignment.
    pub(crate) fn for_plugin(
        project: &Project,
        device: &Device,
        patch: Option<&Patch>,
        ports: &AudioPorts,
    ) -> Option<Self> {
        let Some(patch) = patch else {
            return (ports.extra() == [0, 0]).then(Self::default);
        };
        let (format, _) = device.identity()?;
        if ports.extra() != [patch.inputs.len(), patch.outputs.len()]
            || !matches(ports.inputs(), &patch.inputs, format)
            || !matches(ports.outputs(), &patch.outputs, format)
        {
            return None;
        }
        let mut keys = vec![];
        for port in ports.inputs().iter().filter(|p| p.connected) {
            let wire = device
                .inputs
                .routes()
                .find(|r| r.port.number == port.number)?;
            let key = match project.part_at(wire.part) {
                Some((from, Within::Itself)) if from < project.tracks.len() => {
                    if wire.after_volume {
                        Key::After(from)
                    } else {
                        Key::Before(from)
                    }
                }
                _ => Key::Silent,
            };
            keys.push(key);
        }
        let outputs = ports
            .outputs()
            .iter()
            .filter(|p| p.connected)
            .map(|p| p.number)
            .collect();
        Some(Self { keys, outputs })
    }
}

/// A connection that will contribute no sound in this rig.
/// Device coordinates let the studio distinguish a worker that
/// has yet to start from a connection that needs attention.
#[derive(Debug)]
pub struct Unheard {
    pub device: Option<(usize, usize)>,
    pub name: String,
}

fn name(port: &Port) -> String {
    if port.name.is_empty() {
        format!("#{}", port.number)
    } else {
        port.name.clone()
    }
}

pub(crate) fn unheard(project: &Project, missing: &[(usize, usize)]) -> Vec<Unheard> {
    let mut lost = vec![];
    for (at, track) in project.strips().enumerate() {
        let on = if at == project.tracks.len() {
            "Mix"
        } else {
            track.name.as_str()
        };
        let mut push = |device, name| lost.push(Unheard { device, name });
        if track.inputs.has_damage() {
            push(None, format!("a damaged connection on {on}"));
        }
        for route in track.inputs.routes() {
            let owner = project.device_at(route.part).filter(|&(track, device)| {
                project
                    .tracks
                    .get(track)
                    .is_some_and(|t| t.devices[device].identity().is_some())
            });
            if owner.is_none_or(|pair| missing.contains(&pair)) {
                push(owner, format!("{} output to {on}", name(&route.port)));
            }
        }
        for (slot, device) in track.devices.iter().enumerate() {
            if device.inputs.has_damage() {
                push(None, format!("a damaged device input on {on}"));
            }
            for route in device.inputs.routes() {
                let found = matches!(project.part_at(route.part),Some((from,Within::Itself)) if from<project.tracks.len());
                if !found || missing.contains(&(at, slot)) {
                    let owner = found.then_some((at, slot));
                    let plugin = device
                        .settings
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("plugin");
                    push(
                        owner,
                        format!("{} input of {plugin} on {on}", name(&route.port)),
                    );
                }
            }
        }
    }
    lost
}
