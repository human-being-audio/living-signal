//! Devices of a track, and the controls that go with them.

use super::Chain;
use crate::{Address, Control, Device, Does, Id, Mapping, Project, What};

impl Project {
    pub(super) fn change_chain(&mut self, track: usize, change: &Chain) {
        let Some(strip) = self.strip(track) else {
            return;
        };
        // Whatever names a device is about the one that was there first, wherever a copy
        // of it is put.
        let own = |device: &Device, instead: Option<&Device>| {
            let mut added = device.clone();
            let same = instead.filter(|old| old.id == device.id);
            if same.is_some_and(|old| old.identity() != device.identity()) {
                added.inputs = crate::Connections::default();
            }
            if same.is_none() && self.part_at(device.id).is_some() {
                added.id = Id::new();
            }
            // A copy earlier in the chain must not take the running
            // number (and therefore the state) away from the original.
            if !same.is_some_and(|old| old.keeps_plugin(device)) {
                added.unplug();
            }
            added
        };
        let new = match change {
            Chain::Add { device, .. } => Some(own(device, None)),
            Chain::Replace { at, device } => Some(own(device, strip.devices.get(*at))),
            Chain::Remove(_) | Chain::Move { .. } => None,
        };
        let span = |at: usize| {
            strip
                .layout(track == self.tracks.len())
                .ok()
                .and_then(|layout| layout.devices.get(at).map(|s| s.after))
                .unwrap_or(at + 1)
        };
        let end = match change {
            Chain::Move { from: at, .. } | Chain::Remove(at) | Chain::Replace { at, .. }
                if *at < strip.devices.len() =>
            {
                span(*at)
            }
            _ => 0,
        };
        let Some(chain) = self.strip_mut(track).map(|track| &mut track.devices) else {
            return;
        };
        let count = chain.len();
        match (change, new) {
            (Chain::Add { at, control, .. }, Some(new)) => {
                let turns = Address::new(new.id, What::of(&new.kind));
                chain.insert((*at).min(count), new);
                if let Some(name) = control {
                    self.controls.push(Control {
                        name: name.clone(),
                        turns,
                        ..Control::default()
                    });
                }
            }
            (Chain::Replace { at, .. }, Some(mut new)) if *at < count => {
                new.layer = chain[*at].layer;
                let mut removed: Vec<_> = chain
                    .drain(*at + 1..end)
                    .flat_map(Device::into_destinations)
                    .collect();
                let gone = std::mem::replace(&mut chain[*at], new);
                if !gone.is_plugin() || gone.id != chain[*at].id || !gone.keeps_plugin(&chain[*at])
                {
                    removed.extend(gone.destinations());
                }
                self.forget(&removed);
            }
            (Chain::Remove(gone), _) if *gone < count => {
                let removed: Vec<_> = chain
                    .drain(*gone..end)
                    .flat_map(Device::into_destinations)
                    .collect();
                self.forget(&removed);
            }
            (Chain::Move { from, to }, _) if *from < count => {
                let moving: Vec<_> = chain.drain(*from..end).collect();
                let to = (*to).min(chain.len());
                chain.splice(to..to, moving);
            }
            _ => {}
        }
    }

    /// Delete the controls of parts that are gone.
    pub(crate) fn forget(&mut self, gone: &[Id]) {
        self.disconnect(gone);
        self.forget_pushes(gone);
        self.keep_controls(|control| !gone.contains(&control.turns.part));
    }

    /// Keep only these controls. Pads that turn one stay with it, or go.
    pub(crate) fn keep_controls(&mut self, stays: impl Fn(&Control) -> bool) {
        let mut numbers = 0..;
        let mut moved = vec![];
        self.controls.retain(|control| {
            let stays = stays(control);
            moved.push(if stays { numbers.next() } else { None });
            stays
        });
        let moved = |control| moved.get(control as usize).copied()?;
        self.remap(|does| does.refer(Some, Some, moved));
    }

    /// One pad does one thing, and one thing has one pad. A field from
    /// the old mapping must never describe its replacement.
    pub fn learn(&mut self, mut new: Mapping) {
        new.does = self.binding(new.does);
        if !self.mappings.contains(&new) {
            self.beside.forget_mapping(new.trigger);
        }
        self.mappings
            .retain(|old| old.trigger != new.trigger && old.does != new.does);
        self.mappings.push(new);
    }

    /// Have every pad do something else, or nothing.
    pub(crate) fn remap(&mut self, to: impl Fn(Does) -> Option<Does>) {
        self.mappings.retain_mut(|mapping| {
            let does = to(mapping.does);
            mapping.does = does.unwrap_or(mapping.does);
            does.is_some()
        });
    }
}
