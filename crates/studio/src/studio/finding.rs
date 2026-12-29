//! A folder and a single audition, neither of which belongs to the
//! song. Changing the request drops the only receiver for the old one.

mod catalog;
mod editor;
pub use editor::{SampleDraft, Sampling};
mod output;
mod phrase;
pub use phrase::AuditionPhrase;
mod read;

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, TryRecvError, sync_channel},
    },
};

use project::Onto;
use sound::Pages;

use super::{Studio, latest::Latest, sounds::Target};
pub(crate) use catalog::Pick;
pub use catalog::{Candidate, Catalog, SoundChoice};
pub(crate) use output::Speaker;
pub use read::Audition;

struct Task<T> {
    answer: Receiver<Result<T, String>>,
    cancelled: Option<Arc<AtomicBool>>,
}

impl<T: Send + 'static> Task<T> {
    fn start(
        worker: &mut Latest,
        name: &'static str,
        work: impl FnOnce(&Arc<AtomicBool>) -> Result<T, String> + Send + 'static,
    ) -> Result<Self, String> {
        let (tell, answer) = sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancelled);
        worker.ask(name, move || {
            if !stop.load(Relaxed) {
                let result = work(&stop);
                let _gone = tell.try_send(result);
            }
        })?;
        Ok(Self {
            answer,
            cancelled: Some(cancelled),
        })
    }

    fn ready(&mut self) -> Option<Result<T, String>> {
        match self.answer.try_recv() {
            Ok(answer) => {
                self.cancelled = None;
                Some(answer)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("The reader stopped".into())),
        }
    }
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        if let Some(flag) = self.cancelled.take() {
            flag.store(true, Relaxed);
        }
    }
}

#[derive(Default)]
pub(super) struct Finder {
    editor: editor::Editor,
    phrase: Option<phrase::Listening>,
    walking: Latest,
    reading: Latest,
    pages: Option<Pages>,
    catalog: Option<Catalog>,
    looking: Option<Task<Catalog>>,
    preparing: Option<(SoundChoice, Task<read::Prepared>)>,
    last: Option<Audition>,
    recent: Option<read::Recent>,
    output: Option<output::Output>,
    problem: Option<String>,
    pub(super) added: Option<(project::Id, project::Id)>,
}

impl Finder {
    pub(super) fn connect(&mut self) -> Speaker {
        let (output, speaker) = output::pair();
        self.output = Some(output);
        speaker
    }

    pub(super) fn disconnect(&mut self) {
        self.stop();
        self.output = None;
        self.recent = None;
    }

    pub(super) fn stop(&mut self) {
        if self.catalog.is_some() || self.phrase.is_some() {
            self.problem = None;
        }
        self.preparing = None;
        self.phrase = None;
        self.editor.stop();
        if let Some(output) = &mut self.output {
            output.stop();
        }
    }

    pub(super) fn find(&mut self, folder: PathBuf) {
        self.leave_sample();
        self.looking = None;
        self.problem = None;
        self.catalog = None;
        self.recent = None;
        self.last = None;
        let task = Task::start(&mut self.walking, "Find sounds", move |stop| {
            Catalog::scan(&folder, || stop.load(Relaxed))
        });
        match task {
            Ok(task) => self.looking = Some(task),
            Err(why) => self.problem = Some(why),
        }
    }

    fn pick(&self, file: SoundChoice) -> Option<Pick> {
        self.catalog.as_ref()?.pick(file)
    }

    fn listen(&mut self, pick: Pick, file: SoundChoice, from: u16, rate: u32) {
        self.leave_sample();
        self.problem = None;
        let pages = self
            .pages
            .get_or_insert_with(|| Pages::new(8 << 20))
            .clone();
        let prior = self
            .recent
            .take()
            .filter(|recent| recent.is_for(file, rate));
        let task = Task::start(&mut self.reading, "Audition", move |stop| {
            read::prepare(&pick, file, from, rate, pages, prior, stop)
        });
        match task {
            Ok(task) => self.preparing = Some((file, task)),
            Err(why) => self.problem = Some(why),
        }
    }

    pub(super) fn tick(&mut self) -> bool {
        let mut changed = self.hear_phrase();
        if let Some(answer) = self.looking.as_mut().and_then(Task::ready) {
            self.looking = None;
            changed = true;
            match answer {
                Ok(list) => self.catalog = Some(list),
                Err(why) => self.problem = Some(why),
            }
        }
        if let Some(answer) = self.preparing.as_mut().and_then(|(_, task)| task.ready()) {
            self.preparing = None;
            changed = true;
            match answer {
                Ok(ready) => {
                    if let (Some(output), Some(list)) = (&mut self.output, &mut self.catalog) {
                        list.heard(ready.about.file, ready.hash);
                        output.begin(ready.frames);
                        self.last = Some(ready.about);
                        self.recent = Some(ready.recent);
                    }
                }
                Err(why) => {
                    self.last = None;
                    self.problem = Some(why);
                }
            }
        }
        if let Some(output) = &mut self.output
            && output.busy()
        {
            let before = output.through().is_some();
            if let Err(why) = output.tick() {
                self.problem = Some(why.into());
                changed = true;
            }
            changed |= before != output.through().is_some();
        }
        changed
    }
}

impl Studio {
    pub(super) fn audition(&mut self, file: SoundChoice, from: u16) {
        if from < 1000
            && let Some(pick) = self.finder.pick(file)
            && self.open_up(true)
        {
            if let Some(line) = &mut self.on {
                line.is_wanted = true;
            }
            self.finder.listen(pick, file, from, self.sample_rate());
        }
    }

    pub(super) fn add_found(&mut self, file: SoundChoice, onto: Onto) {
        if let Some(pick) = self.finder.pick(file)
            && let Some(target) = Target::of(self.project(), onto)
        {
            self.finder.stop();
            self.library.picked(pick, target);
        }
    }

    /// The edit and placement made by the last completed Add to new track.
    /// A later edit, Undo or a different song invalidates it.
    pub fn take_added_clip(&mut self) -> Option<(project::Id, project::Id)> {
        self.finder
            .added
            .take()
            .filter(|&(step, _)| self.undo_step() == Some(step))
    }

    /// Present even for a folder that held no sounds.
    #[must_use]
    pub fn found(&self) -> Option<&Catalog> {
        self.finder.catalog.as_ref()
    }

    #[must_use]
    pub fn finding(&self) -> bool {
        self.finder.looking.is_some()
    }

    /// Whether a view needs to look again for movement.
    #[must_use]
    pub fn browsing(&self) -> bool {
        self.finding()
            || self.finder.preparing.is_some()
            || self.finder.editor.busy()
            || self.finder.hearing()
            || self
                .finder
                .output
                .as_ref()
                .is_some_and(output::Output::busy)
    }

    #[must_use]
    pub fn audition_problem(&self) -> Option<&str> {
        self.finder.problem.as_deref()
    }

    /// The file last prepared, even after its last frame was heard.
    #[must_use]
    pub fn auditioned(&self) -> Option<&Audition> {
        self.finder.last.as_ref()
    }

    /// Which file is coming or playing. The second part is how many
    /// frames of the excerpt have been played, once ready.
    #[must_use]
    pub fn auditioning(&self) -> Option<(SoundChoice, Option<usize>)> {
        if self.finder.editor.listening() || self.finder.phrase.is_some() {
            return None;
        }
        if let Some((file, _)) = self.finder.preparing.as_ref() {
            return Some((*file, None));
        }
        let at = self.finder.output.as_ref()?.through()?;
        Some((self.auditioned()?.file, Some(at)))
    }
}
