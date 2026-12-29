//! How a song is written.
//!
//! In a file, parts refer to each other by id and never by position, so moving,
//! adding or deleting one changes nothing else. In the program they refer to each
//! other by position, and an edit renumbers them. That is ours to change at any
//! time, and a file is for ever.

mod beside;
mod copies;
mod needs;
mod parts;
mod preset;
mod reading;
mod salvage;

use std::{borrow::Cow, cell::OnceCell, collections::HashSet};

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

pub use beside::Beside;
pub(crate) use parts::{WrittenClip, first};

use beside::{Of, OtherInput, before};
use parts::{
    KEY, OrKept, Written, WrittenControl, WrittenDevice, WrittenDoes, WrittenInput, WrittenMapping,
    WrittenMaster, WrittenMeter, WrittenMix, WrittenPlacement, WrittenRegion, WrittenRow,
    WrittenSend, WrittenStep, WrittenTarget, WrittenTempo, WrittenTrack,
};

use crate::{
    Address, Clip, Device, Does, Id, Mapping, Mix, OpenError, Project, Row, Slot, Track, What,
    mend::Mends, number,
};

/// The only version of the format that this reads and writes. It goes up only if what was
/// there before means something else.
/// Whatever is new, and can't be left out without changing the sound, goes into
/// `needs` instead, under a name that it keeps for ever.
pub(crate) const VERSION: u64 = 4;

/// What the format calls itself. The product's name is not settled.
const FORMAT: &str = "song";
const BEAT_MAP: &str = "beat-map";
const SLICE_PADS: &str = "slice-pads";
const NOTE_CHANCE: &str = "note-chance";
const NOTE_COPIES: &str = "note-copies";
const TAKE_LANES: &str = "take-lanes";
const STRETCH: &str = "stretch";
const DEVICE_CONTROLS: &str = "device-controls";
const MIXER_LANES: &str = "mixer-lanes";
const AUDIO_PORTS: &str = "audio-ports";
const RACKS: &str = "racks";
const SAMPLER: &str = "sampler";
const HELD_SAMPLES: &str = "held-samples";
const MACROS: &str = "macros";
const LINE_PARTS: &str = "line-parts";

/// What is read first, whatever else there is.
#[derive(Deserialize)]
struct Head {
    format: Option<Value>,
    version: Option<Value>,
    #[serde(default, deserialize_with = "parts::said")]
    needs: Option<Value>,
}

/// A song that came from a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub project: Project,
    /// What was wrong with it, and is left out or set back. Each is a few words that fit
    /// into a list.
    pub mended: Vec<String>,
}

impl<'a> OrKept<WrittenInput<'a>> {
    fn other(input: &'a OtherInput) -> Self {
        match input {
            OtherInput::From { part, fields, .. } => Self::Part(WrittenInput {
                part: *part,
                into: None,
                unknown: Cow::Borrowed(fields),
            }),
            OtherInput::Damaged(damaged) => Self::Kept(damaged.clone()),
        }
    }
}

fn group<'a, T: Clone>(
    entries: impl Iterator<Item = &'a T>,
    kept: &[(Option<usize>, Value)],
) -> parts::Group<'a, T> {
    let mut valid = entries
        .map(|part| OrKept::Part(Cow::Borrowed(part)))
        .peekable();
    let mut all = Vec::new();
    for (place, value) in kept {
        if let Some(place) = place {
            all.extend(valid.by_ref().take(place.saturating_sub(all.len())));
            all.push(OrKept::Kept(value.clone()));
        } else if valid.peek().is_none() {
            return OrKept::Kept(value.clone());
        } else {
            // Keep the original list value, even beside newly added parts.
            all.push(OrKept::Kept(serde_json::json!({"unreadable": value})));
        }
    }
    all.extend(valid);
    OrKept::Part(all)
}

fn by_position(ids: impl Iterator<Item = Id>) -> impl Fn(u32) -> Option<Id> {
    let ids: Vec<_> = ids.collect();
    move |place| ids.get(place as usize).copied()
}

/// Only a private recovery record may pack copies of plain notes.
pub(crate) struct Document<'a, const RECOVERY: bool = true>(pub(crate) &'a Project);

impl<const RECOVERY: bool> Serialize for Document<'_, RECOVERY> {
    fn serialize<S: Serializer>(&self, output: S) -> Result<S::Ok, S::Error> {
        let mut apart = Cow::Borrowed(self.0);
        if !self.0.ids_differ() {
            apart.to_mut().tell_apart();
        }
        apart.written(RECOVERY).serialize(output)
    }
}

impl Project {
    /// The project as it is written to a file.
    #[must_use]
    pub fn to_text(&self) -> String {
        // Only a map with keys that are not text could fail, and there is none.
        let mut text = serde_json::to_string_pretty(&Document::<false>(self)).unwrap_or_default();
        text.push('\n');
        text
    }

    /// Read a project that nothing is wrong with. If something in it does nothing here, or
    /// something that it needs can't be read, that is still there after saving. So it is no
    /// error.
    ///
    /// # Errors
    /// It is not a song that we can read and play as it is.
    pub fn from_text(text: &str) -> Result<Self, OpenError> {
        let (opened, why) = Self::read_and_mend(text)?;
        match why {
            None => Ok(opened.project),
            Some(why) => Err(OpenError::Broken(why)),
        }
    }

    /// Read a project, which may come from anyone. What is wrong with it is left out or
    /// set back.
    ///
    /// # Errors
    /// It is not a song, or one that is not for us.
    pub fn read(text: &str) -> Result<Opened, OpenError> {
        Self::read_and_mend(text).map(|(opened, _)| opened)
    }

    /// The same, and why it could not be played as it was.
    fn read_and_mend(text: &str) -> Result<(Opened, Option<String>), OpenError> {
        crate::json::check_names(text).map_err(|why| OpenError::Broken(why.into()))?;
        let head: Head = serde_json::from_str(text).map_err(|_| OpenError::NotASong)?;
        let format = head.format.as_ref().and_then(Value::as_str);
        let version = head.version.as_ref().and_then(Value::as_u64);
        let (Some(FORMAT), Some(version)) = (format, version) else {
            return Err(OpenError::NotASong);
        };
        OpenError::check_version(version)?;
        let needs = head.needs.as_ref().and_then(Value::as_array);
        let needs = needs.into_iter().flatten().filter_map(Value::as_str);
        let needs: Vec<_> = needs
            .filter(|&name| {
                !matches!(
                    name,
                    BEAT_MAP
                        | SLICE_PADS
                        | NOTE_CHANCE
                        | NOTE_COPIES
                        | TAKE_LANES
                        | STRETCH
                        | DEVICE_CONTROLS
                        | MIXER_LANES
                        | LINE_PARTS
                        | AUDIO_PORTS
                        | RACKS
                        | MACROS
                        | SAMPLER
                        | HELD_SAMPLES
                )
            })
            .map(str::to_owned)
            .collect();
        if !needs.is_empty() {
            return Err(OpenError::Needs(needs));
        }
        let mut mends = Mends::default();
        let broken = |error: serde_json::Error| OpenError::Broken(error.to_string());
        let mut written = serde_json::from_str::<Written<'_>>(text).or_else(|error| {
            let mut song: Value = serde_json::from_str(text).map_err(broken)?;
            if !salvage::salvage(&mut song, &mut mends) {
                return Err(broken(error));
            }
            crate::json::part(&song).map_err(broken)
        })?;
        copies::expand(&mut written, &mut mends)?;
        let (mut project, clock) = written.read(&mut mends);
        project
            .check_layer_ids()
            .map_err(|why| OpenError::Broken(why.into()))?;
        project.tell_apart();
        // Mending can drop some and sort the rest. First each one gets its place in the file.
        project.number_all();
        project.open_samples(&mut mends);
        let why = project.check().err();
        if why.is_some() {
            project.mend(&mut mends);
            project.check().map_err(OpenError::Broken)?;
        }
        project.notice_ports(&mut mends);
        clock.keep(&mut project);
        project.devices_mut().for_each(Device::unplug);
        for _ in 0..project.beside.keep_needs(head.needs) {
            mends.keep("something the song needs that can't be read".into());
        }
        let (mut mended, mut kept) = mends.finish();
        let why = why.or_else(|| (!mended.is_empty()).then(|| mended.join(", ")));
        mended.append(&mut kept);
        Ok((Opened { project, mended }, why))
    }

    fn written(&self, recovery: bool) -> Written<'_> {
        let track = by_position(self.tracks.iter().map(|track| track.id));
        // Look up sources by id only when a device has additional inputs.
        let sources = OnceCell::<HashSet<_>>::new();
        let present = |part: &Id| {
            sources
                .get_or_init(|| self.tracks.iter().map(|track| track.id).collect())
                .contains(part)
        };
        let scene = by_position(self.scenes.iter().map(|scene| scene.id));
        let mappings = self.mappings.iter().filter_map(|mapping| {
            let written = WrittenMapping {
                trigger: mapping.trigger,
                does: self.write_does(mapping, &track, &scene)?,
                unknown: self.beside.of(Of::Pad(mapping.trigger)),
            };
            serde_json::to_value(written).ok()
        });
        let beats = before(self.tempos.iter().map(|point| point.at.ratio()));
        let tempos = self.tempos.iter().zip(beats);
        let tempos = tempos.map(|(point, count)| WrittenTempo {
            at: point.at,
            speed: point.speed,
            ramp: point.ramp,
            unknown: self.beside.of(Of::Tempo(point.at.ratio(), count)),
        });
        let meters = self.meters.iter().map(|meter| WrittenMeter {
            bar: meter.bar,
            beats: meter.beats,
            unit: meter.unit,
            unknown: self.beside.of(Of::Bar(meter.bar)),
        });
        let master = &self.master;
        let devices = master.devices.iter();
        let held = self.held_samples();
        let mut clips: Vec<_> = self
            .clips
            .iter()
            .map(|clip| self.write_clip(clip))
            .collect();
        let copies = recovery && copies::pack(&mut clips);
        let mut written = Written {
            format: FORMAT.into(),
            version: VERSION,
            needs: self.needs(!held.is_empty(), copies),
            name: Cow::Borrowed(&self.name),
            speed: self.speed,
            tempos: tempos.collect(),
            meters: meters.collect(),
            region: WrittenRegion {
                at: self.region.at,
                length: self.region.length,
                on: self.region.on,
                unknown: self.beside.of(Of::Loop),
            },
            tracks: self
                .tracks
                .iter()
                .map(|on| self.write_track(on, &track, &present))
                .collect(),
            master: WrittenMaster {
                name: Cow::Borrowed(&master.name),
                mix: self.write_mix(Id::MASTER, master.mix),
                devices: devices
                    .map(|device| self.write_device(device, &track, &present))
                    .collect(),
                unknown: Cow::Borrowed(&master.unknown),
            },
            sounds: Cow::Borrowed(&self.sounds),
            maps: group(self.maps.iter(), self.beside.maps()),
            banks: group(self.banks.iter(), self.beside.banks()),
            comps: group(self.comps.iter(), self.beside.comps()),
            clips,
            scenes: self
                .scenes
                .iter()
                .map(|row| self.write_scene(row))
                .collect(),
            controls: self.write_controls(),
            mappings: mappings.chain(self.beside.pads().iter().cloned()).collect(),
            unknown: Cow::Borrowed(&self.unknown),
        };
        if !held.is_empty() {
            let tracks = written.tracks.iter_mut().flat_map(|t| &mut t.devices);
            for d in tracks
                .chain(&mut written.master.devices)
                .filter(|d| held.contains(&d.id))
            {
                d.unknown
                    .to_mut()
                    .entry(crate::sampler::HELD)
                    .or_insert(Value::Bool(true));
            }
        }
        written
    }

    /// `None` if it does something to a part that isn't there.
    fn write_does(
        &self,
        mapping: &Mapping,
        track: &impl Fn(u32) -> Option<Id>,
        scene: &impl Fn(u32) -> Option<Id>,
    ) -> Option<WrittenDoes<'_>> {
        let fields = || self.beside.of(Of::Does(mapping.trigger));
        let turn = |part, what| {
            WrittenDoes::Turn(WrittenTarget {
                part,
                what,
                unknown: fields(),
            })
        };
        let mix = |on: Option<u32>, what: &str| {
            let part = on.map_or(Some(Id::MASTER), track)?;
            Some(turn(part, Cow::Owned(What::from(what))))
        };
        Some(match mapping.does {
            Does::PlayOrStop => WrittenDoes::PlayOrStop,
            Does::Capture => WrittenDoes::Capture,
            Does::Hit(id) => WrittenDoes::Hit(id),
            Does::LaunchScene(row) => WrittenDoes::LaunchScene(scene(row)?),
            Does::LaunchSlot { track: on, row } => WrittenDoes::LaunchSlot {
                track: track(on)?,
                scene: scene(row)?,
                unknown: fields(),
            },
            Does::StopTrack(on) => WrittenDoes::StopTrack(track(on)?),
            Does::StopAll => WrittenDoes::StopAll,
            Does::BackToArrangement(None) => WrittenDoes::BackToArrangement(None),
            Does::BackToArrangement(Some(on)) => WrittenDoes::BackToArrangement(Some(track(on)?)),
            Does::Turn(control) => {
                let Address { part, what } = &self.controls.get(control as usize)?.turns;
                turn(*part, Cow::Borrowed(what))
            }
            Does::Volume(on) => mix(on, What::VOLUME)?,
            Does::Pan(on) => mix(on, What::PAN)?,
            Does::Mute(on) => mix(on, What::MUTED)?,
            Does::Solo(on) => WrittenDoes::Solo(track(on)?),
        })
    }

    fn write_mix(&self, of: Id, mix: Mix) -> WrittenMix<'_> {
        WrittenMix {
            volume: mix.volume,
            pan: mix.pan,
            muted: mix.muted,
            soloed: mix.soloed,
            unknown: self.beside.of(Of::Mix(of)),
        }
    }

    fn write_track<'a>(
        &'a self,
        on: &'a Track,
        track: &impl Fn(u32) -> Option<Id>,
        present: &impl Fn(&Id) -> bool,
    ) -> WrittenTrack<'a> {
        // What refers to nothing here will refer to nothing there.
        let known = |place| track(place).unwrap_or(Id::NOBODY);
        let sends = on.sends.iter().map(|send| WrittenSend {
            id: send.id,
            to: known(send.to),
            volume: send.volume,
            before_volume: send.before_volume,
            unknown: self.beside.of(Of::Send(send.id)),
        });
        let placements = on.placements.iter().map(|placed| WrittenPlacement {
            id: placed.id,
            clip: self.clip_id(placed.clip),
            at: placed.at,
            length: placed.length,
            offset: placed.offset,
            continues: placed.continues,
            rolls: placed.rolls.map(|draw| parts::WrittenRolls {
                draw,
                unknown: self.beside.of(Of::Rolls(placed.id)),
            }),
            unknown: self.beside.of(Of::Placement(placed.id)),
        });
        let devices = on.devices.iter();
        WrittenTrack {
            id: on.id,
            name: Cow::Borrowed(&on.name),
            nudge_microseconds: on.nudge_microseconds,
            hue: on.hue,
            into: on.into.map(known),
            sends: sends.collect(),
            inputs: on.inputs.written(false),
            mix: self.write_mix(on.id, on.mix),
            devices: devices
                .map(|device| self.write_device(device, track, present))
                .collect(),
            placements: placements.collect(),
            unknown: Cow::Borrowed(&on.unknown),
        }
    }

    fn write_device<'a>(
        &'a self,
        device: &'a Device,
        track: &impl Fn(u32) -> Option<Id>,
        present: &impl Fn(&Id) -> bool,
    ) -> WrittenDevice<'a> {
        let mut settings = Cow::Borrowed(&device.settings);
        let (lost, others) = self.beside.inputs(device.id);
        let stays = |input: &OtherInput| match input {
            OtherInput::From {
                part, was_track, ..
            } => !was_track || present(part),
            OtherInput::Damaged(_) => true,
        };
        let key = match device.listens_to().and_then(track) {
            Some(part) => {
                settings.to_mut().remove(Device::BY);
                let into = Some(Value::from(KEY));
                let unknown = self.beside.of(Of::Input(device.id));
                Some(OrKept::Part(WrittenInput {
                    part,
                    into,
                    unknown,
                }))
            }
            None => lost.filter(|input| stays(input)).map(OrKept::other),
        };
        // A detached device is silent on this input. Never let another take its place,
        // even when its own track is still there.
        let others = others.iter();
        let others = others.filter(|input| key.is_some() || !input.is_key());
        let others = others.filter(|input| stays(input));
        let others: Vec<_> = others.map(OrKept::other).collect();
        let inputs: Vec<_> = key.into_iter().chain(others).collect();
        let inputs = if inputs.is_empty() {
            device.inputs.written(true).map(parts::DeviceInputs::Other)
        } else {
            Some(parts::DeviceInputs::Ducker(inputs))
        };
        WrittenDevice {
            id: device.id,
            kind: Cow::Borrowed(&device.kind),
            sound: device.sound,
            layer: device.layer,
            rack: device.rack.as_deref().map(Cow::Borrowed),
            inputs,
            settings,
            unknown: device.written_fields(),
        }
    }

    fn write_clip<'a>(&'a self, clip: &'a Clip) -> WrittenClip<'a> {
        let mut written = WrittenClip::from(clip);
        for (place, cut) in self.beside.cuts(clip.id) {
            let place = written.sounds.len().min(*place);
            written.sounds.insert(place, OrKept::Kept(cut.clone()));
            if number::of_kept(cut) == written.numbers {
                written.numbers = 0;
            }
        }
        written
    }

    fn write_scene<'a>(&'a self, row: &'a Row) -> WrittenRow<'a> {
        let slot = |(on, track): (usize, &Track)| {
            let slot = row.slots.get(on).copied().unwrap_or_default();
            let does = |what: &str| ("does".to_owned(), Value::from(what));
            let does = match slot {
                // It does something that we can't.
                Slot::Empty => {
                    let kept = self.beside.slot(row.id, track.id)?;
                    return Some((track.id.to_string(), kept.clone()));
                }
                Slot::Stop => does("stop"),
                Slot::BackToArrangement => does("back_to_arrangement"),
                Slot::Clip(clip) => ("clip".to_owned(), self.clip_id(clip).to_string().into()),
            };
            let mut slot: Map<_, _> = [does].into_iter().collect();
            let unknown = self.beside.of(Of::Slot(row.id, track.id));
            slot.extend(unknown.into_owned());
            Some((track.id.to_string(), slot.into()))
        };
        WrittenRow {
            id: row.id,
            name: Cow::Borrowed(&row.name),
            slots: self.tracks.iter().enumerate().filter_map(slot).collect(),
            unknown: Cow::Borrowed(&row.unknown),
        }
    }

    fn write_controls(&self) -> Vec<OrKept<WrittenControl<'_>>> {
        let controls = self.controls.iter().map(|turns| {
            let counts = before(turns.steps.iter().map(|step| step.at.ratio()));
            let steps = turns.steps.iter().zip(counts);
            let steps = steps.map(|(step, count)| WrittenStep {
                at: step.at,
                value: step.value,
                line: step.line,
                source_line: step
                    .source_line
                    .as_deref()
                    .map(|line| OrKept::Part(line.into())),
                unknown: self.beside.of(Of::Point(turns.id, step.at.ratio(), count)),
            });
            OrKept::Part(WrittenControl {
                id: turns.id,
                base: turns.base,
                name: Cow::Borrowed(&turns.name),
                turns: Some(WrittenTarget {
                    part: turns.turns.part,
                    what: Cow::Borrowed(&turns.turns.what),
                    unknown: self.beside.of(Of::Turns(turns.id)),
                }),
                steps: steps.collect(),
                unknown: Cow::Borrowed(&turns.unknown),
            })
        });
        let mut all: Vec<_> = controls.collect();
        for (place, lane) in self.beside.lanes() {
            all.insert(all.len().min(*place), OrKept::Kept(lane.clone()));
        }
        all
    }

    fn clip_id(&self, place: u32) -> Id {
        let clip = self.clips.get(place as usize);
        clip.map_or(Id::NOBODY, |clip| clip.id)
    }

    /// Every id in the song.
    pub(crate) fn ids_mut(&mut self) -> impl Iterator<Item = &mut Id> {
        let tracks = self.tracks.iter_mut().flat_map(|track| {
            let devices = track.devices.iter_mut().flat_map(Device::ids_mut);
            let sends = track.sends.iter_mut().map(|send| &mut send.id);
            let placements = track.placements.iter_mut().map(|placed| &mut placed.id);
            let small = sends.chain(placements);
            [&mut track.id].into_iter().chain(devices).chain(small)
        });
        let master = self.master.devices.iter_mut().flat_map(Device::ids_mut);
        let clips = self.clips.iter_mut().map(|clip| &mut clip.id);
        let sounds = self.sounds.iter_mut().map(|sound| &mut sound.id);
        let scenes = self.scenes.iter_mut().map(|scene| &mut scene.id);
        let controls = self.controls.iter_mut().map(|control| &mut control.id);
        tracks
            .chain(master)
            .chain(clips)
            .chain(sounds)
            .chain(self.maps.iter_mut().map(|map| &mut map.id))
            .chain(self.banks.iter_mut().flat_map(crate::PadBank::ids_mut))
            .chain(self.comps.iter_mut().map(|comp| &mut comp.id))
            .chain(scenes)
            .chain(controls)
    }

    fn ids_differ(&self) -> bool {
        let mut taken = HashSet::from([Id::NOBODY, Id::MASTER]);
        let tracks = self.tracks.iter().flat_map(|track| {
            let devices = track.devices.iter().flat_map(Device::ids);
            let sends = track.sends.iter().map(|send| send.id);
            let placements = track.placements.iter().map(|placed| placed.id);
            [track.id]
                .into_iter()
                .chain(devices)
                .chain(sends)
                .chain(placements)
        });
        let master = self.master.devices.iter().flat_map(Device::ids);
        let clips = self.clips.iter().map(|clip| clip.id);
        let sounds = self.sounds.iter().map(|sound| sound.id);
        let scenes = self.scenes.iter().map(|scene| scene.id);
        let controls = self.controls.iter().map(|control| control.id);
        let mut ids = tracks
            .chain(master)
            .chain(clips)
            .chain(sounds)
            .chain(self.maps.iter().map(|map| map.id))
            .chain(self.comps.iter().map(|comp| comp.id))
            .chain(self.banks.iter().flat_map(|bank| {
                std::iter::once(bank.id).chain(bank.pads.iter().map(|pad| pad.id))
            }))
            .chain(scenes)
            .chain(controls);
        ids.all(|id| taken.insert(id))
    }

    /// Give a new id to every part that has the one of a part before it, because
    /// it is a copy.
    pub fn tell_apart(&mut self) {
        if self.ids_differ() {
            return;
        }
        let mut taken = HashSet::from([Id::NOBODY, Id::MASTER]);
        for id in self.ids_mut() {
            while !taken.insert(*id) {
                *id = Id::new();
            }
        }
    }
}

impl Project {
    fn needs_lines(&self) -> bool {
        self.controls
            .iter()
            .flat_map(|lane| &lane.steps)
            .any(|s| s.source_line.is_some())
            || self.beside.lanes().iter().any(|(_, lane)| {
                lane.get("steps")
                    .and_then(Value::as_array)
                    .is_some_and(|steps| steps.iter().any(|p| p.get("source_line").is_some()))
            })
    }

    fn needs_mixer(&self) -> bool {
        let mixer = |key: &str| matches!(key, What::VOLUME | What::PAN | What::MUTED);
        let active = self
            .controls
            .iter()
            .any(|c| matches!(&c.turns.what, What::Name(key) if mixer(key)));
        active
            || self.beside.lanes().iter().any(|(_, lane)| {
                ["turns", "duplicate"]
                    .into_iter()
                    .filter_map(|field| lane.get(field)?.get("what")?.as_str())
                    .any(mixer)
            })
    }

    fn needs_controls(&self) -> bool {
        let used = self.strips().flat_map(|s| &s.devices).any(|device| {
            device
                .parameters()
                .iter()
                .any(|p| device.settings.contains_key(p.key))
        });
        let named = crate::parameter::added_key;
        let has_base = self
            .controls
            .iter()
            .any(|c| c.base.is_some() || matches!(&c.turns.what, What::Name(key) if named(key)));
        used || has_base
            || self.beside.lanes().iter().any(|(_, lane)| {
                let what = |field| lane.get(field)?.get("what")?.as_str();
                lane.get("base").is_some()
                    || ["turns", "duplicate"]
                        .into_iter()
                        .filter_map(what)
                        .any(named)
            })
    }
}
