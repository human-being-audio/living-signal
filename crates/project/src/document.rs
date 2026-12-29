use std::{borrow::Cow, cmp::Ordering, collections::HashSet, error::Error, fmt};

use model::{Action, ClipId, Scene, Song};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use timing::{Loop, OutOfRange, Quarters};

use crate::{
    Beside, Control, Cut, Id, List, MeterChange, Note, Part, Send, Sound, TempoPoint,
    format::{VERSION, WrittenClip, first},
    plugin::KIND,
};

/// Whatever a file holds that we don't recognize. It is written back.
pub(crate) type Unknown = Map<String, Value>;

/// The settings of a device, in whatever way that device writes them.
pub type Settings = Map<String, Value>;

/// Everything about a song that is edited and saved. It is the same at any
/// sample rate. `format` has how it is written.
#[derive(Clone, Debug)]
pub struct Project {
    pub name: String,
    /// How fast it goes on beat 0, in quarter notes per minute.
    pub speed: Quarters,
    /// Where the tempo changes after that, in time order.
    pub tempos: Vec<TempoPoint>,
    /// Where the time signature changes, by bar. Up to the first it is 4/4.
    pub meters: Vec<MeterChange>,
    /// The files that clips play from.
    pub sounds: List<Sound>,
    /// Shared clocks in the rate of their recordings.
    pub maps: List<crate::BeatMap>,
    pub banks: List<crate::PadBank>,
    pub comps: List<crate::Comp>,
    pub clips: List<Clip>,
    pub tracks: List<Track>,
    pub scenes: List<Row>,
    /// What is turned over time.
    pub controls: Vec<Control>,
    /// What the pads and knobs of a controller do.
    pub mappings: Vec<Mapping>,
    /// What every track ends up in. It has devices and a volume like any other,
    /// but nothing to play and no use for solo.
    pub master: Track,
    pub region: Region,
    pub unknown: Unknown,
    /// The same for parts that are too small to have it themselves.
    pub beside: Beside,
}

/// The part of the Arrangement that repeats, while it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub at: Quarters,
    pub length: Quarters,
    pub on: bool,
}

impl Default for Region {
    fn default() -> Self {
        Self {
            at: Quarters::ZERO,
            length: Quarters::whole(16),
            on: false,
        }
    }
}

impl Region {
    /// The shortest there can be. Anything much shorter is a sound and not a part
    /// of a song.
    pub const SHORTEST: Quarters = Quarters::whole(1);

    /// It even if it is off. `None` if it can't be played.
    pub(crate) fn whole(self) -> Option<Loop> {
        let fits = self.at >= Quarters::ZERO && self.length >= Self::SHORTEST;
        let end = self.at.plus(self.length).ok().filter(|_| fits)?;
        Loop::new(self.at, end)
    }
}

/// Something on a controller, and what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub trigger: Trigger,
    pub does: Does,
}

/// A pad, key, button or knob, as a controller names it. Channels count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Note { channel: u8, key: u8 },
    Control { channel: u8, number: u8 },
}

/// What a controller can be made to do. Parts of the song are referred to by
/// position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Does {
    PlayOrStop,
    Capture,
    /// One slice, by identity even if the bank moves.
    Hit(Id),
    LaunchScene(u32),
    LaunchSlot {
        track: u32,
        row: u32,
    },
    StopTrack(u32),
    StopAll,
    /// Hand one track back, or all of them.
    BackToArrangement(Option<u32>),
    /// Turn a control as far as the knob, or switch it with a pad.
    Turn(u32),
    /// Turn the volume of a track with a knob, or of the whole mix.
    Volume(Option<u32>),
    Pan(Option<u32>),
    Mute(Option<u32>),
    Solo(u32),
}

impl Does {
    /// The same, referring to tracks, scenes and controls in another way. `None`
    /// if what it is about is not there.
    pub(crate) fn refer(
        self,
        track: impl Fn(u32) -> Option<u32>,
        scene: impl Fn(u32) -> Option<u32>,
        control: impl Fn(u32) -> Option<u32>,
    ) -> Option<Self> {
        // All of them stay all of them.
        let whole = |on: Option<u32>| match on {
            Some(on) => track(on).map(Some),
            None => Some(None),
        };
        Some(match self {
            Self::PlayOrStop => Self::PlayOrStop,
            Self::Capture => Self::Capture,
            Self::Hit(id) => Self::Hit(id),
            Self::LaunchScene(row) => Self::LaunchScene(scene(row)?),
            Self::LaunchSlot { track: on, row } => Self::LaunchSlot {
                track: track(on)?,
                row: scene(row)?,
            },
            Self::StopTrack(on) => Self::StopTrack(track(on)?),
            Self::StopAll => Self::StopAll,
            Self::BackToArrangement(on) => Self::BackToArrangement(whole(on)?),
            Self::Turn(on) => Self::Turn(control(on)?),
            Self::Volume(on) => Self::Volume(whole(on)?),
            Self::Pan(on) => Self::Pan(whole(on)?),
            Self::Mute(on) => Self::Mute(whole(on)?),
            Self::Solo(on) => Self::Solo(track(on)?),
        })
    }

    /// The same in another version of the song, where its track, scene or control can
    /// have another place. `None` if that is not there.
    #[must_use]
    pub fn moved(self, before: &Project, after: &Project) -> Option<Self> {
        let track = |on: u32| {
            let id = before.tracks.get(on as usize)?.id;
            place(after.tracks.iter().position(|track| track.id == id))
        };
        let scene = |on: u32| {
            let id = before.scenes.get(on as usize)?.id;
            place(after.scenes.iter().position(|scene| scene.id == id))
        };
        let control = |on: u32| {
            let id = before.controls.get(on as usize)?.id;
            place(after.controls.iter().position(|control| control.id == id))
        };
        if let Self::Hit(id) = self {
            after.pad_position(id)?;
        }
        self.refer(track, scene, control)
    }
}

fn place(at: Option<usize>) -> Option<u32> {
    u32::try_from(at?).ok()
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(try_from = "WrittenClip<'_>")]
pub struct Clip {
    pub id: Id,
    pub name: String,
    pub length: Quarters,
    pub notes: Vec<Note>,
    pub sounds: Vec<Cut>,
    /// The highest number that a note or a cut has had in it.
    pub numbers: u32,
    pub unknown: Unknown,
}

impl Part for Clip {
    /// What it plays, or why it can't be played.
    type Made = Result<model::Clip, model::ClipError>;
}

impl Part for Sound {
    type Made = ();
}

impl Part for Track {
    type Made = ();
}

impl Part for Row {
    type Made = ();
}

impl Clip {
    /// Whether it can be played as it is.
    pub(crate) fn plays(&self) -> bool {
        self.played().is_ok()
    }

    pub(crate) fn played(&self) -> <Self as Part>::Made {
        if self
            .notes
            .iter()
            .any(|n| n.chance != 1000 && n.draw_number().is_none())
        {
            return self.clone().numbered().played();
        }
        let notes = self.notes.iter().map(model::Note::from);
        let clip = model::Clip::new(self.length, notes.collect())?.with_origin(self.id.get());
        // Which frames they are depends on the sample rate, and whether they can be
        // played doesn't.
        let cuts = self.sounds.iter().map(|cut| model::Cut {
            at: cut.at,
            length: cut.length,
            offset: cut.offset,
            ..model::Cut::default()
        });
        let fields = self.notes.iter().filter_map(|note| {
            let extra = crate::fields::pack(note.unknown()?)?;
            Some(((note.key, note.at), extra))
        });
        clip.with_note_fields(fields.collect())
            .with_chances(self.draws())?
            .with_cuts(cuts.collect())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub id: Id,
    pub name: String,
    /// How much later than the song it plays, or earlier if negative.
    pub nudge_microseconds: i64,
    /// Its color, in degrees. `None` is the one for its place.
    pub hue: Option<u16>,
    /// Its part of the Arrangement.
    pub placements: Vec<Placement>,
    /// What it plays through, instrument first. Whatever other tracks bring comes
    /// in after the instrument.
    pub devices: Vec<Device>,
    pub mix: Mix,
    /// The track that it goes into, or the master.
    pub into: Option<u32>,
    pub sends: Vec<Send>,
    /// Additional outputs of plugins on other tracks.
    pub inputs: crate::Connections,
    pub unknown: Unknown,
}

/// How a track goes into the mix.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mix {
    /// In decibels. [`Mix::QUIETEST`] is silence.
    pub volume: f32,
    /// From -1, all the way left, to 1.
    pub pan: f32,
    pub muted: bool,
    /// While any track has this, only those that do are heard.
    pub soloed: bool,
}

impl Mix {
    pub const QUIETEST: f32 = -60.0;
    pub const LOUDEST: f32 = 6.0;

    /// Whether it is within what can be set.
    pub(crate) fn is_sensible(self) -> bool {
        (Self::QUIETEST..=Self::LOUDEST).contains(&self.volume) && (-1.0..=1.0).contains(&self.pan)
    }

    /// What each side is multiplied by. Pan turns down the other side, so the
    /// middle leaves the sound exactly as it was.
    pub(crate) fn gains(self) -> [f32; 2] {
        Self::balanced(Self::level(self.volume), self.pan)
    }

    /// A level in dB, in linear units. The control supplies its limits.
    #[must_use]
    pub fn level(db: f32) -> f32 {
        if db <= Self::QUIETEST {
            0.0
        } else {
            libm::powf(10.0, db / 20.0)
        }
    }

    /// Stereo balance on a linear gain.
    #[must_use]
    pub fn balanced(level: f32, pan: f32) -> [f32; 2] {
        [level * (1.0 - pan).min(1.0), level * (1.0 + pan).min(1.0)]
    }
}

/// A device on a track. Whatever it is, it is written back as it was read, so a
/// song survives a computer that doesn't have it.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: Id,
    pub kind: String,
    /// Which version of its sound it has. A device never sounds different one
    /// day, so one that is improved has another version from then on.
    pub sound: u32,
    pub settings: Settings,
    /// Controller assignments travel with this device, never in its signal path.
    pub xy: Option<Box<crate::Axes>>,
    /// A sampler selection, independent of the clips on this track.
    pub reading: Option<Box<crate::Reading>>,
    /// Direct parent chain, if any.
    pub layer: Option<Id>,
    /// Parallel chains, for a rack header only.
    pub rack: Option<Box<crate::Rack>>,
    /// Additional plugin inputs, each fed by one track.
    pub inputs: crate::Connections,
    pub unknown: Unknown,
}

impl Device {
    /// What the setting is called that names another track.
    pub(crate) const BY: &str = "by";

    fn latest(kind: &str) -> u32 {
        if kind == "drive" { 2 } else { first() }
    }

    /// Each kind of device has its own sound versions.
    #[must_use]
    pub fn has_version(&self) -> bool {
        (first()..=Self::latest(&self.kind)).contains(&self.sound)
    }

    /// A new device starts at the current sound version of its kind.
    #[must_use]
    pub fn new(kind: &str, settings: Settings) -> Self {
        Self {
            id: Id::new(),
            kind: kind.into(),
            sound: Self::latest(kind),
            settings,
            xy: None,
            reading: None,
            layer: None,
            rack: None,
            inputs: crate::Connections::default(),
            unknown: Unknown::new(),
        }
    }

    /// Whether somebody else has made it.
    #[must_use]
    pub fn is_plugin(&self) -> bool {
        self.kind == KIND
    }

    /// Whether it plays notes, and so comes first on its track.
    #[must_use]
    pub fn is_instrument(&self) -> bool {
        if self.is_plugin() {
            return self.settings.get("instrument").and_then(Value::as_bool) == Some(true);
        }
        matches!(
            self.kind.as_str(),
            "kick" | "bass" | "sampler" | crate::racks::INSTRUMENT | crate::racks::NOTES
        )
    }

    /// Whether listening to another track is something it does.
    pub(crate) fn can_listen(&self) -> bool {
        self.kind == "ducker"
    }

    /// The track whose sound it also listens to, if that is something it does.
    #[must_use]
    pub fn listens_to(&self) -> Option<u32> {
        let by = self.settings.get(Self::BY)?.as_u64()?;
        u32::try_from(by).ok().filter(|_| self.can_listen())
    }

    /// Listen to another track, or to none.
    pub(crate) fn listen_to(&mut self, track: Option<u32>) {
        match track {
            Some(track) => self.settings.insert(Self::BY.into(), track.into()),
            None => self.settings.remove(Self::BY),
        };
    }
}

/// A clip on the Arrangement. Two are equal if they play the same there, whoever they are.
#[derive(Clone, Copy, Debug, Default, Eq)]
pub struct Placement {
    pub id: Id,
    pub clip: u32,
    pub at: Quarters,
    pub length: Quarters,
    pub offset: Quarters,
    /// Keep notes held if this piece picks up exactly where the last left off.
    pub continues: bool,
    /// The first placement and the number of cycles before this piece.
    pub rolls: Option<crate::Rolls>,
}

impl Placement {
    /// A song file can list a track in any order. Leave an ordered track alone.
    pub(crate) fn in_time(placements: &[Self]) -> Cow<'_, [Self]> {
        let mut order = Cow::Borrowed(placements);
        if !placements.is_sorted_by_key(|piece| piece.at) {
            order.to_mut().sort_by_key(|piece| piece.at);
        }
        order
    }

    pub(crate) fn played(&self) -> model::Placement {
        model::Placement {
            clip: ClipId::new(self.clip),
            rolls: self.rolls.map_or_else(timing::Rolls::default, Into::into),
            at: self.at,
            length: self.length,
            offset: self.offset,
        }
    }
}

impl PartialEq for Placement {
    fn eq(&self, other: &Self) -> bool {
        let says = |on: &Self| (on.clip, on.at, on.length, on.offset, on.continues, on.rolls);
        says(self) == says(other)
    }
}

/// A scene: one row of the Launcher.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: Id,
    pub name: String,
    /// One for each track. Missing ones are empty.
    pub slots: Vec<Slot>,
    pub unknown: Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Slot {
    /// Launching the scene leaves this track alone.
    #[default]
    Empty,
    Stop,
    BackToArrangement,
    Clip(u32),
}

/// Why a file was not opened. It is left as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenError {
    File(String),
    NotASong,
    /// A newer version of the program wrote it.
    Newer {
        version: u64,
    },
    /// An older one did, before the format was settled.
    Older {
        version: u64,
    },
    /// It has something that only newer versions of the program can play.
    Needs(Vec<String>),
    Broken(String),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(reason) | Self::Broken(reason) => f.write_str(reason),
            Self::NotASong => f.write_str("this is not a song"),
            Self::Newer { version } => {
                write!(f, "a newer version wrote this song (format {version})")
            }
            Self::Older { version } => {
                let why = "and this program can't open it any more";
                write!(
                    f,
                    "an older version wrote this song, {why} (format {version})"
                )
            }
            Self::Needs(what) => {
                let what = what.join(", ");
                write!(f, "it needs a newer version of this program, for {what}")
            }
        }
    }
}

impl OpenError {
    /// Whether this is the one version that we read. A recovery record and a take have the
    /// same one as the songs in them.
    pub(crate) fn check_version(version: u64) -> Result<(), Self> {
        match version.cmp(&VERSION) {
            Ordering::Less => Err(Self::Older { version }),
            Ordering::Equal => Ok(()),
            Ordering::Greater => Err(Self::Newer { version }),
        }
    }
}

impl Error for OpenError {}

fn master(mix: Mix) -> Track {
    Track {
        id: Id::MASTER,
        name: "Master".into(),
        mix,
        ..Track::default()
    }
}

impl Default for Project {
    fn default() -> Self {
        Self {
            name: String::new(),
            speed: Quarters::new(120, 1).unwrap_or_default(),
            tempos: vec![],
            meters: vec![],
            sounds: List::default(),
            maps: List::default(),
            banks: List::default(),
            comps: List::default(),
            clips: List::default(),
            tracks: List::default(),
            scenes: List::default(),
            controls: vec![],
            mappings: vec![],
            master: master(Mix::default()),
            region: Region::default(),
            unknown: Unknown::new(),
            beside: Beside::default(),
        }
    }
}

impl Project {
    /// Whether every part of it can be played, and if not, what is wrong.
    pub(crate) fn check(&self) -> Result<(), String> {
        // The faster it goes, the more there is to play in a moment.
        if Quarters::new(1_000, 1).is_none_or(|fastest| self.speed > fastest) {
            return Err("the tempo is too fast".into());
        }
        // The more frames there are in a second, the more of them a ramp lasts.
        self.pulse(192_000)?;
        let song = self.song(48_000).map_err(|error| error.to_string())?;
        self.nudges(192_000)
            .map_err(|_| "a track is nudged too far".to_owned())?;
        self.check_ways()?;
        self.check_racks()?;
        self.check_samples()?;
        self.check_comps()?;
        self.check_keys()?;
        self.check_ports().map_err(str::to_owned)?;
        let mut turned = HashSet::new();
        if let Some(again) = self.controls.iter().find(|on| !turned.insert(&on.turns)) {
            return Err(format!("{} turns what another control does", again.name));
        }
        if !self.strips().all(|track| track.mix.is_sensible()) {
            return Err("a volume or a pan is further than it can be set".into());
        }
        let plays = |looping: Loop| song.tempo().repeat(looping).is_ok();
        if !self.region.whole().is_some_and(plays) {
            return Err("the loop cannot be played".into());
        }
        for (row, scene) in self.scenes.iter().enumerate() {
            if scene.slots.len() > self.tracks.len() {
                return Err(format!("scene {row} has more slots than there are tracks"));
            }
            let missing = |slot: &&Slot| matches!(slot, Slot::Clip(clip) if self.clips.get(*clip as usize).is_none());
            if let Some(slot) = scene.slots.iter().find(missing) {
                return Err(format!(
                    "scene {row} launches a clip that is not there: {slot:?}"
                ));
            }
        }
        Ok(())
    }

    /// The song as it is played at a sample rate.
    ///
    /// # Errors
    /// Part of it could not be played.
    pub fn song(&self, sample_rate: u32) -> Result<Song, OpenError> {
        let broken =
            |what: String, error: &dyn fmt::Display| OpenError::Broken(format!("{what}: {error}"));
        let pulse = self.pulse(sample_rate).map_err(OpenError::Broken)?;
        let prepare = self.prepare_cuts(sample_rate);
        let clip = |(index, clip): (usize, &<Clip as Part>::Made)| {
            let mut clip = clip.clone();
            let described = &self.clips[index];
            if !described.sounds.is_empty() {
                let cuts = described.sounds.iter();
                let pieces = cuts.filter_map(|cut| {
                    let (played, _) = prepare(cut)?;
                    let origin = model::FileSource {
                        crossfade: cut.crossfade.as_deref().and_then(crate::Crossfade::packed),
                        window: cut.reading.packed(),
                        frame: cut.reading.from.as_whole().unwrap_or(0),
                        fields: crate::fields::pack(&cut.unknown),
                    };
                    Some((played, Some(origin)))
                });
                clip = clip.and_then(|clip| clip.with_sources(pieces.collect()));
            }
            clip.map_err(|error| broken(format!("clip {index}"), &error))
        };
        let clips = self.clips.made(Clip::played).enumerate().map(clip);
        let clips = clips.collect::<Result<_, _>>()?;
        let tracks = self
            .tracks
            .iter()
            .map(|track| self.arrangement(&track.placements));
        let controls = self.controls.iter();
        let controls =
            controls.map(|control| control.steps.iter().cloned().map(Into::into).collect());
        let song = Song::new(pulse, clips, tracks.collect())
            .and_then(|song| song.with_controls(controls.collect()));
        let song = song.map_err(|error| broken("the Arrangement".into(), &error))?;
        let ids = self.controls.iter().map(|control| control.id.get());
        let song = song.with_control_ids(ids.collect());
        let ids = self.tracks.iter().map(|track| track.id.get());
        let song = song.with_track_ids(ids.collect());
        let places = self.parts_at();
        Ok(song.with_bases(|index| {
            let control = &self.controls[index];
            let &place = places.get(&control.turns.part)?;
            self.resting(control, place)
        }))
    }

    /// Two editable pieces of a split can be one turn of the same clip.
    /// Old arrangements still start a new turn at every placement.
    pub(crate) fn arrangement(&self, placements: &[Placement]) -> Vec<model::Placement> {
        if !placements.iter().any(|piece| piece.continues) {
            return placements.iter().map(|p| self.play_piece(p)).collect();
        }
        let order = Placement::in_time(placements);
        let mut heard = Vec::with_capacity(placements.len());
        heard.extend(self.runs(&order).map(|(_, turn)| turn));
        heard
    }

    /// What repeats when it plays.
    #[must_use]
    pub fn looping(&self) -> Option<Loop> {
        self.region.whole().filter(|_| self.region.on)
    }

    /// How many frames later than the song each track plays at a sample rate.
    ///
    /// # Errors
    /// A track is nudged further than can be played.
    pub fn nudges(&self, sample_rate: u32) -> Result<Vec<i32>, OutOfRange> {
        let frames = |track: &Track| {
            let millionths = i128::from(track.nudge_microseconds) * i128::from(sample_rate);
            i32::try_from((millionths + 500_000).div_euclid(1_000_000)).map_err(|_| OutOfRange)
        };
        self.tracks.iter().map(frames).collect()
    }

    /// One row of the Launcher, as it is launched.
    #[must_use]
    pub fn scene(&self, row: usize) -> Option<Scene> {
        let slots = self.scenes.get(row)?.slots.iter().copied();
        let filled = slots
            .chain(std::iter::repeat(Slot::Empty))
            .take(self.tracks.len());
        let action = |slot| match slot {
            Slot::Empty => Action::Leave,
            Slot::Stop => Action::Stop,
            Slot::BackToArrangement => Action::BackToArrangement,
            Slot::Clip(clip) => Action::Launch(ClipId::new(clip)),
        };
        Some(Scene(filled.map(action).collect()))
    }
}
