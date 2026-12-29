//! Sounds from files: adding them, and having those that the song plays.

use std::{
    collections::{BTreeSet, HashSet},
    path::PathBuf,
};

use model::Speed;
use project::{Clip, Cut, Edit, Id, Onto, Project};
use timing::{OutOfRange, Quarters};

use super::Studio;
use crate::{
    library::{Added, Reading},
    problems::About,
};

/// Where a sound goes once it has been read. The song can have changed by then, so parts
/// of it are known by their ids.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Target {
    Slot { track: Id, scene: Id },
    At { track: Id, at: Quarters },
    New { at: Quarters },
    Clip(Id),
}

impl Target {
    pub(super) fn of(project: &Project, onto: Onto) -> Option<Self> {
        let track = |track: usize| project.tracks.get(track).map(|track| track.id);
        Some(match onto {
            Onto::Slot { track: on, row } => Self::Slot {
                track: track(on)?,
                scene: project.scenes.get(row)?.id,
            },
            Onto::At { track: on, at } => Self::At {
                track: track(on)?,
                at,
            },
            Onto::New { at } => Self::New { at },
            Onto::Clip(clip) => Self::Clip(project.clips.get(clip)?.id),
        })
    }

    /// `None` if it is gone.
    fn onto(self, project: &Project) -> Option<Onto> {
        let track = |id| project.tracks.iter().position(|track| track.id == id);
        Some(match self {
            Self::Slot { track: on, scene } => Onto::Slot {
                track: track(on)?,
                row: project.scenes.iter().position(|row| row.id == scene)?,
            },
            Self::At { track: on, at } => Onto::At {
                track: track(on)?,
                at,
            },
            Self::New { at } => Onto::New { at },
            Self::Clip(id) => Onto::Clip(project.clips.iter().position(|clip| clip.id == id)?),
        })
    }
}

impl Studio {
    /// How it is going with a piece of sound in a clip.
    #[must_use]
    pub fn reading(&self, cut: &Cut) -> Option<&Reading> {
        self.reading_side(&cut.reading)
    }

    /// The version this side of a cut needs, including a shared clock.
    #[must_use]
    pub fn reading_side(&self, reading: &project::Reading) -> Option<&Reading> {
        self.reading_for(
            reading.sound,
            reading.map.is_some() || reading.speed != Speed::NORMAL,
        )
    }

    /// The prepared playback view, with the original attached when requested.
    #[must_use]
    pub fn reading_for(&self, id: Id, original: bool) -> Option<&Reading> {
        self.library
            .reading_for(self.project().sound(id)?, original)
    }

    /// Musical time at the current playback rate, for recording views.
    #[must_use]
    pub fn tempo_map(&self) -> Option<&timing::TempoMap> {
        self.pulse.as_ref().map(|pulse| &pulse.tempo)
    }

    /// A preview or one side of a crossfade can need a different reading
    /// of the same file. An ordinary cut can play without the original.
    #[must_use]
    pub fn reading_at_speed(&self, id: Id, speed: Speed) -> Option<&Reading> {
        self.reading_for(id, speed != Speed::NORMAL)
    }

    /// How it is going with one file, including the outgoing side of a crossfade.
    #[must_use]
    pub fn reading_id(&self, id: Id) -> Option<&Reading> {
        self.library.reading(self.project(), id)
    }

    /// Show inactive passes near the current choice. Calling this with
    /// an empty slice leaves the editor. It never changes the song.
    pub fn show_passes(&mut self, files: &[Id]) {
        self.library.show_passes(
            self.history.now(),
            self.path.as_deref(),
            self.venue.sample_rate(),
            files,
        );
    }

    /// Request a file's original PCM for a speed preview. A pending
    /// request returns None. Poll again after the library changes.
    ///
    /// # Errors
    /// The file is unknown, cannot be verified or does not fit.
    pub fn prepare_original(&mut self, id: Id) -> Result<Option<sound::Sound>, String> {
        let file = self
            .history
            .now()
            .sound(id)
            .ok_or("The song has no such sound")?;
        self.library
            .preview(file, self.path.as_deref(), self.venue.sample_rate())
            .map_err(|why| format!("{} ({why})", file.name))
    }

    /// Prepare every original for one draft. Return true when they
    /// are all ready. The selection can span the whole library.
    ///
    /// # Errors
    /// A file is unknown, cannot be verified or does not fit.
    pub fn prepare_originals(&mut self, ids: &BTreeSet<Id>) -> Result<bool, String> {
        let Some(&first) = ids.first() else {
            return Ok(true);
        };
        if ids.len() == 1 {
            return self.prepare_original(first).map(|ready| ready.is_some());
        }
        let find = self.history.now().sound_index();
        let rate = self.venue.sample_rate();
        let mut ready = true;
        for &id in ids {
            let file = find(id).ok_or("The song has no such sound")?;
            let prepared = self
                .library
                .preview(file, self.path.as_deref(), rate)
                .map_err(|why| format!("{} ({why})", file.name))?;
            ready &= prepared.is_some();
        }
        Ok(ready)
    }

    /// Guard only new speed choices. Undo and capture must still work
    /// when a file has gone missing.
    pub(super) fn prepare_speeds(&mut self, next: &Project) -> Result<(), String> {
        // A window edit preserves cut order. Two cuts of the same
        // recording can change speeds independently, including when
        // an earlier cut is already missing its original.
        let before = self.project().clips.iter().flat_map(|clip| &clip.sounds);
        let after = next.clips.iter().flat_map(|clip| &clip.sounds);
        let mut changed = BTreeSet::new();
        for (old, cut) in before.zip(after) {
            for (earlier, reading) in old.readings().zip(cut.readings()) {
                if (reading.speed != Speed::NORMAL && reading.speed != earlier.speed)
                    || (reading.map.is_some() && earlier.map.is_none())
                {
                    changed.insert(reading.sound);
                }
            }
        }
        if !self.prepare_originals(&changed)? {
            return Err("The original sound is loading. Try the speed change again.".to_owned());
        }
        Ok(())
    }

    /// The pieces of sound in a clip as they are played, and how it is going with each.
    #[must_use]
    pub fn sounds_in(&self, clip: &Clip) -> Vec<(model::Cut, Option<&Reading>)> {
        let (project, rate) = (self.project(), self.venue.sample_rate());
        let cuts = clip.sounds.iter();
        let prepare = project.prepare_cuts(rate);
        cuts.filter_map(|cut| Some((prepare(cut)?.0, self.reading(cut))))
            .collect()
    }

    /// How many frames it takes from one beat of the song to another.
    ///
    /// # Errors
    /// It does not fit.
    pub fn frames_between(&self, from: Quarters, to: Quarters) -> Result<i64, OutOfRange> {
        let tempo = &self.pulse.as_ref().ok_or(OutOfRange)?.tempo;
        let (from, to) = (tempo.frame_at(from)?, tempo.frame_at(to)?);
        to.get().checked_sub(from.get()).ok_or(OutOfRange)
    }

    /// How many sound files are being read. A song that is still being saved counts too,
    /// because it is waiting for some.
    #[must_use]
    pub fn reads(&self) -> usize {
        self.library.on_their_way() + usize::from(self.saving.is_some())
    }

    pub(super) fn add_sound(&mut self, path: PathBuf, onto: Onto) {
        if let Some(target) = Target::of(self.project(), onto) {
            self.library.read(path, target);
        }
    }

    /// Have the sounds that the song plays now, at the rate that it is played at.
    pub(super) fn want_sounds(&mut self) {
        let rate = self.venue.sample_rate();
        let project = self.history.now();
        self.library.want(project, self.path.as_deref(), rate);
    }

    /// Hear what has become of the files that are being read.
    pub(super) fn hear_library(&mut self) {
        let news = self.library.news();
        if news.previewed {
            self.news += 1;
        }
        for (path, target, read) in news.added {
            self.news += 1;
            self.put_in(&path, target, read);
        }
        if news.lacks_more || news.is_complete {
            self.check_takes();
        }
        let is_said = self.problems.of(About::Sounds, "").is_some();
        if news.lacks_more || (is_said && !self.library.is_reading()) {
            self.tell_missing();
        }
        let are_shown = self.problems.of(About::Playing, "disk").is_some();
        if let Some(late) = self.library.new_gaps(are_shown) {
            self.tell_gaps(late);
        }
        if news.is_complete {
            self.news += 1;
            self.refit();
        }
    }

    /// Name the sounds that had to be silent in places. Each file is named once, after the
    /// first sound that plays it.
    fn tell_gaps(&mut self, mut late: BTreeSet<String>) {
        let sounds = self.project().heard_sounds();
        let sounds = sounds.filter(|sound| late.remove(&sound.hash));
        let names: Vec<_> = sounds.map(|sound| sound.name.clone()).collect();
        if !names.is_empty() {
            let what = "The disk was too slow, so there were gaps in";
            let words = super::files::some_of(what, &names);
            self.problems.say_of(About::Playing, "disk", words);
            self.news += 1;
        }
    }

    /// Name the sounds of the song that can't be played, if there still are any.
    fn tell_missing(&mut self) {
        // Each file is named once, after the first sound that plays it.
        let mut named = HashSet::new();
        let known = |sound: &project::Sound| {
            let Reading::Missing(why) = self.library.reading_file(sound)? else {
                return None;
            };
            let is_first = named.insert(sound.hash.clone());
            is_first.then(|| format!("{}: {why}", sound.name))
        };
        let missing: Vec<_> = self.project().heard_sounds().filter_map(known).collect();
        let words = super::files::some_of("Sounds are missing", &missing);
        if missing.is_empty() {
            self.problems.forget_of(About::Sounds, "");
        } else if self.problems.of(About::Sounds, "") == Some(&words) {
            return;
        } else {
            self.problems.say(About::Sounds, words);
        }
        self.news += 1;
    }

    fn put_in(&mut self, path: &std::path::Path, target: Target, read: Added) {
        let which = path.display().to_string();
        self.problems.forget_of(About::Adding, &which);
        match (read, target.onto(self.project())) {
            (Ok((sound, _)), Some(onto)) => {
                let track = self.project().tracks.len();
                let sound = Box::new(sound);
                self.apply(&Edit::AddSound { sound, onto });
                if matches!(onto, Onto::New { .. })
                    && let Some(added) = self.project().tracks.get(track)
                    && let Some(first) = added.placements.first()
                    && let Some(step) = self.undo_step()
                {
                    self.finder.added = Some((step, first.id));
                }
            }
            // Whatever it was for is gone, and nobody misses it.
            (Ok(_), None) => {}
            (Err(why), _) => {
                let words = super::files::about(path, &why);
                self.problems.say_of(About::Adding, &which, words);
            }
        }
    }
}
