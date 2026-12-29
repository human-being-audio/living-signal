mod again;
mod anchors;
mod chains;
mod chord;
mod clips;
mod comp;
pub(crate) mod expansion;
mod racks;
mod ranges;
mod sample;
mod sounds;
mod tracks;

use serde_json::Value;
use timing::{Meter, Quarters};

use crate::{
    Address, Device, Id, LaneEdit, Note, Placement, Project, Region, Row, Settings, Slot, Sound,
    Step, TempoEdit, What, address::Within, hue::CIRCLE,
};

pub use anchors::{AnchorDraft, AnchorPlan};
pub use chord::{Chord, ChordEdit, Groove, Hit, NoteClipboard, Swing};
pub(crate) use clips::one_line;
pub use clips::{
    Arrange, Bounce, BounceSource, ClipLanes, CrossfadePlan, Follow, Independent, MakeScene,
    Phrase, Replacement, SlicePlan,
};
pub use comp::{CompPlan, TakeEdit};
pub use racks::RackEdit;
pub use ranges::{SoundChange, SoundPiece, SoundPlan, SoundSelection, SoundSettings};

/// One edit, which is one step to undo however much it changes. Whatever can't be
/// played is left out, so any edit leaves a song that plays.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// The picks and their numbered cuts, for all linked voices.
    Comp(Box<CompPlan>),
    /// Take some notes out of a clip and put others in. New ones win: a note
    /// that starts under one is gone, and one that reaches into it ends there.
    ///
    /// `remove` has their numbers. The first new note with one of these is that note
    /// changed, and keeps it. All others get a new one.
    Notes {
        clip: usize,
        remove: Vec<u32>,
        add: Vec<Note>,
    },
    /// One edit of selected notes across their source clips.
    Chord(ChordEdit),
    /// Put notes into a clip that is at least this long then. [`Project::again`] makes
    /// it. Whatever plays the clip stays where it is and as long as it is, and a sound in
    /// it comes back as often as before.
    Repeat {
        clip: usize,
        add: Vec<Note>,
        length: Quarters,
    },
    Length {
        clip: usize,
        length: Quarters,
    },
    /// Take some clips off the Arrangement and put others on, by track. New ones
    /// win: they cut whatever they cover, and what is left of it plays on where
    /// it would have been. A deletion or paired move needs every original
    /// placement, including its id.
    Place {
        remove: Vec<(usize, Placement)>,
        add: Vec<(usize, Placement)>,
    },
    /// An Arrangement edit and the parts of its lanes that follow it.
    Follow(Box<Follow>),
    /// A split, trim or slip made by [`Project::phrase`].
    Phrase(Replacement),
    /// Add one scene from a selection on the Arrangement.
    MakeScene(MakeScene),
    Slice(Box<SlicePlan>),
    /// Give selected Arrangement clips their own notes and audio cuts.
    Independent(Independent),
    /// Change one or more source windows, leaving the files alone.
    Windows(Box<SoundPlan>),
    /// Add a track or replace the selection in a particular instrument.
    /// A file is only needed on first import.
    Sample {
        on: Option<Id>,
        selection: crate::Sample,
        import: Option<Box<Sound>>,
    },
    /// Change a shared beat map and all the readings that need new units.
    Anchors(Box<AnchorPlan>),
    /// Place clips from the Launcher or the clipboard together.
    Arrange(Arrange),
    /// Start an empty song on its own instrument. In the Arrangement
    /// use Start, in the Launcher make the first scene as well.
    FirstClip {
        at: Option<Quarters>,
    },
    /// An empty bar in an empty slot.
    NewClip {
        track: usize,
        row: usize,
    },
    /// An empty bar on the Arrangement.
    NewClipAt {
        track: usize,
        at: Quarters,
    },
    /// Have a sound play from the first beat of a clip. A new one gets as many whole bars
    /// as it needs, and so does one that was empty.
    AddSound {
        sound: Box<Sound>,
        onto: Onto,
    },
    /// Take every sound out of a clip.
    RemoveSounds(usize),
    Slot {
        track: usize,
        row: usize,
        slot: Slot,
    },
    /// Move a clip reference to an empty slot. Each pair is (track, scene).
    MoveSlot {
        from: (usize, usize),
        to: (usize, usize),
    },
    AddScene,
    AddTrack,
    /// An instrument or effect picked in the browser, as one undo step.
    DeviceTrack {
        name: String,
        device: Box<Device>,
        control: Option<String>,
        launcher: bool,
    },
    RemoveScene(usize),
    RemoveBank(Id),
    /// It goes with its part of the Arrangement, its slots, its controls and the
    /// pads that did something to it. Devices that listened to it listen to
    /// nothing.
    RemoveTrack(usize),
    /// Put a new track in front of the first of these, and have them go into it.
    Group(Vec<usize>),
    /// Have a track go into another one, or into the master.
    Into {
        track: usize,
        into: Option<usize>,
    },
    /// Give another track a share of this one, or none if there is no volume. It
    /// stops at the furthest it can be set. One that is there has an address too.
    Send {
        track: usize,
        to: usize,
        volume: Option<f32>,
        before_volume: bool,
    },
    /// A track that is there to be given shares of others.
    AddReturn,
    /// A sidechain or an additional plugin output.
    Connect(crate::PortEdit),
    /// Change parallel chains without renumbering what is in them.
    Rack(RackEdit),
    Macro(crate::MacroEdit),
    /// Change what a track plays through, or the master, which is counted after
    /// the last track.
    Chain {
        track: usize,
        change: Chain,
    },
    /// Give a track a color, in degrees, or the one for its place again.
    Hue {
        track: usize,
        hue: Option<u16>,
    },
    /// Call something by another name. Nothing can be left without one.
    Name {
        what: Named,
        name: String,
    },
    /// What repeats, and whether it does. It starts no earlier than the song and
    /// lasts at least a beat.
    Loop(Region),
    /// Change how fast the song goes, from some beat on.
    Tempo(TempoEdit),
    /// Have another time signature hold from a bar on, or the one that holds before
    /// it. Later ones stay with their bars.
    Meter {
        bar: u32,
        meter: Option<Meter>,
    },
    /// Give a setting of a plugin a control, whose lane begins with where it is now.
    Automate {
        at: Address,
        name: String,
        value: f64,
        /// Its lane goes in lines from point to point, and not in steps.
        line: bool,
    },
    RemoveControl(Id),
    /// Change the lane of a control.
    Lane {
        control: Id,
        edit: LaneEdit,
    },
    /// Assign a control to a device pad without turning it.
    AssignAxis {
        part: Id,
        axis: crate::Axis,
        what: Option<What>,
    },
    /// Set anything that can be turned, no further than it goes. Without a value a
    /// device forgets the setting.
    Set {
        at: Address,
        value: Option<Value>,
    },
    /// Hear only this track and others like it. That is for listening, so it has no
    /// address.
    Solo {
        track: usize,
        on: bool,
    },
}

/// Where a sound goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Onto {
    /// Into a new clip, in place of whatever is there.
    Slot { track: usize, row: usize },
    /// The same on the Arrangement.
    At { track: usize, at: Quarters },
    /// At this point on a new track, leaving every other clip alone.
    New { at: Quarters },
    /// Into this clip, in place of the sounds that it has.
    Clip(usize),
}

/// A change of the devices of a track. Controls and pads stay with the device
/// that they turn, and go when it does.
#[derive(Clone, Debug, PartialEq)]
pub enum Chain {
    /// Put a device in this place, with a control of this name if it has one.
    Add {
        at: usize,
        device: Device,
        control: Option<String>,
    },
    Remove(usize),
    /// Take a device out, and put it back in at `to`.
    Move {
        from: usize,
        to: usize,
    },
    Replace {
        at: usize,
        device: Device,
    },
}

/// Something that has a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Track(usize),
    Scene(usize),
    Clip(usize),
}

impl Edit {
    #[must_use]
    pub fn set(part: Id, what: &str, value: impl Into<Value>) -> Self {
        let (at, value) = (Address::new(part, what), Some(value.into()));
        Self::Set { at, value }
    }

    /// What undoing it is called. If it sets something, ask [`Project::called`], because
    /// a send and a device can have a volume too.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Comp(plan) => plan.name,
            Self::Chord(plan) => plan.name(),
            Self::Notes { remove, add, .. } => match (remove.is_empty(), add.is_empty()) {
                (true, _) => "Add notes",
                (_, true) => "Delete notes",
                _ => "Change notes",
            },
            Self::Repeat { .. } => "Duplicate notes",
            Self::Length { .. } => "Clip length",
            Self::Place { remove, add } => match (remove.is_empty(), add.is_empty()) {
                (true, _) => "Add clips",
                (_, true) => "Delete clips",
                _ => "Move clips",
            },
            Self::Follow(edit) => edit.name(),
            Self::Phrase(edit) => edit.name(),
            Self::Independent(edit) => edit.name(),
            Self::MakeScene(_) => "Make scene",
            Self::Slice(_) => "Slice sound",
            Self::Arrange(edit) => edit.name(),
            Self::FirstClip { .. } | Self::NewClip { .. } | Self::NewClipAt { .. } => "New clip",
            Self::Windows(plan) => plan.name(),
            Self::Sample { on: None, .. } => "New sampler",
            Self::Sample { .. } => "Set sample",
            Self::Anchors(plan) => plan.name,
            Self::AddSound { .. } => "Add sound",
            Self::RemoveSounds(_) => "Delete sound",
            Self::Slot { .. } => "Slot",
            Self::MoveSlot { .. } => "Move clip",
            Self::AddScene => "Add scene",
            Self::AddTrack | Self::DeviceTrack { .. } => "Add track",
            Self::RemoveScene(_) => "Delete scene",
            Self::RemoveBank(_) => "Delete slice bank",
            Self::RemoveTrack(_) => "Delete track",
            Self::Group(_) => "Group",
            Self::Into { .. } => "Output",
            Self::Connect(change) => change.name(),
            Self::Rack(change) => change.name(),
            Self::Macro(change) => change.name(),
            Self::Send { volume: None, .. } => "Delete send",
            Self::Send { .. } => "Send",
            Self::AddReturn => "Add return",
            Self::Chain { change, .. } => match change {
                Chain::Add { .. } => "Add device",
                Chain::Remove(_) => "Delete device",
                Chain::Move { .. } => "Move device",
                Chain::Replace { .. } => "Change device",
            },
            Self::Hue { .. } => "Color",
            Self::Name { .. } => "Rename",
            Self::Loop(_) => "Loop",
            Self::Tempo(edit) => edit.name(),
            Self::Meter { .. } => "Time signature",
            Self::AssignAxis { .. } => "Assign X/Y",
            Self::Automate { .. } => "Automate",
            Self::RemoveControl(_) => "Delete lane",
            Self::Lane { edit, .. } => edit.name(),
            Self::Set { at, .. } => match &at.what {
                What::Name(what) if what == What::VOLUME => "Volume",
                What::Name(what) if what == What::PAN => "Pan",
                What::Name(what) if what == What::MUTED => "Mute",
                What::Name(_) | What::Number(_) => "Device setting",
            },
            Self::Solo { .. } => "Solo",
        }
    }
}

impl Project {
    /// What undoing an edit of this song is called.
    #[must_use]
    pub fn called(&self, edit: &Edit) -> &'static str {
        let found = match edit {
            Edit::Set { at, .. } => self.part_at(at.part),
            _ => None,
        };
        match found {
            Some((_, Within::Send(_))) => "Send",
            Some((_, Within::Device(_) | Within::Macro(..))) => "Device setting",
            Some((_, Within::Itself)) | None => edit.name(),
        }
    }

    pub fn apply(&mut self, edit: &Edit) {
        let _accepted = self.try_apply(edit);
    }

    /// # Errors
    /// A connection refused, for instance when a copied plugin
    /// would end up on its own key. Keep the entire old chain.
    pub fn try_apply(&mut self, edit: &Edit) -> Result<(), &'static str> {
        let may_listen = match edit {
            Edit::Chain {
                change: Chain::Add { device, .. } | Chain::Replace { device, .. },
                ..
            } => {
                !device.inputs.is_empty()
                    || device.listens_to().is_some()
                    || self.has_ports()
                    || device.is_rack()
                    || device.layer.is_some()
                    || device.reading.is_some()
                    || device.rack.is_some()
                    || self.has_racks()
            }
            Edit::Chain { .. } => self.has_racks(),
            Edit::Rack(_) | Edit::Macro(_) | Edit::Sample { .. } | Edit::DeviceTrack { .. } => true,
            Edit::Set { at, .. } => matches!(&at.what, What::Name(name) if name == Device::BY),
            _ => false,
        };
        // A fader or automation gesture can arrive many times per
        // frame. These edits never write a clip, file, map or group
        // of passes. Keep the transaction for anything else.
        let lanes = !self.comps.is_empty()
            && !matches!(
                edit,
                Edit::Set { .. }
                    | Edit::Solo { .. }
                    | Edit::Lane { .. }
                    | Edit::Send { .. }
                    | Edit::Hue { .. }
                    | Edit::Name { .. }
                    | Edit::Loop(_)
                    | Edit::Tempo(_)
                    | Edit::Meter { .. }
            );
        let before = (may_listen || lanes).then(|| self.clone());
        // Only the lists of sources and placements can change in
        // a note edit. Keep their shared parts for joining splits
        // and rollback without copying every automation point.
        let music = matches!(
            edit,
            Edit::Chord(_) | Edit::Notes { .. } | Edit::Repeat { .. } | Edit::Length { .. }
        )
        .then(|| Self {
            clips: self.clips.clone(),
            tracks: self.tracks.clone(),
            ..Self::default()
        });
        let result = self.make(edit).and_then(|()| {
            // A layer of a copied rack must never steal a later
            // device's identity before the duplicate repair runs.
            if may_listen {
                self.check_layer_ids()?;
            }
            self.tell_apart();
            if let Some(previous) = &music {
                self.recount_rolls(previous)?;
            }
            if lanes {
                self.check_comps()?;
            }
            if may_listen {
                self.check_racks()?;
                self.check_samples()?;
                self.check_keys()?;
                self.check_ports()?;
            }
            Ok(())
        });
        if result.is_err() {
            if let Some(before) = before {
                *self = before;
            } else if let Some(music) = music {
                self.clips = music.clips;
                self.tracks = music.tracks;
            }
        }
        result
    }

    fn rename(&mut self, what: Named, name: &str) {
        let old = match what {
            Named::Track(track) => self.tracks.get_mut(track).map(|track| &mut track.name),
            Named::Scene(row) => self.scenes.get_mut(row).map(|row| &mut row.name),
            Named::Clip(clip) => self.clips.get_mut(clip).map(|clip| &mut clip.name),
        };
        let name = one_line(name);
        if let Some(old) = old.filter(|_| !name.is_empty()) {
            *old = name;
        }
    }

    fn set_loop(&mut self, region: Region) {
        let region = Region {
            at: region.at.max(Quarters::ZERO),
            length: region.length.max(Region::SHORTEST),
            on: region.on,
        };
        if region.whole().is_some() {
            self.region = region;
        }
    }

    fn make(&mut self, edit: &Edit) -> Result<(), &'static str> {
        match edit {
            Edit::Comp(plan) => plan.apply(self)?,
            Edit::Chord(plan) => self.apply_chord(plan),
            Edit::Notes { clip, remove, add } => self.replace_notes(*clip, remove, add),
            Edit::Repeat { clip, add, length } => self.repeat(*clip, add, *length),
            Edit::Length { clip, length } => {
                self.set_length(*clip, *length);
            }
            Edit::Place { remove, add } => self.place(remove, add),
            Edit::Follow(edit) => self.carry(edit),
            Edit::Phrase(edit) => self.replace_phrase(edit),
            Edit::Independent(edit) => self.detach(edit),
            Edit::MakeScene(edit) => self.append_scene(edit),
            Edit::Slice(edit) => self.slice_clips(edit),
            Edit::Arrange(edit) => self.put_group(edit),
            Edit::FirstClip { at } => self.first_clip(*at)?,
            Edit::NewClip { track, row } => self.new_clip(*track, *row),
            Edit::NewClipAt { track, at } => self.new_clip_at(*track, *at),
            Edit::Windows(plan) => self.apply_sounds(plan),
            Edit::Sample {
                on,
                selection,
                import,
            } => self.set_sample(*on, *selection, import.as_deref())?,
            Edit::Anchors(plan) => plan.apply(self),
            Edit::AddSound { sound, onto } => self.put_sound(sound, *onto),
            Edit::RemoveSounds(clip) => {
                if let Some(clip) = self.clips.get_mut(*clip) {
                    clip.sounds.clear();
                }
            }
            Edit::MoveSlot { from, to } => self.move_slot(*from, *to)?,
            Edit::Slot { track, row, slot } => self.set_slot(*track, *row, *slot),
            Edit::AssignAxis { part, axis, what } => self.assign(*part, *axis, what.as_ref()),
            Edit::Set { at, value } => self.set(at, value.as_ref()),
            Edit::Solo { track, on } => {
                if let Some(track) = self.tracks.get_mut(*track) {
                    track.mix.soloed = *on;
                }
            }
            Edit::Automate {
                at: turns,
                name,
                value,
                line,
            } => {
                let mut first = Step::new(Quarters::ZERO, *value);
                first.line = *line;
                self.automate(turns, name, first);
            }
            Edit::RemoveControl(gone) => self.keep_controls(|control| control.id != *gone),
            Edit::Lane { control, edit } => self.edit_lane(*control, edit.clone()),
            Edit::RemoveScene(row) => self.remove_scene(*row),
            Edit::RemoveBank(id) => self.remove_bank(*id),
            Edit::RemoveTrack(track) => self.remove_track(*track),
            Edit::Group(tracks) => self.group(tracks),
            Edit::Connect(change) => self.connect(change)?,
            Edit::Rack(change) => self.edit_rack(change)?,
            Edit::Macro(change) => self.edit_macro(change)?,
            Edit::Into { track, into } => self.go_into(*track, *into),
            Edit::Send {
                track,
                to,
                volume,
                before_volume,
            } => self.give(*track, *to, *volume, *before_volume),
            Edit::AddReturn => {
                self.insert_track(self.tracks.len(), self.named("Return "));
            }
            Edit::Chain { track, change } => self.change_chain(*track, change),
            Edit::Hue { track, hue } => {
                if let Some(track) = self.tracks.get_mut(*track) {
                    track.hue = hue.map(|hue| hue % CIRCLE);
                }
            }
            Edit::Name { what, name } => self.rename(*what, name),
            Edit::Loop(region) => self.set_loop(*region),
            Edit::Tempo(edit) => self.edit_tempo(edit),
            Edit::Meter { bar, meter } => self.edit_meter(*bar, *meter),
            Edit::AddScene => self.scenes.push(Row {
                name: format!("Scene {}", self.scenes.len() + 1),
                ..Row::default()
            }),
            Edit::DeviceTrack {
                name,
                device,
                control,
                launcher,
            } => self.device_track(name, device, control.as_deref(), *launcher)?,
            Edit::AddTrack => self.instrument_track(
                format!("Track {}", self.tracks.len() + 1),
                Device::new("bass", Settings::new()),
            ),
        }
        Ok(())
    }

    /// Where the last clip of the Arrangement ends.
    #[must_use]
    pub fn end(&self) -> Quarters {
        let placements = self.tracks.iter().flat_map(|track| &track.placements);
        let ends = placements.filter_map(|placed| placed.at.plus(placed.length).ok());
        ends.max().unwrap_or_default()
    }

    /// A slot that can be changed. Rows are written without their empty ends.
    fn slot_mut(&mut self, track: usize, row: usize) -> Option<&mut Slot> {
        if track >= self.tracks.len() {
            return None;
        }
        let slots = &mut self.scenes.get_mut(row)?.slots;
        if slots.len() <= track {
            slots.resize(track + 1, Slot::Empty);
        }
        slots.get_mut(track)
    }
}

impl Project {
    fn set_slot(&mut self, track: usize, row: usize, slot: Slot) {
        if let Some(old) = self.slot_mut(track, row) {
            *old = slot;
        }
    }

    fn move_slot(
        &mut self,
        (track, row): (usize, usize),
        (onto, scene): (usize, usize),
    ) -> Result<(), &'static str> {
        let Some(clip @ Slot::Clip(_)) = self
            .scenes
            .get(row)
            .and_then(|s| s.slots.get(track))
            .copied()
        else {
            return Err("The clip is gone.");
        };
        if track >= self.tracks.len() {
            return Err("The track is gone.");
        }
        let dest = self
            .slot_mut(onto, scene)
            .ok_or("The destination is gone.")?;
        if *dest != Slot::Empty {
            return Err("Choose an empty slot.");
        }
        *dest = clip;
        self.scenes[row].slots[track] = Slot::Empty;
        Ok(())
    }
}

#[test]
fn moving_to_a_short_row_keeps_the_clip_and_never_overwrites_a_slot() {
    let mut song = Project::default();
    for edit in [
        Edit::AddTrack,
        Edit::AddTrack,
        Edit::AddScene,
        Edit::AddScene,
        Edit::NewClip { track: 0, row: 0 },
    ] {
        song.try_apply(&edit).unwrap();
    }
    let initial = song.clone();
    for to in [(0, 0), (2, 1), (0, 2)] {
        assert!(
            song.try_apply(&Edit::MoveSlot { from: (0, 0), to })
                .is_err()
        );
        assert_eq!(song, initial);
    }
    let move_clip = Edit::MoveSlot {
        from: (0, 0),
        to: (1, 1),
    };
    song.try_apply(&move_clip).unwrap();
    assert_eq!(song.scenes[1].slots, [Slot::Empty, Slot::Clip(0)]);
    assert_eq!(song.scenes[0].slots[0], Slot::Empty);
    assert_eq!(song.clips, initial.clips);
    let after = song.clone();
    assert!(song.try_apply(&move_clip).is_err());
    assert_eq!(song, after);
    for slot in [Slot::Stop, Slot::BackToArrangement, Slot::Clip(0)] {
        song.scenes[0].slots[0] = slot;
        let before = song.clone();
        assert!(
            song.try_apply(&Edit::MoveSlot {
                from: (1, 1),
                to: (0, 0)
            })
            .is_err()
        );
        assert_eq!(song, before);
    }
}
