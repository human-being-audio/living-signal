//! From a file to a song. A reference to something that isn't there is left out, and that
//! is said.

mod groups;
mod inputs;
mod lines;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    hash::Hash,
};

use serde::Deserialize;
use serde_json::Value;

use super::{
    beside::{Beside, Of, OtherInput, before},
    parts::{
        KEY, OrKept, Written, WrittenClip, WrittenControl, WrittenDevice, WrittenDoes,
        WrittenInput, WrittenMapping, WrittenMeter, WrittenMix, WrittenPlacement, WrittenRow,
        WrittenSend, WrittenTempo, WrittenTrack,
    },
};
use crate::{
    Address, Clip, Control, Device, Does, Id, Mapping, MeterChange, Mix, Placement, Project,
    Region, Row, Send, Slot, Sound, TempoPoint, Track, Trigger, What, document::Unknown,
    mend::Mends, number,
};

/// Where each part of a file is, by its id. Of two with the same one it is the first.
struct Places {
    clips: HashMap<Id, u32>,
    tracks: HashMap<Id, u32>,
    scenes: HashMap<Id, u32>,
    pads: HashSet<Id>,
    parts: HashSet<Id>,
    /// The lane for everything that is turned. They are known once they are read.
    lanes: HashMap<Address, u32>,
    bound: HashSet<Trigger>,
}

fn places(ids: impl Iterator<Item = Id>) -> HashMap<Id, u32> {
    let mut places = HashMap::new();
    for (place, id) in (0..).zip(ids) {
        places.entry(id).or_insert(place);
    }
    places
}

impl Places {
    fn of(written: &Written<'_>) -> Self {
        let chains = written.tracks.iter().map(|track| &track.devices);
        let devices = chains.chain([&written.master.devices]).flatten();
        Self {
            clips: places(written.clips.iter().map(|clip| clip.id)),
            tracks: places(written.tracks.iter().map(|track| track.id)),
            scenes: places(written.scenes.iter().map(|scene| scene.id)),
            pads: HashSet::new(),
            parts: devices
                .flat_map(|d| {
                    let knobs = d.rack.iter().flat_map(|r| &r.macros).map(|knob| knob.id);
                    std::iter::once(d.id).chain(knobs)
                })
                .chain([Id::MASTER])
                .chain(written.tracks.iter().map(|t| t.id))
                .collect(),
            lanes: HashMap::new(),
            bound: HashSet::new(),
        }
    }
}

/// Reads one part after another, and remembers what didn't fit.
struct Reader<'a> {
    places: Places,
    beside: Beside,
    mends: &'a mut Mends,
}

fn owned(unknown: Cow<'_, Unknown>) -> Unknown {
    unknown.into_owned()
}

fn at<Key: Eq + Hash>(places: &HashMap<Key, u32>, id: &Key) -> Option<u32> {
    places.get(id).copied()
}

/// What a part is called, if it has a name.
fn called(name: &str, kind: &str, place: usize) -> String {
    if name.is_empty() {
        format!("{kind} {}", place + 1)
    } else {
        name.to_owned()
    }
}

impl Reader<'_> {
    fn mix(&mut self, of: Id, mix: WrittenMix<'_>) -> Mix {
        self.beside.keep(Of::Mix(of), owned(mix.unknown));
        Mix {
            volume: mix.volume,
            pan: mix.pan,
            muted: mix.muted,
            soloed: mix.soloed,
        }
    }

    /// A sound that can't be read, or not played as it is written, stays in the file.
    fn clip<'s>(
        &mut self,
        place: usize,
        clip: WrittenClip<'_>,
        find: &impl Fn(Id) -> Option<&'s Sound>,
        maps: &crate::anchors::Maps,
    ) -> Clip {
        let (name, id) = (called(&clip.name, "clip", place), clip.id);
        let (mut at, mut highest) = (0.., 0);
        let mut clip = clip.read(|cut| {
            let place = at.next();
            let (kept, why) = match cut {
                OrKept::Part(cut) if cut.plays(find, maps) => return Some(cut.into_owned()),
                OrKept::Part(cut) => (serde_json::to_value(cut).unwrap_or_default(), "played"),
                OrKept::Kept(cut) => (cut, "read"),
            };
            let what = format!("a sound in {name}, which can't be {why} and is kept");
            self.mends.keep(what);
            // Nothing else gets its number. The last one would leave none for others.
            let number = Some(number::of_kept(&kept)).filter(|&number| number < u32::MAX);
            highest = highest.max(number.unwrap_or_default());
            self.beside.keep_cut(id, place.unwrap_or_default(), kept);
            None
        });
        clip.numbers = clip.numbers.max(highest);
        clip
    }

    fn placement(&mut self, track: &str, placed: WrittenPlacement<'_>) -> Option<Placement> {
        let Some(clip) = at(&self.places.clips, &placed.clip) else {
            self.mends
                .add(format!("a clip on {track} that isn't there"));
            return None;
        };
        self.beside
            .keep(Of::Placement(placed.id), owned(placed.unknown));
        Some(Placement {
            id: placed.id,
            clip,
            at: placed.at,
            length: placed.length,
            offset: placed.offset,
            continues: placed.continues,
            rolls: placed.rolls.map(|r| {
                self.beside.keep(Of::Rolls(placed.id), owned(r.unknown));
                r.draw
            }),
        })
    }

    fn send(&mut self, track: &str, send: WrittenSend<'_>) -> Option<Send> {
        let Some(to) = at(&self.places.tracks, &send.to) else {
            self.mends.add(format!("where {track} sends"));
            return None;
        };
        self.places.parts.insert(send.id);
        self.beside.keep(Of::Send(send.id), owned(send.unknown));
        Some(Send {
            id: send.id,
            to,
            volume: send.volume,
            before_volume: send.before_volume,
        })
    }

    fn track(&mut self, place: usize, track: WrittenTrack<'_>) -> Track {
        let name = called(&track.name, "track", place);
        let into = track.into.and_then(|into| {
            let place = at(&self.places.tracks, &into);
            if place.is_none() {
                self.mends.add(format!("where {name} goes"));
            }
            place
        });
        let sends = track.sends.into_iter();
        let sends = sends.filter_map(|send| self.send(&name, send)).collect();
        let devices = track.devices.into_iter();
        let devices = devices.map(|device| self.device(&name, device)).collect();
        let placements = track.placements.into_iter();
        let placements = placements.filter_map(|placed| self.placement(&name, placed));
        Track {
            placements: placements.collect(),
            inputs: crate::Connections::read(track.inputs, false, &name, self.mends),
            id: track.id,
            name: track.name.into_owned(),
            nudge_microseconds: track.nudge_microseconds,
            hue: track.hue,
            devices,
            mix: self.mix(track.id, track.mix),
            into,
            sends,
            unknown: owned(track.unknown),
        }
    }

    /// What a slot does, and what else is said there. `None` if that is something that we
    /// can't do.
    fn slot(&mut self, scene: &str, written: &Value) -> Option<(Slot, Unknown)> {
        let word = |word: &str| match word {
            "stop" => Some(Slot::Stop),
            "back_to_arrangement" => Some(Slot::BackToArrangement),
            _ => None,
        };
        let mut written = written.as_object()?.clone();
        let slot = match (written.remove("does"), written.remove("clip")) {
            (Some(does), None) => word(does.as_str()?)?,
            (None, Some(clip)) => {
                let place = at(&self.places.clips, &Id::deserialize(clip).ok()?);
                if place.is_none() {
                    self.mends
                        .add(format!("a slot of {scene} that launches nothing"));
                }
                place.map_or(Slot::Empty, Slot::Clip)
            }
            _ => return None,
        };
        Some((slot, written))
    }

    fn scene(&mut self, place: usize, scene: WrittenRow<'_>) -> Row {
        let name = called(&scene.name, "scene", place);
        let mut slots = vec![];
        for (on, does) in scene.slots {
            let id = Id::deserialize(&Value::from(on)).ok();
            let place = id.and_then(|id| Some((id, at(&self.places.tracks, &id)?)));
            let Some((id, place)) = place else {
                self.mends
                    .add(format!("a slot of {name} on a track that isn't there"));
                continue;
            };
            let Some((slot, unknown)) = self.slot(&name, &does) else {
                self.mends.keep(format!(
                    "a slot of {name} that can't be read, which is kept"
                ));
                self.beside.keep_slot(scene.id, id, does);
                continue;
            };
            self.beside.keep(Of::Slot(scene.id, id), unknown);
            let place = place as usize;
            if slots.len() <= place {
                slots.resize(place + 1, Slot::Empty);
            }
            slots[place] = slot;
        }
        while slots.pop_if(|slot| *slot == Slot::Empty).is_some() {}
        Row {
            id: scene.id,
            name: scene.name.into_owned(),
            slots,
            unknown: owned(scene.unknown),
        }
    }

    /// `None` if it turns nothing, or the same as one before it. Then it stays in the file.
    fn control(&mut self, place: usize, control: WrittenControl<'_>) -> Option<Control> {
        let turns = control.turns.as_ref();
        let turns = turns.map(|turns| Address::new(turns.part, turns.what.clone().into_owned()));
        let turns = turns.filter(|turns| self.places.parts.contains(&turns.part));
        let is_again = |turns: &Address| self.places.lanes.contains_key(turns);
        let turns = match turns {
            Some(turns) if !is_again(&turns) => turns,
            turns => {
                let name = called(&control.name, "control", place);
                let duplicate = turns.is_some()
                    || (control.turns.is_none() && control.unknown.contains_key("duplicate"));
                let does = if duplicate {
                    "what another one does"
                } else {
                    "nothing"
                };
                self.mends
                    .keep(format!("{name}, which turns {does} and is kept"));
                let mut written = serde_json::to_value(control).unwrap_or_default();
                // The first lane can go, or a replacement can come later in the file.
                // Leave no live address to claim on the next open.
                if turns.is_some()
                    && let Value::Object(fields) = &mut written
                    && let Some(target) = fields.remove("turns")
                {
                    let mut key = "duplicate".to_owned();
                    while fields.contains_key(&key) {
                        key.push('_');
                    }
                    fields.insert(key, target);
                }
                self.beside.keep_lane(place, written);
                return None;
            }
        };
        let next = u32::try_from(self.places.lanes.len()).ok()?;
        self.places.lanes.insert(turns.clone(), next);
        let fields = control.turns.map(|turns| owned(turns.unknown));
        self.beside
            .keep(Of::Turns(control.id), fields.unwrap_or_default());
        Some(Control {
            base: control.base,
            steps: lines::read_steps(&mut self.beside, self.mends, control.id, control.steps),
            id: control.id,
            name: control.name.into_owned(),
            turns,
            unknown: owned(control.unknown),
        })
    }

    /// `None` if what it does something to is gone, or if we can't do that. Then it stays
    /// in the file.
    fn mapping(&mut self, written: Value) -> Option<Mapping> {
        const DUPLICATE: &str = "a second mapping for the same pad or knob, which is kept";
        let Ok(mapping) = crate::json::part::<WrittenMapping<'_>>(&written) else {
            self.mends.keep(if written.get("duplicate").is_some() {
                DUPLICATE.into()
            } else {
                "a pad that can't be read, which is kept".into()
            });
            self.beside.keep_pad(written);
            return None;
        };
        let on_part = matches!(&mapping.does, WrittenDoes::Turn(target)
            if self.places.parts.contains(&target.part));
        let Some((does, unknown)) = self.places.does(mapping.does) else {
            self.mends
                .keep("a pad for something that isn't there, which is kept".into());
            // An unassigned knob must stay unassigned if a lane is added.
            let mut written = written;
            if on_part
                && let Some(does) = written.get_mut("does").and_then(Value::as_object_mut)
                && let Some(target) = does.remove("turn")
            {
                does.insert("unbound".into(), target);
            }
            self.beside.keep_pad(written);
            return None;
        };
        let trigger: Trigger = mapping.trigger;
        if !self.places.bound.insert(trigger) {
            self.mends.keep(DUPLICATE.into());
            self.beside
                .keep_pad(serde_json::json!({"duplicate": written}));
            return None;
        }
        self.beside.keep(Of::Pad(trigger), owned(mapping.unknown));
        self.beside.keep(Of::Does(trigger), unknown);
        Some(Mapping { trigger, does })
    }
}

impl Places {
    /// What a pad does, and what else is said there. `None` if what it does something to
    /// is gone.
    fn does(&self, does: WrittenDoes<'_>) -> Option<(Does, Unknown)> {
        let track = |id: Id| at(&self.tracks, &id);
        let scene = |id: Id| at(&self.scenes, &id);
        let mut fields = Unknown::new();
        let does = match does {
            WrittenDoes::PlayOrStop => Does::PlayOrStop,
            WrittenDoes::Capture => Does::Capture,
            WrittenDoes::Hit(id) => Does::Hit(*self.pads.get(&id)?),
            WrittenDoes::LaunchScene(row) => Does::LaunchScene(scene(row)?),
            WrittenDoes::LaunchSlot {
                track: on,
                scene: row,
                unknown,
            } => {
                fields = owned(unknown);
                Does::LaunchSlot {
                    track: track(on)?,
                    row: scene(row)?,
                }
            }
            WrittenDoes::StopTrack(on) => Does::StopTrack(track(on)?),
            WrittenDoes::StopAll => Does::StopAll,
            WrittenDoes::BackToArrangement(None) => Does::BackToArrangement(None),
            WrittenDoes::BackToArrangement(Some(on)) => Does::BackToArrangement(Some(track(on)?)),
            WrittenDoes::Turn(target) => {
                fields = owned(target.unknown);
                self.turn(&Address::new(target.part, target.what.into_owned()))?
            }
            WrittenDoes::Solo(on) => Does::Solo(track(on)?),
            WrittenDoes::Unbound(_) => return None,
        };
        Some((does, fields))
    }

    /// In the mix a pad turns the thing itself, and elsewhere a lane.
    fn turn(&self, turns: &Address) -> Option<Does> {
        let mix = match &turns.what {
            What::Name(name) => match name.as_str() {
                What::VOLUME => Some(Does::Volume as fn(Option<u32>) -> Does),
                What::PAN => Some(Does::Pan as fn(Option<u32>) -> Does),
                What::MUTED => Some(Does::Mute as fn(Option<u32>) -> Does),
                _ => None,
            },
            What::Number(_) => None,
        };
        if let Some(does) = mix {
            if turns.part == Id::MASTER {
                return Some(does(None));
            }
            if let Some(track) = at(&self.tracks, &turns.part) {
                return Some(does(Some(track)));
            }
        }
        at(&self.lanes, turns).map(Does::Turn)
    }
}

impl OrKept<WrittenInput<'_>> {
    /// Whether it is the one that a ducker listens to.
    fn is_key(&self) -> bool {
        let into = match self {
            Self::Part(input) => input.into.as_ref(),
            Self::Kept(damaged) => damaged.get("into"),
        };
        into.and_then(Value::as_str) == Some(KEY)
    }
}

/// Time order is checked, even when it can be repaired. Keep the original
/// lists until we know which points survived, then assign their fields.
#[derive(Default)]
pub(super) struct Clock<'a> {
    tempos: Vec<WrittenTempo<'a>>,
    meters: Vec<WrittenMeter<'a>>,
}

impl WrittenTempo<'_> {
    fn point(&self) -> TempoPoint {
        TempoPoint {
            at: self.at,
            speed: self.speed,
            ramp: self.ramp,
        }
    }
}

impl WrittenMeter<'_> {
    fn change(&self) -> MeterChange {
        MeterChange {
            bar: self.bar,
            beats: self.beats,
            unit: self.unit,
        }
    }
}

impl Clock<'_> {
    pub(super) fn keep(mut self, project: &mut Project) {
        if self.tempos.iter().any(|p| !p.unknown.is_empty()) {
            self.tempos.sort_by_key(|p| p.at);
            let counts = before(project.tempos.iter().map(|p| p.at.ratio()));
            let mut kept = project.tempos.iter().zip(counts).peekable();
            for point in self.tempos {
                if let Some((_, n)) = kept.next_if(|(p, _)| **p == point.point()) {
                    project
                        .beside
                        .keep(Of::Tempo(point.at.ratio(), n), owned(point.unknown));
                }
            }
        }
        if self.meters.iter().any(|m| !m.unknown.is_empty()) {
            self.meters.sort_by_key(|m| m.bar);
            let mut kept = project.meters.iter().peekable();
            for meter in self.meters {
                if kept.next_if(|m| **m == meter.change()).is_some() {
                    project
                        .beside
                        .keep(Of::Bar(meter.bar), owned(meter.unknown));
                }
            }
        }
    }
}

impl<'a> Written<'a> {
    /// Give a new id to every part that has the one of a part before it, because it is a
    /// copy. Whatever refers to that id is about the first.
    fn tell_apart(&mut self) {
        let mut taken = HashSet::from([Id::NOBODY, Id::MASTER]);
        let mut own = |id: &mut Id| {
            while !taken.insert(*id) {
                *id = Id::new();
            }
        };
        for track in &mut self.tracks {
            own(&mut track.id);
            track
                .devices
                .iter_mut()
                .for_each(|device| own(&mut device.id));
            track.sends.iter_mut().for_each(|send| own(&mut send.id));
            let placements = track.placements.iter_mut();
            placements.for_each(|placed| own(&mut placed.id));
        }
        let devices = self.master.devices.iter_mut();
        devices.for_each(|device| own(&mut device.id));
        self.scenes.iter_mut().for_each(|scene| own(&mut scene.id));
        self.clips.iter_mut().for_each(|clip| own(&mut clip.id));
        let sounds = self.sounds.to_mut().iter_mut();
        sounds.for_each(|sound| own(&mut sound.id));
        for map in self.maps.members() {
            if let OrKept::Part(map) = map {
                own(&mut map.to_mut().id);
            }
        }
        for comp in self.comps.members() {
            if let OrKept::Part(comp) = comp {
                own(&mut comp.to_mut().id);
            }
        }
        for bank in self.banks.members() {
            if let OrKept::Part(bank) = bank {
                bank.to_mut().ids_mut().for_each(&mut own);
            }
        }
        for control in &mut self.controls {
            if let OrKept::Part(control) = control {
                own(&mut control.id);
            }
        }
    }

    pub(super) fn read(mut self, mends: &mut Mends) -> (Project, Clock<'a>) {
        self.tell_apart();
        let mut reader = Reader {
            places: Places::of(&self),
            beside: Beside::default(),
            mends,
        };
        if self.sounds.iter().any(|sound| !sound.lost.is_empty()) {
            for (place, sound) in self.sounds.to_mut().iter_mut().enumerate() {
                if !sound.mend_gaps() {
                    let name = called(&sound.name, "sound", place);
                    let what = format!("a place in {name} where nothing arrived");
                    reader.mends.add(what);
                }
            }
        }
        let mut sounds = HashMap::new();
        for sound in &*self.sounds {
            sounds.entry(sound.id).or_insert(sound);
        }
        let find = |id| sounds.get(&id).copied();
        let maps = reader.maps(self.maps);
        let clocks = crate::anchors::index(&maps);
        let clips = self.clips.into_iter().enumerate();
        let clips: Vec<_> = clips
            .map(|(place, clip)| reader.clip(place, clip, &find, &clocks))
            .collect();
        let tracks = self.tracks.into_iter().enumerate();
        let tracks = tracks
            .map(|(place, track)| reader.track(place, track))
            .collect();
        let scenes = self.scenes.into_iter().enumerate();
        let scenes = scenes
            .map(|(place, scene)| reader.scene(place, scene))
            .collect();
        let controls = self.controls.into_iter().enumerate();
        let controls = controls.filter_map(|(place, control)| match control {
            OrKept::Part(control) => reader.control(place, control),
            OrKept::Kept(_) => None,
        });
        let controls = controls.collect();
        let banks = reader.banks(self.banks);
        let comps = reader.comps(self.comps, &clips, &find, &clocks);
        let mappings = self.mappings.into_iter();
        let mappings = mappings
            .filter_map(|mapping| reader.mapping(mapping))
            .collect();

        let clock = Clock {
            tempos: self.tempos,
            meters: self.meters,
        };
        reader.beside.keep(Of::Loop, owned(self.region.unknown));
        let master = self.master;
        let devices = master.devices.into_iter();
        let devices = devices
            .map(|device| reader.device("the mix", device))
            .collect();
        let project = Project {
            name: self.name.into_owned(),
            speed: self.speed,
            tempos: clock.tempos.iter().map(WrittenTempo::point).collect(),
            meters: clock.meters.iter().map(WrittenMeter::change).collect(),
            sounds: self.sounds.into_owned(),
            maps,
            banks,
            comps,
            clips: clips.into(),
            tracks,
            scenes,
            controls,
            mappings,
            master: Track {
                id: Id::MASTER,
                name: master.name.into_owned(),
                mix: reader.mix(Id::MASTER, master.mix),
                devices,
                unknown: owned(master.unknown),
                ..Track::default()
            },
            region: Region {
                at: self.region.at,
                length: self.region.length,
                on: self.region.on,
            },
            unknown: owned(self.unknown),
            beside: reader.beside,
        };
        (project, clock)
    }
}
