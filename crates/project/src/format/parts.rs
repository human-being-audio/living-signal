//! The parts of a song as they are in a file.

use std::borrow::Cow;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::DeserializeOwned};
use serde_json::{Map, Value};
use timing::Quarters;

use super::copies::Notes;
use crate::{
    Clip, Cut, Id, List, Part, Project, Settings, Sound, Trigger, What, beats, document::Unknown,
    number,
};

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Written<'a> {
    pub(super) format: Cow<'a, str>,
    pub(super) version: u64,
    #[serde(deserialize_with = "said", skip_serializing_if = "Option::is_none")]
    pub(super) needs: Option<Value>,
    pub(super) name: Cow<'a, str>,
    #[serde(with = "beats")]
    pub(super) speed: Quarters,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) tempos: Vec<WrittenTempo<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) meters: Vec<WrittenMeter<'a>>,
    #[serde(rename = "loop")]
    pub(super) region: WrittenRegion<'a>,
    pub(super) tracks: Vec<WrittenTrack<'a>>,
    pub(super) master: WrittenMaster<'a>,
    #[serde(skip_serializing_if = "has_none")]
    pub(super) sounds: Cow<'a, List<Sound>>,
    #[serde(deserialize_with = "read_maps", skip_serializing_if = "empty")]
    pub(super) maps: Group<'a, crate::BeatMap>,
    #[serde(deserialize_with = "read_banks", skip_serializing_if = "empty")]
    pub(super) banks: Group<'a, crate::PadBank>,
    #[serde(deserialize_with = "read_comps", skip_serializing_if = "empty")]
    pub(super) comps: Group<'a, crate::Comp>,
    pub(super) clips: Vec<WrittenClip<'a>>,
    pub(super) scenes: Vec<WrittenRow<'a>>,
    #[serde(deserialize_with = "all_parts")]
    pub(super) controls: Vec<OrKept<WrittenControl<'a>>>,
    pub(super) mappings: Vec<Value>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

/// A part of a list as we know it, or one that does nothing here and stays in the file.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum OrKept<Part> {
    Part(Part),
    Kept(Value),
}

impl<Part> OrKept<Part> {
    pub(super) const fn part(&self) -> Option<&Part> {
        match self {
            Self::Part(part) => Some(part),
            Self::Kept(_) => None,
        }
    }

    fn into_part(self) -> Option<Part> {
        match self {
            Self::Part(part) => Some(part),
            Self::Kept(_) => None,
        }
    }
}

/// Every one of them has to be as we know it.
fn all_parts<'de, D: Deserializer<'de>, Part: Deserialize<'de>>(
    from: D,
) -> Result<Vec<OrKept<Part>>, D::Error> {
    let parts = Vec::deserialize(from)?;
    Ok(parts.into_iter().map(OrKept::Part).collect())
}

/// One that can't be read costs none of the others.
fn each_part<'de, D: Deserializer<'de>, Part: DeserializeOwned>(
    from: D,
) -> Result<Vec<OrKept<Part>>, D::Error> {
    let parts = Vec::<Value>::deserialize(from)?;
    let read = |part: Value| crate::json::part(&part).map_or(OrKept::Kept(part), OrKept::Part);
    Ok(parts.into_iter().map(read).collect())
}

/// A broken list differs from a list with a broken member. In particular
/// a bank on its own could start playing if wrapped in a list on save.
pub(super) type Group<'a, T> = OrKept<Vec<OrKept<Cow<'a, T>>>>;

fn empty<T: Clone>(group: &Group<'_, T>) -> bool {
    group.part().is_some_and(Vec::is_empty)
}

impl<'a, T: Clone> Group<'a, T> {
    pub(super) fn members(&mut self) -> &mut [OrKept<Cow<'a, T>>] {
        match self {
            Self::Part(members) => members,
            Self::Kept(_) => &mut [],
        }
    }
}

fn group<'a, 'de, D: Deserializer<'de>, T: Clone + DeserializeOwned>(
    from: D,
    valid: impl Fn(&T) -> bool,
) -> Result<Group<'a, T>, D::Error> {
    let value = Value::deserialize(from)?;
    let Value::Array(parts) = value else {
        return Ok(OrKept::Kept(value));
    };
    let read = |raw| match crate::json::part(&raw) {
        Ok(part) if valid(&part) => OrKept::Part(Cow::Owned(part)),
        _ => OrKept::Kept(raw),
    };
    Ok(OrKept::Part(parts.into_iter().map(read).collect()))
}

fn read_comps<'a, 'de, D: Deserializer<'de>>(from: D) -> Result<Group<'a, crate::Comp>, D::Error> {
    group(from, |_| true)
}

fn read_banks<'a, 'de, D: Deserializer<'de>>(
    from: D,
) -> Result<Group<'a, crate::PadBank>, D::Error> {
    group(from, |_| true)
}

/// A damaged anchor must never disappear from a playable map.
fn read_maps<'a, 'de, D: Deserializer<'de>>(
    from: D,
) -> Result<Group<'a, crate::BeatMap>, D::Error> {
    group(from, |map: &crate::BeatMap| map.clock().is_some())
}

/// Something that is there, even if it is null.
pub(super) fn said<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(from).map(Some)
}

#[derive(Serialize, Deserialize)]
pub(super) struct WrittenTempo<'a> {
    #[serde(with = "beats")]
    pub(super) at: Quarters,
    #[serde(with = "beats")]
    pub(super) speed: Quarters,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) ramp: bool,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WrittenMeter<'a> {
    pub(super) bar: u32,
    pub(super) beats: u8,
    pub(super) unit: u8,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct WrittenRegion<'a> {
    #[serde(with = "beats")]
    pub(super) at: Quarters,
    #[serde(with = "beats")]
    pub(super) length: Quarters,
    pub(super) on: bool,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct WrittenTrack<'a> {
    pub(super) id: Id,
    pub(super) name: Cow<'a, str>,
    pub(super) nudge_microseconds: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) hue: Option<u16>,
    /// Nothing is the master.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) into: Option<Id>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) sends: Vec<WrittenSend<'a>>,
    #[serde(deserialize_with = "said", skip_serializing_if = "Option::is_none")]
    pub(super) inputs: Option<Value>,
    pub(super) mix: WrittenMix<'a>,
    pub(super) devices: Vec<WrittenDevice<'a>>,
    pub(super) placements: Vec<WrittenPlacement<'a>>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct WrittenMix<'a> {
    pub(super) volume: f32,
    pub(super) pan: f32,
    pub(super) muted: bool,
    pub(super) soloed: bool,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WrittenSend<'a> {
    #[serde(default)]
    pub(super) id: Id,
    pub(super) to: Id,
    pub(super) volume: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) before_volume: bool,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct WrittenMaster<'a> {
    pub(super) name: Cow<'a, str>,
    pub(super) mix: WrittenMix<'a>,
    pub(super) devices: Vec<WrittenDevice<'a>>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

impl crate::Device {
    pub(crate) fn written_fields(&self) -> Cow<'_, Unknown> {
        let mut fields = Cow::Borrowed(&self.unknown);
        if let Some(reading) = &self.reading {
            let value = serde_json::to_value(reading).unwrap_or_default();
            fields.to_mut().insert("reading".into(), value);
        }
        if let Some(pair) = &self.xy {
            fields
                .to_mut()
                .insert("xy".into(), serde_json::to_value(pair).unwrap_or_default());
        }
        fields
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct WrittenDevice<'a> {
    #[serde(default)]
    pub(super) id: Id,
    pub(super) kind: Cow<'a, str>,
    #[serde(default = "first", skip_serializing_if = "is_first")]
    pub(super) sound: u32,
    #[serde(
        default,
        deserialize_with = "child",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) layer: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) rack: Option<Cow<'a, crate::Rack>>,
    /// Interpret ports only after reading the kind of device.
    #[serde(
        default,
        deserialize_with = "unread",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) inputs: Option<DeviceInputs<'a>>,
    /// Apart from the rest, so that no name of a setting can ever be in the way.
    #[serde(default, skip_serializing_if = "is_empty")]
    pub(super) settings: Cow<'a, Settings>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

fn child<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Id>, D::Error> {
    Id::deserialize(from).map(Some)
}

/// Keep the established field order on a ducker. Additional plugin
/// connections are described by the endpoint that owns them.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum DeviceInputs<'a> {
    Ducker(Vec<OrKept<WrittenInput<'a>>>),
    Other(Value),
}

fn unread<'a, 'de, D: Deserializer<'de>>(from: D) -> Result<Option<DeviceInputs<'a>>, D::Error> {
    Value::deserialize(from).map(|value| Some(DeviceInputs::Other(value)))
}

/// Where sound comes from. That is the end of a track's devices, before its volume. Which
/// output of a part, or from where along it, would be said beside `part`.
#[derive(Serialize, Deserialize)]
pub(super) struct WrittenInput<'a> {
    pub(super) part: Id,
    /// What the device does with it. We only know [`KEY`].
    #[serde(
        default,
        deserialize_with = "said",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) into: Option<Value>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WrittenRolls<'a> {
    #[serde(flatten)]
    pub(super) draw: crate::Rolls,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WrittenPlacement<'a> {
    #[serde(default)]
    pub(super) id: Id,
    pub(super) clip: Id,
    #[serde(with = "beats")]
    pub(super) at: Quarters,
    #[serde(with = "beats")]
    pub(super) length: Quarters,
    #[serde(with = "beats")]
    pub(super) offset: Quarters,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) continues: bool,
    #[serde(
        default,
        deserialize_with = "crate::rolls::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) rolls: Option<WrittenRolls<'a>>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct WrittenRow<'a> {
    pub(super) id: Id,
    pub(super) name: Cow<'a, str>,
    /// What it does with each track, by the id of that: `{"clip": …}` launches one, and
    /// `{"does": …}` something else. It leaves the others alone.
    pub(super) slots: Map<String, Value>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WrittenControl<'a> {
    #[serde(default)]
    pub(super) id: Id,
    #[serde(default)]
    pub(super) name: Cow<'a, str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) turns: Option<WrittenTarget<'a>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) base: Option<f64>,
    #[serde(default)]
    pub(super) steps: Vec<WrittenStep<'a>>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

/// Something that can be turned: what, about which part of the song. Whatever turns
/// something says it like this.
#[derive(Serialize, Deserialize)]
pub(super) struct WrittenTarget<'a> {
    pub(super) part: Id,
    pub(super) what: Cow<'a, What>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

fn one_part<'de, D: Deserializer<'de>, Part: DeserializeOwned>(
    from: D,
) -> Result<Option<OrKept<Part>>, D::Error> {
    let raw = Value::deserialize(from)?;
    Ok(Some(
        crate::json::part(&raw).map_or(OrKept::Kept(raw), OrKept::Part),
    ))
}

#[derive(Serialize, Deserialize)]
pub(super) struct WrittenStep<'a> {
    #[serde(with = "beats")]
    pub(super) at: Quarters,
    pub(super) value: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) line: bool,
    #[serde(
        default,
        deserialize_with = "one_part",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) source_line: Option<OrKept<crate::control::source::Written>>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WrittenMapping<'a> {
    pub(super) trigger: Trigger,
    pub(super) does: WrittenDoes<'a>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

/// What a pad does. Whatever it turns has an address, like that of a lane.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum WrittenDoes<'a> {
    PlayOrStop,
    Capture,
    Hit(Id),
    LaunchScene(Id),
    LaunchSlot {
        track: Id,
        scene: Id,
        #[serde(flatten)]
        unknown: Cow<'a, Unknown>,
    },
    StopTrack(Id),
    StopAll,
    BackToArrangement(Option<Id>),
    Turn(WrittenTarget<'a>),
    /// Still named in a damaged file, even when the address becomes available.
    Unbound(Value),
    Solo(Id),
}

/// A take has the same words for the clips of its passes.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WrittenClip<'a> {
    pub(super) id: Id,
    pub(super) name: Cow<'a, str>,
    #[serde(with = "beats")]
    pub(super) length: Quarters,
    /// The highest number that a note or a cut has had in it, if that one is gone. Whoever
    /// adds one counts on from there.
    #[serde(
        deserialize_with = "number::read",
        skip_serializing_if = "number::is_none"
    )]
    pub(super) numbers: u32,
    pub(super) notes: Notes<'a>,
    #[serde(deserialize_with = "each_part", skip_serializing_if = "Vec::is_empty")]
    pub(super) sounds: Vec<OrKept<Cow<'a, Cut>>>,
    #[serde(flatten)]
    pub(super) unknown: Cow<'a, Unknown>,
}

/// What a ducker does with the input that opens and closes it.
pub(super) const KEY: &str = "key";

pub(crate) const fn first() -> u32 {
    1
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls it like this"
)]
const fn is_first(sound: &u32) -> bool {
    *sound == first()
}

fn has_none<T: Part>(parts: &List<T>) -> bool {
    parts.is_empty()
}

fn is_empty(settings: &Settings) -> bool {
    settings.is_empty()
}

impl Default for WrittenRegion<'_> {
    fn default() -> Self {
        let usual = Project::default().region;
        Self {
            at: usual.at,
            length: usual.length,
            on: usual.on,
            unknown: Cow::default(),
        }
    }
}

impl Default for WrittenMaster<'_> {
    fn default() -> Self {
        Self {
            name: Project::default().master.name.into(),
            mix: WrittenMix::default(),
            devices: vec![],
            unknown: Cow::default(),
        }
    }
}

impl Default for Written<'_> {
    fn default() -> Self {
        let usual = Project::default();
        Self {
            format: Cow::default(),
            version: 0,
            needs: None,
            name: usual.name.into(),
            speed: usual.speed,
            tempos: vec![],
            meters: vec![],
            region: WrittenRegion::default(),
            master: WrittenMaster::default(),
            tracks: vec![],
            sounds: Cow::default(),
            maps: OrKept::Part(vec![]),
            banks: OrKept::Part(vec![]),
            comps: OrKept::Part(vec![]),
            clips: vec![],
            scenes: vec![],
            controls: vec![],
            mappings: vec![],
            unknown: Cow::default(),
        }
    }
}

impl<'a> From<&'a Clip> for WrittenClip<'a> {
    fn from(clip: &'a Clip) -> Self {
        let cuts = clip.sounds.iter().map(Cow::Borrowed);
        Self {
            id: clip.id,
            name: Cow::Borrowed(&clip.name),
            length: clip.length,
            numbers: clip.highest_gone(),
            notes: Notes::of(&clip.notes),
            sounds: cuts.map(OrKept::Part).collect(),
            unknown: Cow::Borrowed(&clip.unknown),
        }
    }
}

impl<'a> WrittenClip<'a> {
    /// The same with every cut that is wanted.
    pub(super) fn read(self, cut: impl FnMut(OrKept<Cow<'a, Cut>>) -> Option<Cut>) -> Clip {
        Clip {
            id: self.id,
            name: self.name.into_owned(),
            length: self.length,
            notes: self.notes.list.into_owned(),
            sounds: self.sounds.into_iter().filter_map(cut).collect(),
            numbers: self.numbers,
            unknown: self.unknown.into_owned(),
        }
    }
}

impl Serialize for Clip {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        WrittenClip::from(self).serialize(to)
    }
}

/// Only a song has a place for what can't be read. Anywhere else all of it has to be.
impl TryFrom<WrittenClip<'_>> for Clip {
    type Error = &'static str;

    fn try_from(clip: WrittenClip<'_>) -> Result<Self, Self::Error> {
        if clip.notes.from.is_some() {
            return Err("a copy without its song");
        }
        let mut is_whole = true;
        let clip = clip.read(|cut| {
            let cut = cut.into_part();
            is_whole &= cut.is_some();
            cut.map(Cow::into_owned)
        });
        is_whole.then_some(clip).ok_or("a sound that can't be read")
    }
}
