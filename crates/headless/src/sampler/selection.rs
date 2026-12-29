//! Prepare each distinct source only once. No processor keeps a file,
//! only an immutable keyboard. A result from a different open file,
//! or from an older selection of the same file, can never fill in.

use std::{collections::HashMap, ops::Range, sync::Arc};

use project::{Device, Id, Project, Reading};
use sound::{
    Sound,
    varispeed::{Keyboard, Refused},
};

use super::Sampler;
use crate::{FindSound, Likeness};

/// These are all the things that can change the samples in memory.
/// A pitch, speed or gain edit can use the very same memory.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Selection {
    source: u64,
    range: Range<usize>,
    backwards: bool,
}

/// A request owns its original until the worker has the whole selection.
#[derive(Clone, Debug)]
pub struct Request {
    selection: Selection,
    source: Sound,
}

impl Request {
    /// The exact same preparation for a draft as for an instrument.
    ///
    /// # Errors
    /// The selection does not belong to this file, does not fit,
    /// or the original frames are unavailable.
    pub fn for_sample(
        view: &Sound,
        file: &project::Sound,
        sample: project::Sample,
    ) -> Result<Self, &'static str> {
        let range = sample.reading(file)?.selection(file)?;
        Self::new(view, file, range, sample.backwards).ok_or("Choose the original sound again")
    }

    fn new(
        view: &Sound,
        file: &project::Sound,
        range: Range<usize>,
        backwards: bool,
    ) -> Option<Self> {
        let source = view.original(file.rate)?;
        if source.length() as u64 != file.frames {
            return None;
        }
        let selection = Selection {
            source: source.id(),
            range,
            backwards,
        };
        Some(Self {
            selection,
            source: source.clone(),
        })
    }

    #[must_use]
    pub const fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Off the audio thread. May read any part of the file.
    ///
    /// # Errors
    /// The sample is damaged, incomplete or too large.
    pub fn prepare(&self) -> Result<Prepared, Refused> {
        let Selection {
            ref range,
            backwards,
            ..
        } = self.selection;
        let keys = Keyboard::prepare(&self.source, range.clone(), backwards)?;
        Ok(Prepared {
            selection: self.selection.clone(),
            keys: Arc::new(keys),
        })
    }
}

/// The result remembers which request it can satisfy.
#[derive(Clone, Debug)]
pub struct Prepared {
    selection: Selection,
    keys: Arc<Keyboard>,
}

impl Prepared {
    #[must_use]
    pub const fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Audition the same immutable samples that a key would play.
    #[must_use]
    pub fn keyboard(&self) -> &Keyboard {
        &self.keys
    }
}

/// Look up a previously prepared sample. No waiting on a file.
pub type Ready<'a> = dyn Fn(&Request) -> Option<Prepared> + 'a;

fn walk(
    project: &Project,
    find: &FindSound<'_>,
    mut use_on: impl FnMut(Id, Request),
) -> Result<(), &'static str> {
    project.check_samples()?;
    let mut index = None;
    for device in project.strips().flat_map(|track| &track.devices) {
        let Some(r) = device.reading.as_deref() else {
            continue;
        };
        let file = index.get_or_insert_with(|| project.sound_index());
        let meta = file(r.sound).ok_or("a sampler has no sound")?;
        let range = r.selection(meta)?;
        let Some(sound) = find(r.sound.get()) else {
            continue;
        };
        if let Some(request) = Request::new(&sound, meta, range, r.backwards) {
            use_on(device.id, request);
        }
    }
    Ok(())
}

/// Every distinct sample that can be prepared from the current library.
/// The caller can finish these in any order.
///
/// # Errors
/// One of the selections or the total time in memory is out of bounds.
pub fn requests(
    project: &Project,
    find: &FindSound<'_>,
) -> Result<HashMap<Selection, Request>, &'static str> {
    let mut requests = HashMap::new();
    walk(project, find, |_, request| {
        requests.entry(request.selection.clone()).or_insert(request);
    })?;
    Ok(requests)
}

pub(crate) struct Bank(HashMap<Id, Prepared>);

impl Bank {
    pub(crate) fn new(
        project: &Project,
        sounds: &FindSound<'_>,
        ready: &Ready<'_>,
    ) -> Result<Self, &'static str> {
        let mut keys = HashMap::new();
        let mut seen = HashMap::new();
        walk(project, sounds, |id, request| {
            let available = seen.entry(request.selection.clone()).or_insert_with(|| {
                ready(&request).filter(|answer| answer.selection == request.selection)
            });
            if let Some(sample) = available {
                keys.insert(id, sample.clone());
            }
        })?;
        Ok(Self(keys))
    }

    pub(crate) fn player(&self, device: &Device, rate: u32) -> Option<(Sampler, Likeness)> {
        let reading = device.reading.as_deref()?;
        let prepared = self.0.get(&device.id)?;
        let keys = &prepared.keys;
        let speed = reading.speed.ratio();
        // The rate bounds cover every pitch a strike can have.
        keys.strike(rate, speed, 0.)?;
        let level = project::sound_level(reading.gain);
        let sample = Sampler::new(Arc::clone(keys), rate, speed, level);
        let Reading { sound, gain, .. } = reading;
        let made_from = format!(
            "sampler {} {rate} {sound:?} {:?} {speed:?} {gain:?}",
            device.sound, prepared.selection
        );
        Some((
            sample,
            Likeness {
                id: device.id.get(),
                made_from,
            },
        ))
    }
}
