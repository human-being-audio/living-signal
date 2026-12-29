use std::num::{NonZeroU16, NonZeroU32};

use serde::{Deserialize, Deserializer, Serialize};
use timing::Quarters;
use touch::{Tuning, Velocity};

use crate::{beats, document::Unknown, number};

/// A note in a clip. A song can have hundreds of thousands, so whatever goes without
/// saying is left out of its file.
/// Two are equal if they are played the same, whoever they are.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Note {
    /// Which note of its clip it is. See [`Clip::numbered`](crate::Clip::numbered).
    #[serde(
        default,
        deserialize_with = "number::read",
        skip_serializing_if = "number::is_none"
    )]
    pub number: u32,
    /// In thousandths. A missing value always plays.
    #[serde(
        default = "always",
        deserialize_with = "chance",
        skip_serializing_if = "certain"
    )]
    pub chance: u16,
    /// Notes in a chord, or the parts of a split, can share a draw.
    #[serde(
        default,
        deserialize_with = "crate::rolls::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub rolls_as: Option<NonZeroU32>,
    #[serde(with = "beats")]
    pub at: Quarters,
    #[serde(with = "beats")]
    pub length: Quarters,
    pub key: u8,
    /// How hard its key is pressed, in 16 bits.
    #[serde(default, with = "velocity", skip_serializing_if = "velocity::is_usual")]
    pub velocity: Velocity,
    /// How fast its key is let go, in 16 bits.
    #[serde(
        default = "velocity::none",
        with = "velocity",
        skip_serializing_if = "velocity::is_none"
    )]
    pub release: Velocity,
    /// How far it is from its key, in parts of a semitone, of which there are 2^25.
    #[serde(default, with = "tuning", skip_serializing_if = "tuning::is_none")]
    pub tuning: Tuning,
    /// Positions among the gestures on the same frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press_order: Option<NonZeroU16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_order: Option<NonZeroU16>,
    /// Sparse fields cost only a pointer on an ordinary note.
    #[serde(flatten, deserialize_with = "if_any")]
    pub extra: Option<Box<NoteExtra>>,
}

/// Only present on a note with additional information.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteExtra {
    #[serde(
        default,
        deserialize_with = "crate::rolls::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) from_roll: Option<FromRoll>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl NoteExtra {
    /// Keep the fields in the song which this program does not know.
    #[must_use]
    pub fn with_fields(unknown: Unknown) -> Option<Box<Self>> {
        (!unknown.is_empty()).then(|| {
            Box::new(Self {
                unknown,
                ..Self::default()
            })
        })
    }
}

/// The old draw, when Crop writes several turns into one cycle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FromRoll {
    pub number: NonZeroU32,
    pub turn: u32,
    #[serde(flatten)]
    pub unknown: Unknown,
}

/// It has no length yet, and is played as usual.
impl Default for Note {
    fn default() -> Self {
        model::Note::default().into()
    }
}

const fn always() -> u16 {
    1000
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes the value by reference"
)]
const fn certain(value: &u16) -> bool {
    *value == always()
}

fn chance<'de, D: Deserializer<'de>>(from: D) -> Result<u16, D::Error> {
    let value = u16::deserialize(from)?;
    if value > always() {
        return Err(serde::de::Error::custom("chance is above 100%"));
    }
    Ok(value)
}

impl Note {
    /// Additional fields from the file, if any.
    #[must_use]
    pub fn unknown(&self) -> Option<&Unknown> {
        self.extra
            .as_ref()
            .map(|more| &more.unknown)
            .filter(|u| !u.is_empty())
    }

    pub(crate) fn original_roll(&self) -> Option<&FromRoll> {
        self.extra.as_ref()?.from_roll.as_ref()
    }

    /// A new number for the same sound must not decide the next
    /// hit. An earlier crop may already carry its own turn and fields.
    pub(crate) fn keep_draw(&mut self) {
        if (self.chance != 1000 || self.rolls_as.is_some())
            && let Some(number) = self.draw_number()
        {
            self.extra
                .get_or_insert_with(Default::default)
                .from_roll
                .get_or_insert_with(|| FromRoll {
                    number,
                    turn: 0,
                    unknown: Unknown::new(),
                });
        }
    }

    pub(crate) fn forget_roll(&mut self) {
        if let Some(extra) = &mut self.extra {
            extra.from_roll = None;
            if extra.unknown.is_empty() {
                self.extra = None;
            }
        }
    }

    /// The group or the note's own lasting number.
    #[must_use]
    pub fn draw_number(&self) -> Option<NonZeroU32> {
        self.rolls_as.or_else(|| NonZeroU32::new(self.number))
    }
}

impl From<&Note> for model::Note {
    fn from(note: &Note) -> Self {
        Self {
            at: note.at,
            length: note.length,
            key: note.key,
            velocity: note.velocity,
            release: note.release,
            tuning: note.tuning,
            press_order: note.press_order,
            release_order: note.release_order,
        }
    }
}

impl From<model::Note> for Note {
    fn from(note: model::Note) -> Self {
        let model::Note {
            at,
            length,
            key,
            velocity,
            release,
            tuning,
            press_order,
            release_order,
        } = note;
        Self {
            at,
            length,
            key,
            velocity,
            release,
            tuning,
            press_order,
            release_order,
            number: 0,
            chance: always(),
            rolls_as: None,
            extra: None,
        }
    }
}

fn if_any<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Box<NoteExtra>>, D::Error> {
    let extra = NoteExtra::deserialize(from)?;
    Ok((extra.from_roll.is_some() || !extra.unknown.is_empty()).then(|| extra.into()))
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes everything on this way"
)]
mod velocity {
    use serde::{Deserialize, Deserializer, Serializer};
    use touch::Velocity;

    pub(super) const fn none() -> Velocity {
        Velocity::NONE
    }

    pub(super) fn is_none(velocity: &Velocity) -> bool {
        *velocity == Velocity::NONE
    }

    pub(super) fn is_usual(velocity: &Velocity) -> bool {
        *velocity == Velocity::USUAL
    }

    pub(super) fn serialize<S: Serializer>(velocity: &Velocity, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_u16(velocity.get())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Velocity, D::Error> {
        u16::deserialize(from).map(Velocity::new)
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes everything on this way"
)]
mod tuning {
    use serde::{Deserialize, Deserializer, Serializer};
    use touch::Tuning;

    pub(super) fn is_none(tuning: &Tuning) -> bool {
        *tuning == Tuning::NONE
    }

    pub(super) fn serialize<S: Serializer>(tuning: &Tuning, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_i32(tuning.get())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Tuning, D::Error> {
        i32::deserialize(from).map(Tuning::new)
    }
}
