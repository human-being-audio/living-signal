//! What a song turns, and where it has that over time.

pub(crate) mod source;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use timing::Quarters;

use crate::{Address, Id, beats, document::Unknown};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Control {
    pub id: Id,
    pub name: String,
    pub turns: Address,
    /// Where a plugin was when the lane was made. Our own devices
    /// keep this with their settings.
    pub base: Option<f64>,
    pub steps: Vec<Step>,
    pub unknown: Unknown,
}

impl Control {
    /// An edit or a repair can change either endpoint. Keep the points and
    /// lose just the old interpolation where it no longer describes the line.
    pub(crate) fn clean_lines(&mut self) -> usize {
        let mut removed = 0;
        for index in 0..self.steps.len() {
            let step = &self.steps[index];
            if let Some(line) = &step.source_line
                && self
                    .steps
                    .get(index + 1)
                    .is_none_or(|end| !line.fits(&step.clone().into(), &end.clone().into()))
            {
                self.steps[index].source_line = None;
                removed += 1;
            }
        }
        removed
    }

    /// The plugin's own number for what it turns, if that is on a plugin.
    #[must_use]
    pub const fn setting(&self) -> Option<u32> {
        match self.turns.what {
            What::Number(number) => Some(number),
            What::Name(_) => None,
        }
    }
}

/// What about a part of the song is turned.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum What {
    /// A plugin's own number, which never means anything else.
    Number(u32),
    /// On a device of ours, or in the mix.
    Name(String),
}

impl Default for What {
    fn default() -> Self {
        "".into()
    }
}

impl From<u32> for What {
    fn from(number: u32) -> Self {
        Self::Number(number)
    }
}

impl From<&str> for What {
    fn from(name: &str) -> Self {
        Self::Name(name.into())
    }
}

impl What {
    /// The one thing that a device of this kind had before that was written down.
    pub(crate) fn of(kind: &str) -> Self {
        let name = match kind {
            "drive" => Self::OVERSAMPLING,
            _ => "",
        };
        name.into()
    }

    /// In decibels, on a track, the master or a send.
    pub const VOLUME: &str = "volume";
    /// From -1, all the way left, to 1.
    pub const PAN: &str = "pan";
    pub const MUTED: &str = "muted";
    /// Whether a drive works at several times the rate.
    pub const OVERSAMPLING: &str = "oversampling";

    /// The same as something to turn.
    #[must_use]
    pub fn oversampling() -> Self {
        Self::OVERSAMPLING.into()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Step {
    #[serde(with = "beats")]
    pub at: Quarters,
    /// As the device counts it.
    pub value: f64,
    /// It goes in a straight line to the next step. Several can be on one beat:
    /// the first is what a line goes to, and the last holds from there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub line: bool,
    /// Keep the original instead of interpolating between rounded cuts.
    #[serde(default, with = "source", skip_serializing_if = "Option::is_none")]
    pub source_line: Option<Arc<model::SourceLine>>,
}

/// Switching thresholds and the sign of zero both survive a take.
impl PartialEq for Step {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at
            && self.line == other.line
            && self.value.to_bits() == other.value.to_bits()
            && self.source_line == other.source_line
    }
}

impl Step {
    /// A step that keeps its value.
    #[must_use]
    pub const fn new(at: Quarters, value: f64) -> Self {
        let line = false;
        Self {
            at,
            value,
            line,
            source_line: None,
        }
    }

    /// One that goes in a line to the next.
    #[must_use]
    pub const fn line(at: Quarters, value: f64) -> Self {
        let line = true;
        Self {
            at,
            value,
            line,
            source_line: None,
        }
    }
}

impl From<model::Step> for Step {
    fn from(
        model::Step {
            at,
            value,
            line,
            source_line,
        }: model::Step,
    ) -> Self {
        Self {
            at,
            value,
            line,
            source_line,
        }
    }
}

impl From<Step> for model::Step {
    fn from(
        Step {
            at,
            value,
            line,
            source_line,
        }: Step,
    ) -> Self {
        Self {
            at,
            value,
            line,
            source_line,
        }
    }
}
