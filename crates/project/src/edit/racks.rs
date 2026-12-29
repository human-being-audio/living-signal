//! Rack operations use ids. The positions of all the devices after a
//! chain can change when a single new voice is added to it.

use std::ops::Range;

use crate::{
    Chain, Device, Id, Layer, Project, Track,
    racks::{EFFECT, INSTRUMENT, NOTES},
};

/// One change to a group of parallel chains. An instrument chain
/// needs a first voice, the others are ready to play when empty.
#[derive(Clone, Debug, PartialEq)]
pub enum RackEdit {
    /// Load a fresh copy on a track or in a chain. None makes a new track.
    Recall {
        on: Option<Id>,
        preset: crate::RackPreset,
    },
    /// Keep the device and its entire family in the first chain.
    Wrap(Id),
    /// Take the one remaining chain out of its rack.
    Ungroup(Id),
    /// Add a note rack before this device.
    Before(Id),
    /// Add a chain, with a first instrument for an instrument rack.
    Add {
        rack: Id,
        first: Option<Device>,
        control: Option<String>,
    },
    /// Put an effect or nested note rack at the end of this chain.
    Append {
        layer: Id,
        device: Device,
        control: Option<String>,
    },
    /// Change a chain's ranges or name. Retain its unknown fields.
    Set(Layer),
    /// Move a chain and everything in it to the given place.
    Move { layer: Id, to: usize },
    /// Delete a chain and everything in it. A rack must keep one.
    Remove(Id),
}

impl RackEdit {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Recall { .. } => "Load rack",
            Self::Wrap(_) => "Group in rack",
            Self::Ungroup(_) => "Ungroup rack",
            Self::Before(_) => "Add note rack",
            Self::Add { .. } => "Add chain",
            Self::Append { .. } => "Add device",
            Self::Set(_) => "Edit chain",
            Self::Move { .. } => "Move chain",
            Self::Remove(_) => "Delete chain",
        }
    }
}

const MISSING: &str = "this chain is no longer here";

impl Track {
    /// Walk from the track to this chain, one rack and layer index
    /// at a time. The positions are for display, the ids are for edits.
    #[must_use]
    pub fn ancestry(&self, mut layer: Option<Id>) -> Vec<(usize, usize)> {
        let mut list = vec![];
        while let Some((at, slot)) = layer.and_then(|id| self.layer_at(id)) {
            // The layout has been checked. Also bound a hand-built preview.
            if list.len() == self.devices.len() {
                return vec![];
            }
            list.push((at, slot));
            layer = self.devices[at].layer;
        }
        list.reverse();
        list
    }

    /// The device and chain numbers of a layer on this track.
    #[must_use]
    pub fn layer_at(&self, id: Id) -> Option<(usize, usize)> {
        self.devices.iter().enumerate().find_map(|(at, d)| {
            let chains = &d.rack.as_ref()?.layers;
            let index = chains.iter().position(|c| c.id == id)?;
            Some((at, index))
        })
    }

    fn layers_at(&mut self, at: usize) -> Result<&mut Vec<Layer>, &'static str> {
        self.devices
            .get_mut(at)
            .and_then(|d| d.rack.as_mut())
            .map(|r| &mut r.layers)
            .ok_or(MISSING)
    }
}

impl Project {
    fn which_chain(&self, layer: Id) -> Result<(usize, usize, usize), &'static str> {
        self.strips()
            .enumerate()
            .find_map(|(track, strip)| {
                let (at, slot) = strip.layer_at(layer)?;
                Some((track, at, slot))
            })
            .ok_or(MISSING)
    }

    fn chains(&self, track: usize, at: usize) -> Result<Vec<Range<usize>>, &'static str> {
        let strip = self.strip(track).ok_or(MISSING)?;
        let mut layout = strip
            .layout(track == self.tracks.len())
            .map_err(|(_, why)| why)?;
        Ok(std::mem::take(&mut layout.devices[at].chains))
    }

    fn surround(&mut self, part: Id, before: bool) -> Result<(), &'static str> {
        let (track, at) = self.device_at(part).ok_or(MISSING)?;
        let master = track == self.tracks.len();
        let strip = self.strip_mut(track).ok_or(MISSING)?;
        let layout = strip.layout(master).map_err(|(_, why)| why)?;
        let old = &mut strip.devices[at];
        let kind = if before || old.kind == NOTES {
            NOTES
        } else if layout.devices[at].instrument {
            INSTRUMENT
        } else {
            EFFECT
        };
        let layer = Layer::new("Chain 1");
        let parent = old.layer;
        if !before {
            old.layer = Some(layer.id);
        }
        let mut rack = Device::rack(kind, vec![layer]);
        rack.layer = parent;
        strip.devices.insert(at, rack);
        Ok(())
    }

    fn ungroup(&mut self, rack: Id) -> Result<(), &'static str> {
        let (track, at) = self.device_at(rack).ok_or(MISSING)?;
        let chains = self.chains(track, at)?;
        let [chain] = chains.as_slice() else {
            return Err("ungroup a rack with one chain");
        };
        let strip = self.strip_mut(track).ok_or(MISSING)?;
        let layer = strip.layers_at(at)?[0].id;
        let parent = strip.devices[at].layer;
        for d in &mut strip.devices[chain.clone()] {
            if d.layer == Some(layer) {
                d.layer = parent;
            }
        }
        let gone = strip.devices.remove(at);
        self.forget(&gone.destinations().collect::<Vec<_>>());
        Ok(())
    }

    fn end_of(
        &mut self,
        track: usize,
        at: usize,
        layer: Id,
        device: &Device,
        control: Option<&str>,
    ) {
        let mut device = device.clone();
        device.layer = Some(layer);
        self.change_chain(
            track,
            &Chain::Add {
                at,
                device,
                control: control.map(str::to_owned),
            },
        );
    }

    fn add_layer(
        &mut self,
        rack: Id,
        first: Option<&Device>,
        control: Option<&str>,
    ) -> Result<(), &'static str> {
        let (track, at) = self.device_at(rack).ok_or(MISSING)?;
        let chains = self.chains(track, at)?;
        let end = chains.last().ok_or(MISSING)?.end;
        let strip = self.strip_mut(track).ok_or(MISSING)?;
        if (strip.devices[at].kind == INSTRUMENT) != first.is_some() {
            return Err("give each instrument chain one instrument");
        }
        let layer = Layer::new(&format!("Chain {}", chains.len() + 1));
        let id = layer.id;
        strip.layers_at(at)?.push(layer);
        if let Some(first) = first {
            self.end_of(track, end, id, first, control);
        }
        Ok(())
    }

    fn arrange_layer(&mut self, layer: Id, to: Option<usize>) -> Result<(), &'static str> {
        let (track, at, slot) = self.which_chain(layer)?;
        let chains = self.chains(track, at)?;
        let strip = self.strip_mut(track).ok_or(MISSING)?;
        let whole = chains[slot].clone();
        if let Some(to) = to {
            let dest = chains.get(to).ok_or(MISSING)?;
            let front = if slot < to {
                dest.end - whole.len()
            } else {
                dest.start
            };
            let layers = strip.layers_at(at)?;
            let moving = layers.remove(slot);
            layers.insert(to, moving);
            let group: Vec<_> = strip.devices.drain(whole).collect();
            strip.devices.splice(front..front, group);
        } else {
            if chains.len() == 1 {
                return Err("keep at least one chain in a rack");
            }
            strip.layers_at(at)?.remove(slot);
            let removed: Vec<_> = strip
                .devices
                .drain(whole)
                .flat_map(Device::into_destinations)
                .collect();
            self.forget(&removed);
        }
        Ok(())
    }

    pub(super) fn edit_rack(&mut self, edit: &RackEdit) -> Result<(), &'static str> {
        match edit {
            RackEdit::Recall { on, preset } => self.recall_rack(*on, preset),
            RackEdit::Wrap(id) => self.surround(*id, false),
            RackEdit::Ungroup(id) => self.ungroup(*id),
            RackEdit::Before(id) => self.surround(*id, true),
            RackEdit::Add {
                rack,
                first,
                control,
            } => self.add_layer(*rack, first.as_ref(), control.as_deref()),
            RackEdit::Append {
                layer,
                device,
                control,
            } => {
                let (track, at, slot) = self.which_chain(*layer)?;
                let end = self.chains(track, at)?[slot].end;
                self.end_of(track, end, *layer, device, control.as_deref());
                Ok(())
            }
            RackEdit::Set(layer) => {
                let (track, at, slot) = self.which_chain(layer.id)?;
                let current = &mut self.strip_mut(track).ok_or(MISSING)?.layers_at(at)?[slot];
                *current = Layer {
                    unknown: current.unknown.clone(),
                    ..layer.clone()
                };
                Ok(())
            }
            RackEdit::Move { layer, to } => self.arrange_layer(*layer, Some(*to)),
            RackEdit::Remove(layer) => self.arrange_layer(*layer, None),
        }
    }
}

impl Project {
    fn recall_rack(
        &mut self,
        on: Option<Id>,
        preset: &crate::RackPreset,
    ) -> Result<(), &'static str> {
        let Some(on) = on else {
            if preset.kind() == NOTES {
                return Err("load a note rack before an instrument");
            }
            let track = Track {
                devices: preset.copy(self),
                ..self.named("Track ")
            };
            self.insert_track(self.tracks.len(), track);
            return Ok(());
        };
        let strip = self.strips().position(|s| s.id == on);
        let (number, parent) = if let Some(track) = strip {
            (track, None)
        } else {
            let (track, at, slot) = self.which_chain(on)?;
            (track, Some((at, slot)))
        };
        let track = self.strip(number).ok_or(MISSING)?;
        let master = number == self.tracks.len();
        let layout = track.layout(master).map_err(|(_, why)| why)?;
        let (range, kind) = parent.map_or_else(
            || (0..track.devices.len(), None),
            |(at, slot)| {
                (
                    layout.devices[at].chains[slot].clone(),
                    Some(track.devices[at].kind.as_str()),
                )
            },
        );
        let voice = layout
            .children(range.clone())
            .find(|&i| layout.devices[i].instrument);
        let mut layer = parent.map(|_| on);
        let at = match preset.kind() {
            INSTRUMENT => {
                if let Some((at, _)) = parent {
                    if kind != Some(INSTRUMENT) {
                        return Err("load this in an instrument rack or on a track");
                    }
                    let track = self.strip_mut(number).ok_or(MISSING)?;
                    let layers = track.layers_at(at)?;
                    let new = Layer::new(&format!("Chain {}", layers.len() + 1));
                    layer = Some(new.id);
                    layers.push(new);
                    layout.devices[at].after
                } else if master || voice.is_some() || self.receives_sound(number) {
                    return self.recall_rack(None, preset);
                } else {
                    range.start
                }
            }
            NOTES if kind == Some(NOTES) => range.end,
            NOTES => voice.ok_or("load a note rack before an instrument")?,
            EFFECT if kind == Some(NOTES) => return Err("an effect needs sound"),
            EFFECT => range.end,
            _ => return Err("choose a rack"),
        };
        let mut family = preset.copy(self);
        family[0].layer = layer;
        let track = self.strip_mut(number).ok_or(MISSING)?;
        track.devices.splice(at..at, family);
        Ok(())
    }

    fn receives_sound(&self, at: usize) -> bool {
        let feeds = |s: &Track| {
            s.into.map(|n| n as usize) == Some(at)
                || s.sends.iter().any(|send| send.to as usize == at)
        };
        !self.tracks[at].inputs.is_empty() || self.tracks.iter().any(feeds)
    }
}
