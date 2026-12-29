//! Audio in a rack is in listening-quality original frames,
//! bounded before decoding. No path from the file is an authority.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    ops::Range,
    path::Path,
    sync::Arc,
};

use sound::varispeed::Keyboard;

use crate::{Device, Exact, Gap, Id, Project, Reading, Sound};

/// A complete recording for one distinct interval in a rack.
#[derive(Clone, PartialEq)]
pub struct RackSound {
    about: Sound,
    wave: Arc<[u8]>,
}

impl fmt::Debug for RackSound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RackSound")
            .field("about", &self.about)
            .finish_non_exhaustive()
    }
}

impl RackSound {
    /// Local to this preset. Recall gives each sound a fresh id.
    #[must_use]
    pub const fn about(&self) -> &Sound {
        &self.about
    }

    /// A canonical stereo WAV ready to write into a new private file.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.wave
    }

    pub(crate) fn new(
        id: Id,
        name: &str,
        rate: u32,
        frames: &[sound::Frame],
        lost: Vec<Gap>,
    ) -> Result<Self, &'static str> {
        if name.is_empty()
            || name.chars().count() > 256
            || name.contains(['/', '\\'])
            || name.chars().any(char::is_control)
        {
            return Err("this sample needs a short name without a path");
        }
        let n = frames.len() as u64;
        if rate == 0
            || rate > u32::MAX / 8
            || n == 0
            || n > sound::SHORT
            || n > u64::from(rate) * u64::from(sound::LONGEST)
        {
            return Err("this sample has an unusable length or rate");
        }
        // The WAV reader repairs non-finite input with silence.
        // A rack must contain exactly the frames its digest describes.
        if !frames.iter().flatten().all(|x| x.is_finite()) {
            return Err("this sample contains an invalid number");
        }
        let wave = sound::write(rate, frames);
        let title = format!("{name}.wav");
        let mut about = Sound::new(Path::new(&title), sound::hash(&wave), (rate, n, 2));
        about.id = id;
        about.name = name.into();
        about.lost = lost;
        if !about.mend_gaps() {
            return Err("the marks of lost sound do not fit this sample");
        }
        Ok(Self {
            about,
            wave: wave.into(),
        })
    }

    /// Verify the canonical PCM and direction-specific filter headroom
    /// only after accounting for every selected frame in the rack.
    fn verify(&self, directions: &HashSet<(Id, bool)>) -> Result<(), &'static str> {
        let original =
            sound::Recording::read(&self.wave).map_err(|_| "this sample cannot be read")?;
        let len = original.frames.len();
        let file = sound::Sound::new(original.rate, original.frames);
        for backwards in [false, true] {
            if directions.contains(&(self.about.id, backwards)) {
                Keyboard::prepare(&file, 0..len, backwards)
                    .map_err(|_| "this sample cannot be played")?;
            }
        }
        Ok(())
    }

    fn selected(
        file: &Sound,
        range: Range<usize>,
        source: &sound::Sound,
    ) -> Result<Self, &'static str> {
        let source = source
            .original(file.rate)
            .filter(|original| original.length() as u64 == file.frames)
            .ok_or("this sample needs its original recording")?;
        let frames = Keyboard::original_frames(source, range.clone())
            .map_err(|_| "this sample could not be prepared")?;
        let name: String = file
            .name
            .chars()
            .filter(|c| !c.is_control())
            .take(256)
            .collect();
        let name = name.replace(['/', '\\'], "_");
        let name = if name.is_empty() { "Sample" } else { &name };
        let lost = marks(file, range.start as u64..range.end as u64);
        Self::new(Id::new(), name, file.rate, &frames, lost)
    }
}

fn marks(file: &Sound, part: Range<u64>) -> Vec<Gap> {
    file.lost
        .iter()
        .filter_map(|gap| {
            let from = gap.from.max(part.start);
            let end = gap
                .frames
                .map_or(file.frames, |n| gap.from.saturating_add(n))
                .min(part.end);
            (end > from).then(|| Gap::new(from - part.start, gap.frames.map(|_| end - from)))
        })
        .collect()
}

pub(super) fn check(song: &mut Project, samples: &[RackSound]) -> Result<(), &'static str> {
    song.sounds = samples.iter().map(|one| one.about.clone()).collect();
    song.check_samples()?;
    let mut uses = HashSet::new();
    let mut directions = HashSet::new();
    for r in song.samples() {
        if r.from != Exact::ZERO || r.to.is_some() {
            return Err("a saved sample must play its entire selection");
        }
        uses.insert(r.sound);
        directions.insert((r.sound, r.backwards));
    }
    if uses.len() != samples.len() {
        return Err("a rack can carry only the sounds it plays");
    }
    for sample in samples {
        sample.verify(&directions)?;
    }
    Ok(())
}

pub(super) fn pack(
    project: &Project,
    devices: &mut [Device],
    mut source: impl FnMut(&Sound) -> Result<sound::Sound, &'static str>,
) -> Result<Vec<RackSound>, &'static str> {
    project.check_samples()?;
    let file = project.sound_index();
    let mut audio = Vec::new();
    // Read each recording once. Drop it before opening the next,
    // even when a great many sounds each lend only one frame.
    let mut selected: Vec<_> = devices
        .iter_mut()
        .filter_map(|d| d.reading.as_deref_mut())
        .collect();
    selected.sort_by_key(|r| r.sound);
    for group in selected.chunk_by_mut(|a, b| a.sound == b.sound) {
        let file = file(group[0].sound).ok_or("a sample has no sound in this song")?;
        let original = source(file)?;
        let mut ids = HashMap::new();
        for reading in group {
            let range = reading.selection(file)?;
            let id = if let Some(&id) = ids.get(&range) {
                id
            } else {
                let entry = RackSound::selected(file, range.clone(), &original)?;
                let id = entry.about.id;
                ids.insert(range, id);
                audio.push(entry);
                id
            };
            reading.sound = id;
            reading.from = Exact::ZERO;
            reading.to = None;
        }
    }
    Ok(audio)
}

pub(super) fn install(devices: &mut [Device], samples: &[RackSound], project: &mut Project) {
    let mut ids = HashMap::new();
    for sample in samples {
        let mut file = sample.about.clone();
        let id = Id::new();
        ids.insert(file.id, id);
        file.id = id;
        project.sounds.push(file);
    }
    for d in devices {
        if let Some(Reading { sound, .. }) = d.reading.as_deref_mut() {
            *sound = ids[sound];
        }
    }
}
