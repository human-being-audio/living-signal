//! Tracks and scenes that come, go and go into each other.

use std::cmp::Ordering;

use timing::{OutOfRange, Quarters};

use crate::{Id, Mix, Project, Send, Slot, Track};

impl Project {
    pub(super) fn instrument_track(&mut self, name: String, device: crate::Device) {
        let new = Track {
            name,
            devices: vec![device],
            ..Track::default()
        };
        self.insert_track(self.tracks.len(), new);
    }

    /// Use the same admission and identity rules as a drop on a
    /// track. The plugin name comes from outside the song.
    pub(super) fn device_track(
        &mut self,
        name: &str,
        device: &crate::Device,
        control: Option<&str>,
        launcher: bool,
    ) -> Result<(), &'static str> {
        let at = self.tracks.len();
        let mut name = super::one_line(name);
        if name.is_empty() {
            name = format!("Track {}", at + 1);
        }
        self.insert_track(
            at,
            Track {
                name,
                ..Track::default()
            },
        );
        self.change_chain(
            at,
            &crate::Chain::Add {
                at: 0,
                device: device.clone(),
                control: control.map(str::to_owned),
            },
        );
        if launcher && self.scenes.is_empty() {
            self.make(&super::Edit::AddScene)?;
        }
        Ok(())
    }

    pub(super) fn remove_scene(&mut self, row: usize) {
        if row >= self.scenes.len() {
            return;
        }
        self.scenes.remove(row);
        self.remap(|does| does.refer(Some, |on| without(on, row), Some));
    }

    pub(super) fn remove_track(&mut self, gone: usize) {
        if gone >= self.tracks.len() {
            return;
        }
        self.settle_hues();
        let track = self.tracks.remove(gone);
        self.remove_pad_track(track.id);
        let mut parts = vec![track.id];
        parts.extend(track.devices.iter().flat_map(crate::Device::destinations));
        parts.extend(track.sends.iter().map(|send| send.id));
        // What went into it goes where it went itself.
        let further = track.into;
        for scene in self.scenes.iter_mut() {
            if gone < scene.slots.len() {
                scene.slots.remove(gone);
            }
        }
        let left = |on: u32| without(on, gone);
        for track in self.tracks.iter_mut() {
            track.into = track
                .into
                .and_then(|into| left(into).or_else(|| further.and_then(left)));
            track.sends.retain_mut(|send| {
                let to = left(send.to);
                send.to = to.unwrap_or(send.to);
                if to.is_none() {
                    parts.push(send.id);
                }
                to.is_some()
            });
        }
        for device in self.devices_mut() {
            if let Some(by) = device.listens_to() {
                device.listen_to(left(by));
            }
        }
        self.forget(&parts);
        self.remap(|does| does.refer(left, Some, Some));
    }

    /// Put a track in this place, and have everything find those that made room.
    pub(crate) fn insert_track(&mut self, at: usize, new: Track) {
        let at = at.min(self.tracks.len());
        self.settle_hues();
        let hue = new.hue.or_else(|| Some(self.free_hue()));
        self.tracks.insert(at, Track { hue, ..new });
        for scene in self.scenes.iter_mut() {
            if at < scene.slots.len() {
                scene.slots.insert(at, Slot::Empty);
            }
        }
        let moved = |on: u32| if on as usize >= at { on + 1 } else { on };
        for (_, track) in (0..)
            .zip(self.tracks.iter_mut())
            .filter(|&(on, _)| on != at)
        {
            track.into = track.into.map(moved);
            for send in &mut track.sends {
                send.to = moved(send.to);
            }
        }
        for device in self.devices_mut() {
            if let Some(by) = device.listens_to() {
                device.listen_to(Some(moved(by)));
            }
        }
        self.remap(|does| does.refer(|on| Some(moved(on)), Some, Some));
    }

    /// An empty track with this name and the next number.
    pub(super) fn named(&self, name: &str) -> Track {
        let same = self.tracks.iter();
        let same = same.filter(|track| track.name.starts_with(name));
        Track {
            name: format!("{name}{}", same.count() + 1),
            ..Track::default()
        }
    }

    pub(super) fn group(&mut self, tracks: &[usize]) {
        let Some(&first) = tracks.iter().min() else {
            return;
        };
        if tracks.iter().any(|&track| track >= self.tracks.len()) {
            return;
        }
        // It goes where they went, if that was the same for all of them.
        let mut goes = tracks.iter().map(|&track| self.tracks[track].into);
        let into = goes.next().flatten();
        let into = into.filter(|_| goes.all(|other| other == into));
        let new = Track {
            into: into.map(|on| on + u32::from(on as usize >= first)),
            ..self.named("Group ")
        };
        self.insert_track(first, new);
        let group = u32::try_from(first).ok();
        for &track in tracks {
            self.tracks[track + 1].into = group;
        }
    }

    pub(super) fn go_into(&mut self, track: usize, into: Option<usize>) {
        let can = |into| into < self.tracks.len() && !self.reaches(into, track);
        let can = into.is_none_or(can);
        if let Some(track) = self.tracks.get_mut(track).filter(|_| can) {
            track.into = into.and_then(|into| u32::try_from(into).ok());
        }
    }

    pub(super) fn give(
        &mut self,
        track: usize,
        to: usize,
        volume: Option<f32>,
        before_volume: bool,
    ) {
        let circle = to >= self.tracks.len() || self.reaches(to, track);
        let Ok(to) = u32::try_from(to) else { return };
        let Some(track) = self.tracks.get_mut(track) else {
            return;
        };
        let there = track.sends.iter_mut().find(|send| send.to == to);
        let volume = volume.map(|volume| volume.clamp(Mix::QUIETEST, Mix::LOUDEST));
        match (there, volume) {
            (_, Some(volume)) if volume.is_nan() => {}
            (None, Some(volume)) if !circle => track.sends.push(Send {
                id: Id::new(),
                to,
                volume,
                before_volume,
            }),
            (Some(send), Some(volume)) => {
                (send.volume, send.before_volume) = (volume, before_volume);
            }
            (_, None) => {
                let gone = track.sends.extract_if(.., |send| send.to == to);
                let gone: Vec<_> = gone.map(|send| send.id).collect();
                self.forget(&gone);
            }
            (None, Some(_)) => {}
        }
    }
}

/// The number of something once another is gone. `None` if that was it.
pub(super) fn without(number: u32, gone: usize) -> Option<u32> {
    match (number as usize).cmp(&gone) {
        Ordering::Less => Some(number),
        Ordering::Equal => None,
        Ordering::Greater => Some(number - 1),
    }
}

/// How far into its last repeat a clip of some length is after some beats.
pub(super) fn into(beats: Quarters, length: Quarters) -> Result<Quarters, OutOfRange> {
    beats.minus(length.times(beats.whole_steps(length)?)?)
}
