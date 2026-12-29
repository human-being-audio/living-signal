//! Where the settings of a device are that a song turns.

use std::sync::atomic::{
    AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};

use crate::remote::{Told, What};

/// How many settings of one device a song can turn.
pub const SETTINGS: usize = 128;

/// Where an engine has them, whether or not the device was told.
#[derive(Debug)]
pub(crate) struct Settings(Vec<(u32, f64)>);

impl Settings {
    pub(crate) fn new() -> Self {
        Self(Vec::with_capacity(SETTINGS))
    }

    /// One more thing has happened.
    pub(crate) fn hear(&mut self, told: Told) {
        let What::Set { setting, value } = told.what else {
            return;
        };
        let mut known = self.0.iter_mut();
        if let Some(known) = known.find(|(known, _)| *known == setting) {
            known.1 = value;
        } else if self.0.len() < SETTINGS {
            self.0.push((setting, value));
        }
    }

    /// What to tell a device that was last told this, to have it where we are.
    pub(crate) fn put_right(&self, theirs: &LastTold) -> impl Iterator<Item = Told> {
        let differs = |setting, value: f64| {
            let told = theirs.get(setting);
            told.is_none_or(|told| told.to_bits() != value.to_bits())
        };
        let ours = self.0.iter().copied();
        let wrong = ours.filter(move |&(setting, value)| differs(setting, value));
        wrong.map(|(setting, value)| Told {
            at: 0,
            what: What::Set { setting, value },
        })
    }
}

/// What a device was last told about each of them, by whichever engine. Only the
/// one that is heard writes it.
#[derive(Debug)]
pub(crate) struct LastTold(Box<[Place]>);

/// One more than the number of the setting, and the bits of where it is. It is 0
/// if there is none here, and then there is none after it either.
#[derive(Debug, Default)]
struct Place {
    setting: AtomicU64,
    value: AtomicU64,
}

impl LastTold {
    pub(crate) fn new() -> Self {
        Self((0..SETTINGS).map(|_| Place::default()).collect())
    }

    /// The place of a setting, or the first that is free. `None` if every place
    /// is taken.
    fn place(&self, setting: u32) -> Option<&Place> {
        let mut places = self.0.iter();
        let number = u64::from(setting) + 1;
        places.find(|place| [0, number].contains(&place.setting.load(Acquire)))
    }

    fn get(&self, setting: u32) -> Option<f64> {
        let place = self.place(setting)?;
        let is_known = place.setting.load(Relaxed) != 0;
        is_known.then(|| f64::from_bits(place.value.load(Relaxed)))
    }

    /// The device is told this. One that there is no place for is unknown to
    /// whoever takes over, and is told again then, which does no harm.
    pub(crate) fn note(&self, told: Told) {
        if let What::Set { setting, value } = told.what
            && let Some(place) = self.place(setting)
        {
            place.value.store(value.to_bits(), Relaxed);
            place.setting.store(u64::from(setting) + 1, Release);
        }
    }
}
