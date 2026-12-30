//! A song as it is edited, undone and saved.

#![forbid(unsafe_code)]

mod address;
mod anchors;
mod axes;
mod beats;
mod checked;
mod comp;
mod connect;
mod control;
mod document;
mod edit;
mod fields;
mod file;
mod format;
mod history;
mod hue;
mod id;
mod json;
mod lane;
mod list;
pub mod macros;
mod mend;
mod note;
mod number;
mod pads;
pub mod parameter;
mod plugin;
mod preset;
pub mod racks;
mod rolls;
mod route;
pub mod sampler;
mod sounds;
mod stretch;
mod take;
mod tempo;
mod vault;

pub use address::{Address, Within};
pub use anchors::{Anchor, BeatMap};
pub use axes::{Axes, Axis};
pub use beats::read_beat;
pub use checked::{Checked, SoundFile};
pub use comp::{Comp, Pick, TakeLane, TakeLanes};
pub use connect::{Connection, Connections, Patch, Port, PortEdit};
pub use control::{Control, Step, What};
pub use document::{
    Clip, Device, Does, Mapping, Mix, OpenError, Placement, Project, Region, Row, Settings, Slot,
    Track, Trigger,
};
pub use edit::{
    AnchorDraft, AnchorPlan, Arrange, Bounce, BounceSource, Chain, Chord, ChordEdit, ClipLanes,
    CompPlan, CrossfadePlan, Edit, Follow, Groove, Hit, Independent, MakeScene, Named,
    NoteClipboard, Onto, Phrase, RackEdit, Replacement, SlicePlan, SoundChange, SoundPiece,
    SoundPlan, SoundSelection, SoundSettings, Swing, TakeEdit,
};
pub use file::{SaveError, SongRevision, open, open_revision, save, save_revision};
pub use format::{Beside, Opened};
pub use history::History;
pub use hue::HUES;
pub use id::Id;
pub use lane::LaneEdit;
pub use list::{Iter, List, Part, PartRef};
pub use macros::{Macro, MacroEdit, Push};
pub use note::{Note, NoteExtra};
pub use pads::{Pad, PadBank, PadSound, Pads};
pub use parameter::Parameter;
pub use plugin::{Format, Memory, Plugin};
pub use preset::{RackPreset, RackSound};
pub use racks::{Layer, Layout, Rack};
pub use rolls::Rolls;
pub use route::{Send, Strip};
pub use sampler::Sample;
pub use sounds::{
    Crossfade, Cut, Exact, Gap, Gathered, Playback, Reading, Sound, gather, sound_level,
    speed_reader,
};
pub use stretch::Stretch;
pub use take::{LanePlan, Pass, PendingTake, Recorded};
pub use tempo::{MeterChange, TempoEdit, TempoPoint};
pub use vault::{
    Captured, KeptTake, Label, Lost, LostSound, OnePass, RecoverySource, Refusal, RefusalReason,
    Taken, Unsaved, Vault, VerifiedTake,
};
