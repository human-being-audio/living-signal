//! The selections played from the keys. A sampler does not
//! schedule a cut and never reads a track's clip reel.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::{Device, Exact, Project, Reading, Sound, document::Unknown, mend::Mends};

/// Charge each instrument, even when a copy might share the preparation.
pub const FRAMES: usize = 1 << 23;

pub(crate) const HELD: &str = "reading_held";

impl Reading {
    /// The interval to prepare at the original rate.
    ///
    /// # Errors
    /// A missing source, a non-integral or empty selection, a
    /// reading with a song clock or a selection too long for a key.
    pub fn selection(&self, file: &Sound) -> Result<Range<usize>, &'static str> {
        if self.sound != file.id || file.rate == 0 || !(1..=2).contains(&file.channels) {
            return Err("this sampler needs its original sound");
        }
        if self.map.is_some()
            || self.fade_offset != timing::Quarters::ZERO
            || self.phase.is_some()
            || self.advance != Exact::ZERO
            || self.limit.is_some()
            || self.fade_in != Exact::ZERO
            || self.fade_out != Exact::ZERO
        {
            return Err("choose a selection without a beat map, fades or joins");
        }
        let whole = |n: Exact| {
            n.as_whole()
                .and_then(|v| usize::try_from(v).ok())
                .ok_or("choose whole frames inside the recording")
        };
        let span = whole(self.from)?..whole(self.to.unwrap_or_else(|| Exact::whole(file.frames)))?;
        if span.is_empty() || span.end as u64 > file.frames {
            return Err("choose at least one frame inside the recording");
        }
        if span.len() as u64 > sound::SHORT {
            return Err("choose a shorter sample, up to 1,048,576 frames");
        }
        Ok(span)
    }
}

impl Device {
    /// A sampler at its usual pitch. The key follows the hold by default.
    #[must_use]
    pub fn sampler(reading: Reading) -> Self {
        let mut device = Self::new("sampler", crate::Settings::new());
        device.reading = Some(Box::new(reading));
        device
    }

    pub(crate) fn written_fields(&self) -> Cow<'_, Unknown> {
        let mut fields = Cow::Borrowed(&self.unknown);
        if let Some(reading) = &self.reading {
            let value = serde_json::to_value(reading).unwrap_or_default();
            fields.to_mut().insert("reading".into(), value);
        }
        fields
    }

    fn known_sampler(&self) -> bool {
        self.kind == "sampler" && self.has_version()
    }

    /// This version can set and play the instrument's selection.
    #[must_use]
    pub fn accepts_sample(&self) -> bool {
        self.known_sampler()
            && !self.unknown.contains_key("reading")
            && !self.unknown.contains_key(HELD)
    }
}

fn charge(left: &mut usize, reading: &Reading, file: Option<&Sound>) -> Result<(), &'static str> {
    let n = reading
        .selection(file.ok_or("a sampler needs a sound in the song")?)?
        .len();
    *left = left
        .checked_sub(n)
        .ok_or("the samplers together can hold 8,388,608 frames")?;
    Ok(())
}

impl Project {
    /// Only instruments with a decoded selection, including those in racks.
    pub fn samples(&self) -> impl Iterator<Item = &Reading> {
        self.strips()
            .flat_map(|t| &t.devices)
            .filter_map(|d| d.reading.as_deref())
    }

    /// Check the entire budget before preparing even one selection.
    ///
    /// # Errors
    /// A damaged or misplaced reading, or too much selected audio.
    pub fn check_samples(&self) -> Result<(), &'static str> {
        let mut left = FRAMES;
        let mut sound = None;
        for d in self.strips().flat_map(|t| &t.devices) {
            if let Some(r) = d.reading.as_deref() {
                if !d.accepts_sample() {
                    return Err("only a sampler can have a selection");
                }
                let lookup = sound.get_or_insert_with(|| self.sound_index());
                charge(&mut left, r, lookup(r.sound))?;
            }
        }
        Ok(())
    }

    /// Keep a retained reading from changing the sound on the next open.
    /// Only add a field when it would now pass all checks in file order.
    /// Invalid or still over-budget readings can round-trip untouched.
    pub(crate) fn held_samples(&self) -> HashSet<crate::Id> {
        let mut held = HashSet::new();
        let instruments = || {
            self.strips()
                .flat_map(|t| &t.devices)
                .filter(|d| d.known_sampler())
        };
        if !instruments().any(|d| !d.accepts_sample()) {
            return held;
        }
        let lookup = self.sound_index();
        let mut left = FRAMES;
        for d in instruments() {
            if let Some(r) = d.reading.as_deref() {
                // An invalid selection would be refused without spending anything.
                let _accepted = charge(&mut left, r, lookup(r.sound));
                continue;
            }
            // A held reading must never spend a later instrument's allowance.
            let mut available = left;
            let mut would_play = || {
                d.unknown
                    .get("reading")
                    .and_then(|raw| crate::json::part::<Reading>(raw).ok())
                    .is_some_and(|r| charge(&mut available, &r, lookup(r.sound)).is_ok())
            };
            if d.unknown.contains_key(HELD) || would_play() {
                held.insert(d.id);
            }
        }
        held
    }

    /// Leave a damaged selection in the file, silent. Never
    /// reinterpret a newer instrument's fields in our own version.
    pub(crate) fn open_samples(&mut self, mends: &mut Mends) {
        let mut left = FRAMES;
        let mut index = None;
        let tracks = self.tracks.iter_mut().chain([&mut self.master]);
        for track in tracks {
            for d in track.devices.iter_mut().filter(|d| d.known_sampler()) {
                if d.unknown.contains_key(HELD) {
                    mends.keep(format!(
                        "a sampler selection stays silent on {}",
                        track.name
                    ));
                    continue;
                }
                let Some(raw) = d.unknown.get("reading") else {
                    continue;
                };
                let files = index.get_or_insert_with(|| {
                    self.sounds
                        .iter()
                        .rev()
                        .map(|f| (f.id, f))
                        .collect::<HashMap<_, _>>()
                });
                let reading = crate::json::part::<Reading>(raw)
                    .map_err(|_| "a sampler selection cannot be read")
                    .and_then(|r| {
                        charge(&mut left, &r, files.get(&r.sound).copied())?;
                        Ok(r)
                    });
                match reading {
                    Ok(r) => {
                        d.unknown.remove("reading");
                        d.reading = Some(Box::new(r));
                    }
                    Err(why) => mends.keep(format!("{why} on {}", track.name)),
                }
            }
        }
    }
}

/// A draft can show a complete recording, even if the player still
/// has to choose a shorter interval before it will fit on a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub sound: crate::Id,
    pub from: u64,
    /// Exclusive. Both boundaries count frames of the original.
    pub end: u64,
    pub backwards: bool,
    pub gain: model::ClipGain,
    pub speed: model::Speed,
}

impl Sample {
    #[must_use]
    pub fn whole(file: &Sound) -> Self {
        Self {
            sound: file.id,
            from: 0,
            end: file.frames,
            backwards: false,
            gain: model::ClipGain::default(),
            speed: model::Speed::NORMAL,
        }
    }

    /// Start with exactly what an existing instrument plays.
    ///
    /// # Errors
    /// The source or selection is unavailable.
    pub fn of(file: &Sound, r: &Reading) -> Result<Self, &'static str> {
        let range = r.selection(file)?;
        Ok(Self {
            sound: file.id,
            from: range.start as u64,
            end: range.end as u64,
            backwards: r.backwards,
            gain: r.gain,
            speed: r.speed,
        })
    }

    /// Check a selection against its original before applying or auditioning it.
    ///
    /// # Errors
    /// Missing file, invalid interval or more than one sample's memory.
    pub fn reading(self, file: &Sound) -> Result<Reading, &'static str> {
        let reading = Reading {
            to: (self.end != file.frames).then(|| Exact::whole(self.end)),
            backwards: self.backwards,
            gain: self.gain,
            speed: self.speed,
            ..Reading::new(self.sound, self.from)
        };
        reading.selection(file)?;
        Ok(reading)
    }
}
