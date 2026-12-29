//! A verified playback view and, on demand, the source before conversion.
//! A missing original leaves the ordinary view available to other edits.

use std::{
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, atomic::AtomicBool},
};

use project::{Checked, Id, SoundFile};
use sound::{About, Originals, Pages, Recording, Sound, SoundError};

use super::Reading;

pub(super) type Shape = (u32, u64, u16);

pub(super) fn shape(file: &project::Sound) -> Shape {
    (file.rate, file.frames, file.channels)
}

const LEVEL: &str = "the sound is too loud to change its speed";
const FULL: &str = "there is no room to keep the original sound at this speed";
const WRONG: &str = "the sample rate, length or number of channels differs from the song";
static LEVELS: LazyLock<Reading> = LazyLock::new(|| Reading::Missing(LEVEL.to_owned()));
static MISMATCH: LazyLock<Reading> = LazyLock::new(|| Reading::Missing(WRONG.to_owned()));

/// Only the library owns a strong reference. Changing rate, replacing
/// the library or superseding the request invalidates even an A–B–A reply.
pub(super) struct Ticket {
    pub(super) hash: String,
    pub(super) id: Id,
    pub(super) wanted: Option<Shape>,
}

pub(super) struct File {
    pub(super) playback: Reading,
    actual: Option<Shape>,
    // An attached view, or the reason only ordinary playback is available.
    extra: Option<Reading>,
    pub(super) full: bool,
    pub(super) pending: Option<Arc<Ticket>>,
    // A verified drop can supply a path that this reader did not try.
    dropped_since_request: bool,
    /// How many frames weren't there in time when somebody looked.
    missed: u64,
    /// There were some while the song played the last time.
    pub(super) has_gaps: bool,
}

impl Default for File {
    fn default() -> Self {
        Self {
            playback: Reading::Begun,
            actual: None,
            extra: None,
            full: false,
            pending: None,
            dropped_since_request: false,
            missed: 0,
            has_gaps: false,
        }
    }
}

/// What a file turned out to be.
pub(super) enum Found {
    /// All of it, because it is short.
    Short(Vec<u8>),
    /// It stays on disk.
    Long(SoundFile, About),
    /// It can't be played.
    Neither(SoundError),
}

/// Where long sounds are read from, and where to.
#[derive(Clone)]
pub(super) struct Disk {
    pub(super) checked: Checked,
    pub(super) pages: Pages,
}

impl Disk {
    /// Open a file that is to be played at this rate, and say which one it is.
    pub(super) fn open(&self, path: &Path, rate: u32) -> io::Result<(Found, String)> {
        self.open_for(path, rate, None)
    }

    pub(super) fn open_for(
        &self,
        path: &Path,
        rate: u32,
        stop: Option<Arc<AtomicBool>>,
    ) -> io::Result<(Found, String)> {
        let mut file = SoundFile::open(path)?;
        if let Some(stop) = stop {
            file.cancel_when(stop);
        }
        let length = file.length();
        let about = About::of(&mut file, length);
        if about.is_ok_and(|about| about.is_short(rate)) && length <= Checked::WHOLE {
            // What is checked is what is played.
            let (bytes, hash) = self.checked.read(path)?;
            return Ok((Found::Short(bytes), hash));
        }
        let hash = self.checked.hash(path, &mut file)?;
        let found = about.map_or_else(Found::Neither, |about| Found::Long(file, about));
        Ok((found, hash))
    }

    /// Look through all of a long one once.
    pub(super) fn long(
        &self,
        (file, about): (SoundFile, About),
        rate: u32,
    ) -> Result<(Sound, Shape), SoundError> {
        self.pages.start();
        let length = file.length();
        let sound = Sound::long(Box::new(file), length, rate, &self.pages)?;
        Ok((sound, (about.rate, about.frames, about.channels)))
    }
}

impl File {
    pub(super) fn ready(view: Sound, actual: Shape) -> Self {
        Self {
            playback: Reading::Ready(view),
            actual: Some(actual),
            ..Self::default()
        }
    }

    /// Keep a verified playback and any original that is on its way. A
    /// failure from the older list of paths must not hide this new one.
    pub(super) fn dropped(&mut self, sound: &Sound, actual: Shape) {
        if !matches!(self.playback, Reading::Ready(_)) {
            self.playback = Reading::Ready(sound.clone());
            self.actual = Some(actual);
        }
        self.retry();
        self.dropped_since_request = self.pending.is_some();
    }

    pub(super) fn reading(&self, wanted: Option<Shape>) -> &Reading {
        let visible = match &self.extra {
            Some(extra @ Reading::Ready(_)) => extra,
            _ => &self.playback,
        };
        let (Some(wanted), Reading::Ready(view)) = (wanted, visible) else {
            return visible;
        };
        if self.actual != Some(wanted) {
            return &MISMATCH;
        }
        match view.original(wanted.0) {
            Some(original) if original.can_resample() => visible,
            Some(_) => &LEVELS,
            None => self.extra.as_ref().unwrap_or(&Reading::Begun),
        }
    }

    /// An unavailable original silences only the cuts that require it.
    pub(super) fn playback_only(&self) -> Option<Sound> {
        match &self.playback {
            Reading::Ready(view) => Some(view.playback_only()),
            _ => None,
        }
    }

    /// Drop just the library's extra handle. Existing readers still own
    /// the original, and the playback allocation and id do not change.
    pub(super) fn release_preview(&mut self) {
        if matches!(self.extra, Some(Reading::Ready(_))) {
            self.extra = None;
        }
    }

    /// Whether its file stays open.
    pub(super) fn is_long(&self) -> bool {
        matches!(&self.playback, Reading::Ready(view) if view.whole().is_none())
    }

    /// Whether a long sound has stopped in the middle because its file can't be read any
    /// more. It is missing from then on.
    pub(super) fn has_failed(&mut self) -> bool {
        let Reading::Ready(view) = &self.playback else {
            return false;
        };
        let Some(why) = view.trouble() else {
            return false;
        };
        self.playback = Reading::Missing(why.to_string());
        self.extra = None;
        true
    }

    /// Whether a long sound has its first gaps now, because its disk was too slow.
    pub(super) fn has_first_gaps(&mut self) -> bool {
        let Reading::Ready(view) = &self.playback else {
            return false;
        };
        let missed = view.missed();
        let before = std::mem::replace(&mut self.missed, missed);
        before < missed && !std::mem::replace(&mut self.has_gaps, true)
    }

    pub(super) fn retry(&mut self) -> bool {
        self.full = false;
        if matches!(self.extra, Some(Reading::Missing(_))) {
            self.extra = None;
        }
        !matches!(self.playback, Reading::Missing(_))
    }

    pub(super) fn request(&mut self, file: &project::Sound, original: bool) -> bool {
        if self
            .pending
            .as_ref()
            .is_some_and(|ticket| ticket.wanted.is_some() || !original)
            || !matches!(self.reading(original.then(|| shape(file))), Reading::Begun)
        {
            return false;
        }
        self.dropped_since_request = false;
        self.pending = Some(Arc::new(Ticket {
            hash: file.hash.clone(),
            id: file.id,
            wanted: original.then(|| shape(file)),
        }));
        true
    }

    pub(super) fn failed(&mut self, why: String) {
        self.pending = None;
        if std::mem::take(&mut self.dropped_since_request) {
            return;
        }
        if matches!(self.playback, Reading::Ready(_)) {
            self.extra = Some(Reading::Missing(why));
        } else {
            self.playback = Reading::Missing(why);
        }
    }

    pub(super) fn snapshot(&self) -> Option<(Sound, Shape)> {
        match self.reading(None) {
            Reading::Ready(view) => Some((view.clone(), self.actual?)),
            _ => None,
        }
    }
}

/// An existing view is a useful buffer to keep. It is never authority to
/// prepare a missing original from a path without reading its digest.
pub(super) struct Source {
    pub(super) places: Vec<PathBuf>,
    pub(super) ready: Option<(Sound, Shape)>,
}

impl Source {
    pub(super) fn load(
        &self,
        hash: &str,
        rate: u32,
        wanted: Option<Shape>,
        disk: &Disk,
        originals: &Originals,
    ) -> Result<File, String> {
        let ready = self.ready.as_ref().filter(|(view, _)| view.rate() == rate);
        if let Some((view, actual)) = ready {
            let known = File::ready(view.clone(), *actual);
            if !matches!(known.reading(wanted), Reading::Begun) {
                return Ok(known);
            }
        }
        let mut why = "the file isn't there".to_owned();
        for place in &self.places {
            let bytes = match disk.open(place, rate) {
                Ok((_, is)) if is != hash => {
                    why = "the file has something else in it now".into();
                    continue;
                }
                Ok((Found::Neither(error), _)) => return Err(error.to_string()),
                Ok((Found::Long(file, about), _)) => {
                    // Its original is in the same file, so there is always one.
                    let long = disk.long((file, about), rate);
                    return long
                        .map(|(view, actual)| File::ready(view, actual))
                        .map_err(|error| error.to_string());
                }
                Ok((Found::Short(bytes), _)) => bytes,
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => {
                    why = e.to_string();
                    continue;
                }
            };
            let recording = Recording::read(&bytes).map_err(|e| e.to_string())?;
            drop(bytes);
            let actual = (
                recording.rate,
                recording.frames.len() as u64,
                recording.channels,
            );
            let keep = wanted == Some(actual) && recording.rate != rate;
            let (view, raw) = if let Some((view, _)) = ready {
                (view.clone(), keep.then_some(recording))
            } else if keep {
                recording.at_retaining(rate).map_err(|e| e.to_string())?
            } else {
                (recording.at(rate).map_err(|e| e.to_string())?, None)
            };
            let Some(raw) = raw else {
                return Ok(File::ready(view, actual));
            };
            let mut file = File::ready(view.clone(), actual);
            match originals.retain(hash, raw) {
                Some(original) if original.can_resample() => {
                    file.extra = Some(Reading::Ready(view.with_original(original)));
                }
                Some(_) => file.failed(LEVEL.to_owned()),
                None => {
                    file.failed(FULL.to_owned());
                    file.full = true;
                }
            }
            return Ok(file);
        }
        Err(why)
    }
}
