//! Opening and saving, and keeping what is not saved yet.

use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use project::{History, Id, Lost, Opened, Project, Taken, Unsaved, Vault, open_revision};
use timing::Quarters;

use super::{Studio, lost::Looking, shelf::Shelf};
use crate::{
    keeper::{Keep, Keeper, refused},
    problems::About,
    show::{Ask, Reply},
    takes::{now, since_1970},
};

/// Another song is not opened before something else is done.
const REFUSED: &str = "refused";

/// How many files are named that have to be found again.
const MOST_FILES: usize = 20;

/// Keep the revision paired with the file while a previous run stops.
pub(super) type Original = (PathBuf, project::SongRevision);

impl Studio {
    /// Keep whatever is not saved in a vault, in case the program stops without
    /// warning.
    pub fn keep_in(&mut self, vault: Vault) {
        self.keep_from(vault, None);
    }

    fn keep_from(&mut self, vault: Vault, source: Option<project::RecoverySource>) {
        self.inputs.keep_in(vault.folder());
        let keeper = Keeper::new(vault, source);
        let line = keeper.line();
        self.keeper = Some(keeper);
        self.tell_tapes();
        self.news += 1;
        self.guard();
        // The show can be ready before the first vault, or still playing
        // when it is replaced. Send the song and the tapes first.
        self.ask(Ask::KeepIn(line));
    }

    /// At startup, use the newest readable record outside any live session.
    pub fn resume_latest(&mut self, vault: Vault) {
        if self.check_recovery() {
            self.resume_from(vault.lost(), vault);
        }
    }

    /// Carry only the chosen record into a fresh studio.
    pub fn resume(&mut self, lost: Lost, vault: Vault) {
        if self.check_recovery() {
            self.resume_from([lost], vault);
        }
    }

    fn resume_from(&mut self, records: impl IntoIterator<Item = Lost>, vault: Vault) {
        let mut first_error = None;
        // Release every other record's lock before starting devices or the keeper.
        let found = records.into_iter().find_map(|lost| match lost.resume() {
            Ok(found) => Some(found),
            Err(error) => {
                first_error.get_or_insert(error);
                None
            }
        });
        let Some((source, mut unsaved)) = found else {
            if let Some(error) = first_error {
                let why = format!(
                    "Unsaved work can't be read: {error}. Private files may still be on disk."
                );
                self.problems.say_of(About::Keeping, "read", why);
            }
            self.keep_in(vault);
            return;
        };
        // One that was written for a Capture doesn't say when it was played.
        let written = source.written().map(since_1970);
        unsaved.taken = unsaved.taken.or_else(|| {
            unsaved.take.as_ref()?;
            Some(Taken {
                id: Id::new(),
                played: written.unwrap_or(0),
                ran: None,
            })
        });
        self.restore(unsaved);
        let refused = self.takes.waiting().find_map(|take| {
            let label = &take.label;
            label
                .refused
                .map(|hint| (label.id, crate::takes::refusal(label, hint)))
        });
        if let Some((id, why)) = refused {
            self.problems
                .for_take(About::Opening, "refused take", id, why);
        }
        self.keep_from(vault, Some(source));
        self.settle();
        if first_error.is_some() {
            self.problems.say_of(
                About::Keeping,
                "read",
                "Opened earlier work. A newer recovery record can't be read and is still on disk.",
            );
            self.news += 1;
        }
    }

    // Even reading can fail. Don't send either the incoming project or a
    // replacement vault to a keeper still responsible for this song.
    fn check_recovery(&mut self) -> bool {
        if self.keeper.is_none()
            && self.path.is_none()
            && !self.is_playing()
            && self.on.as_ref().is_none_or(|line| line.stopping.is_none())
            && self.why_not_open().is_none()
        {
            return true;
        }
        self.problems.say_of(
            About::Keeping,
            "resume",
            "Unsaved work wasn't opened. Recover it at startup, before working on a song.",
        );
        self.news += 1;
        false
    }

    /// Carry on with work that was not saved. Undoing goes back to the song as it
    /// was saved, if it still is.
    ///
    /// # Errors
    /// If the studio is already in use, return the work intact for a fresh one.
    pub fn recover(&mut self, unsaved: Unsaved) -> Result<(), Box<Unsaved>> {
        if !self.check_recovery() {
            return Err(Box::new(unsaved));
        }
        self.restore(unsaved);
        Ok(())
    }

    fn restore(&mut self, mut unsaved: Unsaved) {
        self.cancel_rack_load();
        self.stop();
        self.hang_up();
        self.held_rate = None;
        let saved = unsaved
            .path
            .as_deref()
            .zip(unsaved.revision.as_ref())
            .and_then(|(path, known)| {
                let (opened, found) = open_revision(path).ok()?;
                (&found == known).then_some(opened.project)
            });
        self.library = self.library.fresh();
        self.library.came_from(unsaved.sounds);
        self.path = unsaved.path;
        self.revision = unsaved.revision.filter(|_| saved.is_some());
        if self.is_copy() {
            self.problems.say_of(
                About::Saving,
                "copy",
                "Recovered a copy. The original can't be verified. Use Save As to keep this song.",
            );
        }
        let memories = unsaved.project.plug_in(&mut self.next);
        self.modes.clear();
        self.memories = memories.into_iter().collect();
        // Its plugins have other numbers than the saved ones, so that tells them
        // apart.
        self.is_turned = false;
        let rate = self.sample_rate();
        let (initial, later) = match unsaved.before {
            Some(mut previous) => {
                self.memories.extend(previous.plug_in(&mut self.next));
                (previous, Some(unsaved.project))
            }
            None => (unsaved.project, None),
        };
        let base = initial.clone();
        self.take_base = later.as_ref().map(|_| Arc::new(base.clone()));
        let is_tape = |sound: Id| unsaved.tapes.contains_key(&sound.get());
        let take = unsaved.take.map(|take| {
            let rate = take.heard_at(is_tape).unwrap_or(rate);
            let original = initial.song(rate).map_err(refused)?;
            take.song(rate)
                .map_err(refused)?
                .recovered_against(&original)
                .map_err(|_| {
                    "The recovered take and song disagree about their tracks, clips or controls"
                        .to_owned()
                })
        });
        // Build the history before opening devices. Only the current
        // song should start a plugin or ask to read a sound.
        let mut recovered = None;
        self.history = if let Some(mut saved) = saved {
            self.memories.extend(saved.plug_in(&mut self.next));
            let mut history = History::new(saved);
            history.edit("Recover", |project| *project = initial);
            recovered = history.undo_step();
            history
        } else {
            History::never_saved(initial)
        };
        if let Some(current) = later {
            self.history
                .edit("Later edit", |project| *project = current);
        }
        self.is_another();
        self.inputs.recover(unsaved.tapes);
        self.tell_tapes();
        self.cutting.clear();
        self.looking = Looking::default();
        self.takes = Shelf::default();
        let taken = unsaved.taken.unwrap_or_else(|| Taken {
            id: Id::new(),
            played: now(),
            ran: None,
        });
        match take {
            Some(Ok(song)) => {
                // A checkpoint knows the default pass and all the tapes.
                // The other takes name their own. Leave those with them.
                let mut run: std::collections::BTreeSet<_> =
                    self.inputs.tapes.keys().copied().collect();
                for tape in unsaved.takes.iter().flat_map(|t| &t.label.tapes) {
                    run.remove(&tape.get());
                }
                self.add_take(taken, song, base, run.into_iter());
            }
            Some(Err(why)) => self.fail_take(why),
            None => {}
        }
        self.recover_takes(unsaved.takes, unsaved.taken.map(|taken| taken.id));
        self.takes.recovered(recovered, self.history.now());
        self.news += 1;
        self.guard();
    }

    /// Wait for the keeper. True if a copy was written.
    pub fn settle(&mut self) -> bool {
        self.finish_cutting();
        self.guard();
        let kept = self.keeper.as_ref().is_some_and(Keeper::settle);
        self.guard();
        kept
    }

    /// Stop, and make sure that whatever is not saved is kept.
    pub fn close(&mut self) {
        self.cancel_rack_load();
        self.finder.leave_sample();
        self.finder.disconnect();
        self.leave_bounce();
        if let Some(export) = self.export.take() {
            export.abandon();
        }
        self.stop();
        self.finish_saving();
        self.leave_rack_file();
        if let Some(line) = self.on.take() {
            let _over = line.asks.send(Ask::End);
            let mut stopping = line.stopping;
            while let Ok(reply) = line.replies.recv_timeout(Duration::from_millis(500)) {
                match reply {
                    Reply::Stopped(run, left) => {
                        if stopping == Some(run) {
                            stopping = None;
                        }
                        self.finished_take(run, left);
                    }
                    Reply::Ended(end) => {
                        stopping = None;
                        self.finished_take(end.run, end.left);
                        break;
                    }
                    Reply::Editor(turn) => self.editor_turn(turn),
                    Reply::Captured(..) | Reply::Refused(_) | Reply::Refit => {}
                }
            }
            if let Some(run) = stopping {
                let why = refused("the song took too long to stop");
                self.finished_take(run, Some(Err(why).into()));
            }
        }
        self.hang_up();
        // One that isn't in the song yet can be captured the next time.
        self.making = None;
        self.finish_cutting();
        self.finish_looking();
        self.close_takes(super::saving::LEAVING);
        self.inputs.forget_choices();
        self.forget_tapes();
        self.forget_unwanted_files();
        self.has_opened = true;
        self.news += 1;
        self.guard();
        // Undo has just released the last discarded takes. Hear about
        // any private files that could not be removed in the last write.
        if let Some(mut keeper) = self.keeper.take() {
            keeper.finish();
            if let Some(report) = keeper.ended() {
                self.hear_keeper(report);
            }
        }
    }

    /// Tell it where the recordings are that belong to that.
    pub(super) fn tell_tapes(&self) {
        if let Some(keeper) = &self.keeper {
            keeper.keep(Keep::Tapes(self.inputs.tapes.clone()));
        }
    }

    pub(super) fn take_limit(&mut self, run: Option<u64>) {
        let current = run.filter(|&n| n != 0 && n == self.run);
        if current == self.warned_run {
            return;
        }
        self.warned_run = current;
        if current.is_some() {
            self.problems.say_of(
                About::Recording,
                "length",
                "This take is nearly full. Stop and capture it soon.",
            );
        } else {
            self.problems.forget_of(About::Recording, "length");
        }
        self.news += 1;
    }

    fn hear_keeper(&mut self, report: crate::keeper::Report) {
        if self.said_cleanup != report.cleanup {
            self.said_cleanup = report.cleanup;
            if let Some(why) = report.cleanup {
                self.problems.say_of(About::Keeping, "cleanup", why);
            } else {
                self.problems.forget_of(About::Keeping, "cleanup");
            }
            self.news += 1;
        }
        self.take_limit(report.warning);
        match report.result {
            Err(why) => self.keeps_nothing(&why),
            Ok(()) if self.problems.of(About::Keeping, "").is_some() => {
                self.problems.forget_of(About::Keeping, "");
                self.news += 1;
            }
            Ok(()) => {}
        }
    }

    /// Tell the keeper what has changed.
    pub(super) fn guard(&mut self) {
        if let Some(report) = self.keeper.as_ref().and_then(Keeper::ended) {
            self.hear_keeper(report);
        }
        let Some(keeper) = &self.keeper else { return };
        if self.kept == self.news && self.inputs.retired.is_empty() {
            return;
        }
        self.kept = self.news;
        keeper.keep(Keep::Project {
            project: Box::new(self.whole()),
            base: self.take_base.clone(),
            path: self.path.clone(),
            revision: self.revision.clone(),
            unsaved: self.is_unsaved(),
            sounds: self.library.origins().clone(),
            takes: self.takes.told(),
            retired: std::mem::take(&mut self.inputs.retired),
        });
    }

    /// What is not saved would be gone if the program stopped now, and why.
    pub fn keeps_nothing(&mut self, why: &dyn fmt::Display) {
        let words = format!("Unsaved work can't be kept: {why}");
        if self.problems.of(About::Keeping, "") != Some(&words) {
            self.problems.say(About::Keeping, words);
            self.news += 1;
        }
    }

    /// The project with what its plugins remember, as it is saved.
    pub(super) fn whole(&self) -> Project {
        self.project().with_memories(&self.memories)
    }

    /// Whether to offer the file chooser. Say what has to happen first if not.
    /// Check again when the chooser returns, as the song can have changed.
    #[must_use]
    pub fn check_open(&mut self) -> bool {
        let Some(why) = self.why_not_open() else {
            return true;
        };
        self.problems.say_of(About::Opening, REFUSED, why);
        self.news += 1;
        false
    }

    fn why_not_open(&self) -> Option<&'static str> {
        if self.is_capturing() {
            Some("Wait until your take is captured")
        } else if self.is_touched() {
            Some("Stop and capture your take first")
        } else if self.takes.is_new() {
            Some("Capture your take first")
        } else if self.saving.is_some() {
            Some("Wait until the song is saved")
        } else if self.is_copy() {
            Some("Use Save As to keep this copy.")
        } else if self.is_unsaved() {
            Some("Save or undo your changes first")
        } else {
            None
        }
    }

    /// Whoever was told what to do first may have done it.
    pub(super) fn look_at_refusal(&mut self) {
        let Some(said) = self.problems.of(About::Opening, REFUSED) else {
            return;
        };
        match self.why_not_open() {
            Some(why) if why == said => return,
            Some(why) => self.problems.say_of(About::Opening, REFUSED, why),
            None => self.problems.forget_of(About::Opening, REFUSED),
        }
        self.news += 1;
    }

    pub(super) fn open(&mut self, path: PathBuf) {
        self.hear();
        if !self.check_open() {
            return;
        }
        match open_revision(&path) {
            Ok((opened, revision)) => self.leave_for(Some((path, revision)), opened),
            Err(error) => self.problems.say(About::Opening, about(&path, &error)),
        }
    }

    /// Go on with a song that has nothing in it, under the same conditions as with one
    /// from a file.
    pub(super) fn begin_anew(&mut self) {
        self.hear();
        if self.check_open() {
            let opened = Opened {
                project: Project::default(),
                mended: vec![],
            };
            self.leave_for(None, opened);
        }
    }

    /// Stop, and switch as soon as the run has handed back what was played.
    fn leave_for(&mut self, path: Option<Original>, opened: Opened) {
        // Apply cannot arrive while an accepted Open waits for the
        // last callback. A refused Open leaves the editor alone.
        self.finder.leave_sample();
        self.cancel_rack_load();
        if self.is_playing() {
            self.stop();
        }
        if let Some(line) = &mut self.on
            && line.stopping.is_some()
        {
            line.opening = Some((path, Box::new(opened)));
        } else if self.check_open() && self.leave_takes() {
            self.switch_to(path, opened);
        }
    }

    pub(super) fn switch_to(&mut self, original: Option<Original>, opened: Opened) {
        let (path, revision) = original.unzip();
        let Opened {
            mut project,
            mended,
        } = opened;
        let place = |path: &Option<PathBuf>| {
            let path = path.as_deref().unwrap_or(Path::new(""));
            path.display().to_string()
        };
        let (from, to) = (place(&self.path), place(&path));
        let name = self.name();
        self.problems.leave((&name, &from), &to);
        // They were for the song that is left, and nobody else would notice.
        let coming: Vec<_> = self
            .library
            .coming()
            .iter()
            .map(|path| called(path))
            .collect();
        if !coming.is_empty() {
            let what = format!("Left out of {name}, because another song was opened");
            let words = first_of(MOST_FILES, &what, &coming);
            self.problems.say_of(About::Left, &words, words.as_str());
        }
        self.hang_up();
        self.held_rate = None;
        self.controller.play_on(None);
        self.inputs.forget_choices();
        self.start = Quarters::ZERO;
        let memories = project.plug_in(&mut self.next);
        self.modes.clear();
        self.memories = memories.into_iter().collect();
        self.is_turned = false;
        self.history = History::new(project);
        self.take_base = None;
        self.path = path;
        self.revision = revision;
        if !mended.is_empty() {
            let what = "Damaged and left out or set back";
            self.problems.say(About::Damage, some_of(what, &mended));
        }
        // What is still in memory says nothing about what is on disk.
        self.library = self.library.fresh();
        self.is_another();
    }
}

/// What a file is called, without where it is.
fn called(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

pub(super) fn about(path: &Path, error: &dyn fmt::Display) -> String {
    format!("{}: {error}", called(path))
}

/// The first few of a list, and how many more there are. More than that doesn't help.
pub(super) fn some_of(what: &str, all: &[String]) -> String {
    first_of(3, what, all)
}

fn first_of(most: usize, what: &str, all: &[String]) -> String {
    let first = all.get(..most).unwrap_or(all).join(", ");
    let more = all.len().saturating_sub(most);
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!("{what}: {first}{more}")
}
