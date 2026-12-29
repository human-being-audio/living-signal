//! Feedback is a property of the song. Missing plugins may come
//! back, so include their connections in the same graph.

use super::{Id, Port, Project};
use crate::Within;
use std::collections::HashMap;

const LIMIT: &str = "A song can have up to 64 extra plugin connections";
const DEVICE: &str = "A plugin can use up to eight extra inputs and eight extra outputs";
const INVALID: &str = "This connection does not match the plugin’s audio ports";
const CIRCLE: &str = "The audio would go round in a circle";

impl Project {
    /// Device inputs, including a ducker, and additional outputs.
    /// The mix can listen but can never be a source.
    pub(crate) fn listeners(&self) -> Vec<(usize, usize)> {
        let mut pairs = vec![];
        let count = self.tracks.len();
        let parts = if self.has_ports() {
            self.parts_at()
        } else {
            HashMap::new()
        };
        for (to, track) in self.strips().enumerate() {
            for device in &track.devices {
                if let Some(from) = device
                    .listens_to()
                    .map(|n| n as usize)
                    .filter(|&n| n < count)
                {
                    pairs.push((from, to));
                }
                for wire in device.inputs.routes() {
                    if let Some(&(from, Within::Itself)) = parts.get(&wire.part)
                        && from < count
                    {
                        pairs.push((from, to));
                    }
                }
            }
            for wire in track.inputs.routes() {
                if let Some(&(from, Within::Device(_))) = parts.get(&wire.part)
                    && from < count
                {
                    pairs.push((from, to));
                }
            }
        }
        pairs
    }

    pub(crate) fn dependencies(&self) -> Vec<Vec<usize>> {
        let count = self.tracks.len();
        let mut ways: Vec<Vec<_>> = (0..count).map(|from| self.ways(from).collect()).collect();
        for (from, to) in self.listeners() {
            if to < count {
                ways[from].push(to);
            }
        }
        ways
    }

    /// # Errors
    /// A circuit, too many connections or a contradictory set of
    /// endpoints. An unavailable plugin is not itself a fault here.
    pub fn check_ports(&self) -> Result<(), &'static str> {
        if !self.has_ports() {
            return Ok(());
        }
        if !self.master.inputs.is_empty() {
            return Err(INVALID);
        }
        let mut count = 0;
        let parts = self.parts_at();
        let mut outputs = HashMap::<Id, Vec<&Port>>::new();
        for track in self.strips() {
            for device in &track.devices {
                let mut used = 0;
                for wire in device.inputs.routes() {
                    count += 1;
                    used += 1;
                    if used > 8 {
                        return Err(DEVICE);
                    }
                    if count > 64 {
                        return Err(LIMIT);
                    }
                    if !device.is_plugin()
                        || device.identity().is_some_and(|(f, _)| !wire.port.fits(f))
                    {
                        return Err(INVALID);
                    }
                }
            }
            for wire in track.inputs.routes() {
                count += 1;
                if count > 64 {
                    return Err(LIMIT);
                }
                let format = match parts.get(&wire.part) {
                    Some(&(on, Within::Device(slot))) => {
                        let source = self.tracks.get(on).ok_or(INVALID)?;
                        source.devices[slot].identity().map(|(format, _)| format)
                    }
                    _ => None,
                };
                if format.is_some_and(|format| !wire.port.fits(format)) {
                    return Err(INVALID);
                }
                let all = outputs.entry(wire.part).or_default();
                if let Some(old) = all.iter().find(|p| p.number == wire.port.number) {
                    if format.is_some_and(|format| !old.matches(&wire.port, format)) {
                        return Err(INVALID);
                    }
                } else {
                    if all.len() >= 8 {
                        return Err(DEVICE);
                    }
                    all.push(&wire.port);
                }
            }
        }
        if circular(&self.dependencies()) {
            return Err(CIRCLE);
        }
        Ok(())
    }
}

/// Remove the sources layer by layer. Only nodes in or below a
/// circle can be left. Count parallel edges in both directions.
pub(crate) fn circular(ways: &[Vec<usize>]) -> bool {
    let mut waiting = vec![0_usize; ways.len()];
    for &to in ways.iter().flatten() {
        let Some(count) = waiting.get_mut(to) else {
            return true;
        };
        *count += 1;
    }
    let mut ready: Vec<_> = (0..ways.len()).filter(|&i| waiting[i] == 0).collect();
    let mut left = ways.len();
    while let Some(at) = ready.pop() {
        left -= 1;
        for &to in &ways[at] {
            waiting[to] -= 1;
            if waiting[to] == 0 {
                ready.push(to);
            }
        }
    }
    left != 0
}
