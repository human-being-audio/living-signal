//! A sampler selection can be loaded, played and abandoned without
//! changing a song. Apply alone needs a second check of a chosen file.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};

use headless::{
    Frame,
    sampler::{Prepared, Request},
};
use project::{Edit, Id, Sample};
use sound::Sound;

use super::{Finder, Pick, SoundChoice, Studio, Task, read};
use crate::library::{self, Incoming};

const CHANGED: &str = "The song changed. Choose the sample again";
const KEYS: &str = "This selection could not be prepared for the keys";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampling {
    /// A choice in Find sounds. None starts a new instrument track.
    Choose {
        file: SoundChoice,
        on: Option<Id>,
    },
    /// Existing audio in the song, including a sampler's current selection.
    Song {
        selection: Sample,
        on: Option<Id>,
    },
    Audition {
        draft: Id,
        selection: Sample,
    },
    Apply {
        draft: Id,
        selection: Sample,
    },
    Cancel,
}

#[derive(Clone, Debug)]
struct Target {
    on: Option<Id>,
    before: Option<Box<project::Reading>>,
}

impl Target {
    fn for_song(song: &project::Project, on: Option<Id>) -> Result<Self, &'static str> {
        let before = if let Some(id) = on {
            let device = song
                .device(id)
                .filter(|d| d.accepts_sample())
                .ok_or(CHANGED)?;
            device.reading.clone()
        } else {
            None
        };
        Ok(Self { on, before })
    }

    fn check(&self, song: &project::Project) -> Result<(), &'static str> {
        let now = Self::for_song(song, self.on)?;
        if now.before != self.before {
            return Err(CHANGED);
        }
        Ok(())
    }
}

/// The waveform and both boundaries count original frames, in file order.
#[derive(Debug)]
pub struct SampleDraft {
    pub id: Id,
    pub file: project::Sound,
    pub original: Sound,
    pub selection: Sample,
    target: Target,
    pick: Option<(Pick, project::Checked)>,
}

impl SampleDraft {
    /// None for a new instrument track.
    #[must_use]
    pub const fn on(&self) -> Option<Id> {
        self.target.on
    }

    fn current(
        &self,
        song: &project::Project,
        draft: Id,
        selection: Sample,
    ) -> Result<(), &'static str> {
        if self.id != draft || self.pick.is_none() && song.sound(self.file.id) != Some(&self.file) {
            return Err(CHANGED);
        }
        self.target.check(song)?;
        selection.reading(&self.file)?;
        Ok(())
    }
}

enum Opening {
    Chosen(SoundChoice, Task<SampleDraft>),
    Song(Target, Sample),
}

struct Applying {
    edits: u64,
    rate: u32,
    selection: Sample,
    answer: Task<(Option<Incoming>, Prepared)>,
}

#[derive(Default)]
pub(super) struct Editor {
    opening: Option<Opening>,
    draft: Option<SampleDraft>,
    making: Option<Task<Box<[Frame]>>>,
    length: Option<usize>,
    applying: Option<Applying>,
    done: Option<(u64, Id)>,
    problem: Option<String>,
}

impl Editor {
    pub(super) fn busy(&self) -> bool {
        self.opening.is_some() || self.making.is_some() || self.applying.is_some()
    }

    pub(super) fn listening(&self) -> bool {
        self.length.is_some() || self.making.is_some()
    }

    pub(super) fn stop(&mut self) {
        self.making = None;
        self.length = None;
    }
}

impl Finder {
    pub(in crate::studio) fn leave_sample(&mut self) {
        self.stop();
        self.editor = Editor::default();
    }
}

impl Studio {
    pub(in crate::studio) fn sampling(&mut self, how: Sampling) {
        self.finder.editor.problem = None;
        let result = match how {
            Sampling::Choose { file, on } => self.sample_chosen(file, on),
            Sampling::Song { selection, on } => self.sample_song(selection, on),
            Sampling::Audition { draft, selection } => self.hear_keys(draft, selection),
            Sampling::Apply { draft, selection } => self.apply_sample(draft, selection),
            Sampling::Cancel => {
                self.finder.leave_sample();
                return;
            }
        };
        if let Err(why) = result {
            self.finder.editor.problem = Some(why);
        }
    }

    fn sample_chosen(&mut self, file: SoundChoice, on: Option<Id>) -> Result<(), String> {
        self.finder.leave_sample();
        let target = Target::for_song(self.project(), on)?;
        self.finder.recent = None;
        let pick = self
            .finder
            .pick(file)
            .ok_or("Choose a sound in this folder")?;
        let rate = self.sample_rate();
        let pages = self
            .finder
            .pages
            .get_or_insert_with(|| sound::Pages::new(8 << 20))
            .clone();
        let task = Task::start(&mut self.finder.reading, "Read sample", move |stop| {
            let checked = project::Checked::default();
            let (file, original) =
                library::sample_file(&pick, rate, pages, checked.clone(), Arc::clone(stop))?;
            let selection = Sample::whole(&file);
            Ok(SampleDraft {
                id: Id::new(),
                file,
                original,
                selection,
                target,
                pick: Some((pick, checked)),
            })
        })?;
        self.finder.editor.opening = Some(Opening::Chosen(file, task));
        Ok(())
    }

    fn sample_song(&mut self, selection: Sample, on: Option<Id>) -> Result<(), String> {
        self.finder.leave_sample();
        let target = Target::for_song(self.project(), on)?;
        self.finder.recent = None;
        self.finder.editor.opening = Some(Opening::Song(target, selection));
        self.load_sample()
    }

    fn load_sample(&mut self) -> Result<(), String> {
        let Some(opening) = self.finder.editor.opening.take() else {
            return Ok(());
        };
        let draft = match opening {
            Opening::Chosen(choice, mut task) => {
                let Some(result) = task.ready() else {
                    self.finder.editor.opening = Some(Opening::Chosen(choice, task));
                    return Ok(());
                };
                let draft = result?;
                let list = self.finder.catalog.as_mut().ok_or(CHANGED)?;
                list.get(choice).ok_or(CHANGED)?;
                list.heard(choice, draft.file.hash.clone());
                draft
            }
            Opening::Song(target, selection) => {
                let Some(original) = self.prepare_original(selection.sound)? else {
                    self.finder.editor.opening = Some(Opening::Song(target, selection));
                    return Ok(());
                };
                let file = self
                    .project()
                    .sound(selection.sound)
                    .ok_or(CHANGED)?
                    .clone();
                SampleDraft {
                    id: Id::new(),
                    file,
                    original,
                    selection,
                    target,
                    pick: None,
                }
            }
        };
        draft.target.check(self.project())?;
        self.finder.editor.draft = Some(draft);
        Ok(())
    }

    fn hear_keys(&mut self, draft: Id, selection: Sample) -> Result<(), String> {
        self.finder.stop();
        if self.applying_sample() {
            return Err("Wait for Apply or cancel it".into());
        }
        let current = self.sample_draft().ok_or(CHANGED)?;
        current.current(self.project(), draft, selection)?;
        let external = current
            .pick
            .clone()
            .map(|(pick, checked)| (pick, checked, current.file.hash.clone()));
        let request = Request::for_sample(&current.original, &current.file, selection)?;
        if !self.open_up(true) {
            return Err("Audio output could not change rate".into());
        }
        if let Some(line) = &mut self.on {
            line.is_wanted = true;
        }
        let rate = self.sample_rate();
        self.finder.problem = None;
        let task = Task::start(&mut self.finder.reading, "Audition sample", move |stop| {
            if let Some((pick, checked, hash)) = external {
                pick.check()?;
                if checked.known(&pick.path).as_ref() != Some(&hash) {
                    return Err("The file changed. Choose the sound again".into());
                }
            }
            preview(&request, selection, rate, stop)
        })?;
        self.finder.editor.making = Some(task);
        Ok(())
    }

    fn apply_sample(&mut self, draft: Id, selection: Sample) -> Result<(), String> {
        self.finder.stop();
        if self.applying_sample() {
            return Ok(());
        }
        let current = self.sample_draft().ok_or(CHANGED)?;
        current.current(self.project(), draft, selection)?;
        let import = current
            .pick
            .as_ref()
            .map(|(pick, _)| self.library.sample_import(&current.file, pick.clone()));
        let file = current.file.clone();
        // A change of output can have replaced the song's playback
        // view since the draft was first drawn.
        let original = if import.is_some() {
            current.original.clone()
        } else {
            self.prepare_original(file.id)?
                .ok_or("The original sound is loading. Try Apply again")?
        };
        let rate = self.sample_rate();
        let answer = Task::start(&mut self.finder.reading, "Set sample", move |stop| {
            let incoming = import.map(|source| source.check(&file, rate)).transpose()?;
            if stop.load(Relaxed) {
                return Err("Apply cancelled".into());
            }
            let view = incoming.as_ref().map_or(&original, Incoming::view);
            let request = Request::for_sample(view, &file, selection)?;
            let prepared = request.prepare().map_err(|_| KEYS)?;
            Ok((incoming, prepared))
        })?;
        self.finder.editor.applying = Some(Applying {
            edits: self.edits,
            rate,
            selection,
            answer,
        });
        Ok(())
    }

    fn finish_sample(
        &mut self,
        selection: Sample,
        incoming: Option<Incoming>,
        prepared: Prepared,
    ) -> Result<(), String> {
        let draft = self.sample_draft().ok_or(CHANGED)?;
        draft.current(self.project(), draft.id, selection)?;
        if incoming.is_none() {
            let Some(crate::Reading::Ready(view)) = self.library.reading_for(&draft.file, true)
            else {
                return Err(CHANGED.into());
            };
            let active = Request::for_sample(view, &draft.file, selection)?;
            if active.selection() != prepared.selection() {
                return Err("The sound changed. Try Apply again".into());
            }
        }
        let on = draft.on();
        let import = incoming.as_ref().map(|_| Box::new(draft.file.clone()));
        let edit = Edit::Sample {
            on,
            selection,
            import,
        };
        let mut future = self.project().clone();
        future.try_apply(&edit)?;
        if future == *self.project() {
            // An explicit choice can repair the file of an existing
            // instrument without changing a single frame or note.
            if let Some(new) = incoming {
                self.library.stage_sample(new)?;
                self.library.stage_keys(prepared);
                self.refit();
            }
        } else {
            let file = incoming
                .map(|new| self.library.stage_sample(new))
                .transpose()?;
            let keys = self.library.stage_keys(prepared);
            let before = self.edits;
            self.apply(&edit);
            if self.edits == before {
                self.library.unstage_keys(keys);
                if let Some(file) = file {
                    self.library.unstage(file);
                }
                return Err(self
                    .problem()
                    .unwrap_or("The sample could not be set")
                    .into());
            }
        }
        let id = on
            .or_else(|| self.project().tracks.last()?.devices.first().map(|d| d.id))
            .ok_or(CHANGED)?;
        self.finder.leave_sample();
        self.finder.editor.done = Some((self.edits, id));
        Ok(())
    }

    pub(in crate::studio) fn hear_sample(&mut self) {
        if let Err(why) = self.poll_sample() {
            self.finder.editor.problem = Some(why);
            self.news += 1;
        }
    }

    fn poll_sample(&mut self) -> Result<(), String> {
        if self.finder.editor.opening.is_some() {
            self.load_sample()?;
            if self.finder.editor.opening.is_none() {
                self.news += 1;
            }
        }
        if let Some(result) = self.finder.editor.making.as_mut().and_then(Task::ready) {
            self.finder.editor.making = None;
            self.news += 1;
            let frames = result?;
            let length = frames.len();
            self.finder
                .output
                .as_mut()
                .ok_or("The output closed")?
                .begin(frames);
            self.finder.editor.length = Some(length);
        }
        if let Some(mut applying) = self.finder.editor.applying.take() {
            if applying.edits != self.edits || applying.rate != self.sample_rate() {
                return Err("The song changed. Try Apply again".into());
            }
            if let Some(result) = applying.answer.ready() {
                self.news += 1;
                let (incoming, keys) = result?;
                self.finish_sample(applying.selection, incoming, keys)?;
            } else {
                self.finder.editor.applying = Some(applying);
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn sample_draft(&self) -> Option<&SampleDraft> {
        self.finder.editor.draft.as_ref()
    }

    #[must_use]
    pub fn sample_problem(&self) -> Option<&str> {
        let editor = &self.finder.editor;
        editor.problem.as_deref().or_else(|| {
            editor
                .length
                .is_some()
                .then(|| self.audition_problem())
                .flatten()
        })
    }

    #[must_use]
    pub fn loading_sample(&self) -> bool {
        self.finder.editor.opening.is_some()
    }

    #[must_use]
    pub fn applying_sample(&self) -> bool {
        self.finder.editor.applying.is_some()
    }

    #[must_use]
    pub fn auditioning_sample(&self) -> bool {
        self.finder.editor.making.is_some() || self.sample_progress().is_some()
    }

    /// Number of frames heard and length of the prepared audition.
    #[must_use]
    pub fn sample_progress(&self) -> Option<(usize, usize)> {
        let length = self.finder.editor.length?;
        Some((self.finder.output.as_ref()?.through()?, length))
    }

    /// Which instrument just received the selection, once only.
    pub fn take_sampled(&mut self) -> Option<Id> {
        let (step, id) = self.finder.editor.done.take()?;
        (step == self.edits).then_some(id)
    }
}

/// A full-strength strike at the root. No instrument state or
/// graph is needed. The audition output owns the finished excerpt.
fn preview(
    request: &Request,
    selection: Sample,
    rate: u32,
    stop: &AtomicBool,
) -> Result<Box<[Frame]>, String> {
    let prepared = request.prepare().map_err(|_| KEYS)?;
    let keys = prepared.keyboard();
    let voice = keys.strike(rate, selection.speed.ratio(), 0.).ok_or(KEYS)?;
    let limit = read::LIMIT.min((rate as usize).saturating_mul(10));
    let length = limit.min(usize::try_from(voice.frames()).unwrap_or(usize::MAX));
    let mut frames = vec![[0.; 2]; length].into_boxed_slice();
    let gain = project::sound_level(selection.gain);
    for (age, frame) in frames.iter_mut().enumerate() {
        if age % 1024 == 0 && stop.load(Relaxed) {
            return Err("Audition stopped".into());
        }
        let samples = keys.frame(voice, age as u64).ok_or(KEYS)?;
        *frame = samples.map(|v| v * gain);
    }
    read::level(&mut frames, false, (length as u64) < voice.frames())?;
    Ok(frames)
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests;
