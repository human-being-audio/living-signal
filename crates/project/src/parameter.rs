//! The plain numbers on our own devices. A song names a setting.
//! Only a prepared engine and its device use the short number.

use serde_json::Value;

use crate::{Device, Settings, What};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parameter {
    pub id: u32,
    pub key: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub least: f64,
    pub most: f64,
    pub usual: f64,
}

const fn knob(
    id: u32,
    key: &'static str,
    name: &'static str,
    unit: &'static str,
    least: f64,
    most: f64,
    usual: f64,
) -> Parameter {
    Parameter {
        id,
        key,
        name,
        unit,
        least,
        most,
        usual,
    }
}

pub const VOLUME: Parameter = knob(0, What::VOLUME, "Volume", "dB", -60.0, 6.0, 0.0);
pub const PAN: Parameter = knob(1, What::PAN, "Pan", "pan", -1.0, 1.0, 0.0);
pub const MUTED: Parameter = knob(2, What::MUTED, "Mute", "", 0.0, 1.0, 0.0);
pub const SEND: Parameter = Parameter {
    name: "Send",
    usual: -60.0,
    ..VOLUME
};

pub const ROOT: Parameter = knob(0, "root", "Root key", "key", 0., 127., 60.);
pub const TUNE: Parameter = knob(1, "tune", "Tune", "cents", -1200., 1200., 0.);
pub const ONE_SHOT: Parameter = knob(2, "one_shot", "One shot", "", 0., 1., 0.);
pub const PITCH: Parameter = knob(0, "pitch", "Pitch", "Hz", 30.0, 110.0, 47.0);
pub const SWEEP: Parameter = knob(1, "sweep", "Sweep", "turns", 0.0, 12.0, 6.0);
pub const DECAY: Parameter = knob(2, "decay", "Decay", "ms", 30.0, 230.0, 130.0);
pub const CUTOFF: Parameter = knob(0, "cutoff", "Cutoff", "Hz", 40.0, 6_000.0, 700.0);
pub const SPREAD: Parameter = knob(1, "spread", "Spread", "%", 0.0, 3.0, 0.7);
pub const OVERSAMPLING: Parameter = knob(0, What::OVERSAMPLING, "Oversampling", "", 0.0, 1.0, 0.0);
pub const DRIVE: Parameter = knob(1, "drive", "Drive", "×", 0.0, 8.0, 2.5);
pub const DEPTH: Parameter = knob(0, "depth", "Depth", "%", 0.0, 100.0, 100.0);
pub const FEEDBACK: Parameter = knob(0, "feedback", "Feedback", "%", 0.0, 90.0, 45.0);
pub const STRENGTH: Parameter = knob(0, "strength", "Strength", "×", 0.0, 16.0, 5.0);
pub const CLIP: Parameter = knob(0, "drive", "Drive", "×", 0.0, 8.0, 1.0);

impl Parameter {
    #[must_use]
    pub const fn is_switch(self) -> bool {
        self.unit.is_empty()
    }

    /// Limit only the result. Leave points beyond the range in place.
    #[must_use]
    pub fn limited(self, value: f64) -> f64 {
        if !value.is_finite() {
            self.usual
        } else if self.key == SELECTOR.key || self.key == ROOT.key {
            value.clamp(self.least, self.most).round()
        } else if self.is_switch() {
            f64::from(value >= 0.5)
        } else {
            value.clamp(self.least, self.most)
        }
    }

    #[must_use]
    pub fn base(self, settings: &Settings) -> f64 {
        let value = settings.get(self.key).and_then(Value::as_f64);
        value.map_or(self.usual, |value| self.limited(value))
    }
}

pub const AMOUNT: Parameter = knob(0, "amount", "Amount", "ratio", 0.0, 1.0, 0.0);
pub const SELECTOR: Parameter = knob(0, "selector", "Selector", "position", 0.0, 127.0, 0.0);

const KINDS: &[(&str, &[Parameter])] = &[
    (crate::racks::NOTES, &[SELECTOR]),
    (crate::racks::INSTRUMENT, &[SELECTOR]),
    (crate::racks::EFFECT, &[SELECTOR]),
    ("sampler", &[ROOT, TUNE, ONE_SHOT]),
    ("kick", &[PITCH, SWEEP, DECAY]),
    ("bass", &[CUTOFF, SPREAD]),
    ("drive", &[OVERSAMPLING, DRIVE]),
    ("gate", &[DEPTH]),
    ("echo", &[FEEDBACK]),
    ("ducker", &[STRENGTH]),
    ("soft clipper", &[CLIP]),
];

pub(crate) fn added_key(key: &str) -> bool {
    key != What::OVERSAMPLING
        && KINDS
            .iter()
            .any(|(_, settings)| settings.iter().any(|p| p.key == key))
}

impl Device {
    #[must_use]
    pub fn known_role(&self) -> bool {
        self.is_plugin()
            || self.kind == "lookahead"
            || KINDS.iter().any(|(kind, _)| self.kind == *kind)
    }

    #[must_use]
    pub fn parameters(&self) -> &'static [Parameter] {
        if !self.has_version() {
            return &[];
        }
        let known = KINDS.iter().find(|(name, _)| self.kind == *name);
        known.map_or(&[], |(_, settings)| *settings)
    }

    #[must_use]
    pub fn parameter(&self, key: &str) -> Option<Parameter> {
        self.parameters().iter().copied().find(|one| one.key == key)
    }
}

impl Device {
    /// Only settings that need a new graph distinguish the two. A
    /// continuous edit must leave the old voices and delay lines alone.
    #[must_use]
    pub fn wired_like(&self, other: &Self) -> bool {
        if self.id != other.id
            || self.kind != other.kind
            || self.sound != other.sound
            || !self.same_split(other)
            || self.layer != other.layer
            || self.reading != other.reading
            || self.inputs != other.inputs
            || self.unknown != other.unknown
        {
            return false;
        }
        let fixed = |(name, _): &(&String, &Value)| self.parameter(name).is_none();
        self.settings
            .iter()
            .filter(fixed)
            .eq(other.settings.iter().filter(fixed))
    }
}

#[cfg(test)]
mod tests {
    use super::KINDS;

    #[test]
    fn each_knob_has_its_own_place_in_the_three_slots() {
        for &(kind, knobs) in KINDS {
            assert!(!knobs.is_empty() && knobs.len() <= 3, "{kind}");
            for (i, knob) in knobs.iter().enumerate() {
                assert_eq!(knob.id as usize, i, "{kind} {}", knob.key);
                assert!(knobs[..i].iter().all(|p| p.key != knob.key));
                assert!(knob.least < knob.most);
                assert!((knob.least..=knob.most).contains(&knob.usual));
                assert_eq!(knob.limited(f64::NAN).to_bits(), knob.usual.to_bits());
            }
        }
    }
}
