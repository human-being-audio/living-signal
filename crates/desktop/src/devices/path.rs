//! Show one chain at a time. Keep the positions in the song for
//! commands, including those for plugin windows and automation.

use project::{
    Device, Id,
    racks::{INSTRUMENT, NOTES},
};

use crate::Window;

#[derive(Clone, Copy)]
pub(super) struct Place {
    pub track: usize,
    pub at: usize,
    pub instrument: bool,
    pub earlier: Option<usize>,
    pub later: Option<usize>,
}

#[derive(Default)]
pub(super) struct Path {
    pub layer: Option<Id>,
    pub parent: Option<Id>,
    pub places: Vec<Place>,
    pub instrument: Option<usize>,
    pub can_play: bool,
    pub notes_only: bool,
    pub names: Vec<String>,
}

impl Window {
    pub(super) fn device_name(&self, track: usize, at: usize, d: &Device) -> String {
        let names = self.studio.names().get(track);
        let name = names.and_then(|names| names.get(at));
        let name = name.map_or(d.kind.as_str(), |(name, _)| name.as_str());
        format!("{name} {}", at + 1)
    }

    pub(super) fn path(&self, track: usize) -> Path {
        let project = self.studio.project();
        let Some(strip) = project.strip(track) else {
            return Path::default();
        };
        let master = track == project.tracks.len();
        let layers = strip.ancestry(self.layer);
        let parent = layers.last().map(|&(at, _)| &strip.devices[at]);
        let layer = parent.and(self.layer);
        let notes_only = parent.is_some_and(|d| d.kind == NOTES);
        let can_play = parent.map_or(!master, |d| d.kind == INSTRUMENT);
        let names = layers
            .iter()
            .filter_map(|&(at, slot)| {
                let d = &strip.devices[at];
                let rack = d.rack.as_deref()?;
                let name = &rack.layers[slot].name;
                Some(format!(
                    "{} · {} {name}",
                    self.device_name(track, at, d),
                    slot + 1
                ))
            })
            .collect();
        let layout = strip.layout(master).ok();
        let chain = strip
            .devices
            .iter()
            .enumerate()
            .filter(|(_, d)| d.layer == layer);
        let places: Vec<_> = chain
            .map(|(at, d)| {
                let section = layout.as_ref().and_then(|plan| plan.devices.get(at));
                let instrument = section.map_or_else(|| d.is_instrument(), |s| s.instrument);
                (
                    at,
                    d.kind == NOTES,
                    instrument,
                    section.map_or(at + 1, |s| s.after),
                )
            })
            .collect();
        let instrument = places.iter().find(|item| item.2).map(|p| p.0);
        let places = places
            .iter()
            .enumerate()
            .map(|(index, &(at, notes, instrument, _))| {
                let peer = |i: usize| {
                    places
                        .get(i)
                        .copied()
                        .filter(|&(_, n, plays, _)| !plays && n == notes && !instrument)
                };
                let earlier = index.checked_sub(1).and_then(peer).map(|item| item.0);
                // The insertion index counts after the whole family has left.
                let onward = peer(index + 1).map(|(start, _, _, end)| at + (end - start));
                Place {
                    track,
                    at,
                    instrument,
                    earlier,
                    later: onward,
                }
            })
            .collect();
        Path {
            layer,
            parent: parent.map(|d| d.id),
            places,
            instrument,
            can_play,
            notes_only,
            names,
        }
    }
}
