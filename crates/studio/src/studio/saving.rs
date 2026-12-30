//! Saving a song with the sounds that it plays. They come first, so that a song that is
//! there has its sounds.

use std::{
    collections::HashSet,
    fmt,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread,
    time::{Duration, Instant},
};

use project::{Gathered, Project, SaveError, SongRevision, gather, save_revision};

use super::{
    Studio,
    files::{about, some_of},
};
use crate::problems::{About, FAILED, SOUNDS};

/// How long saving waits for the sounds before it lets everybody go on. Nearly always
/// they are known, and there by then. A large file that nobody has checked yet can take
/// seconds.
pub(super) const PATIENCE: Duration = Duration::from_millis(250);

/// How long leaving the program waits for a song that is still being saved. If that isn't
/// enough, the song is kept like any other work that is not saved.
pub(super) const LEAVING: Duration = Duration::from_secs(3);

/// Do not turn a queued Save into consent to replace a different file.
pub(super) enum Destination {
    Current,
    Chosen(PathBuf),
}

/// A song that is being saved.
pub(super) struct Saving {
    path: PathBuf,
    revision: Option<SongRevision>,
    /// The song as it was when somebody asked for that.
    project: Project,
    /// The same with what its plugins remember.
    whole: Project,
    /// Something of that was not on disk yet.
    is_turned: bool,
    /// The plugins that didn't say what they remember.
    silent: Vec<String>,
    sounds: Receiver<Gathered>,
    /// It was asked for again meanwhile, and where.
    again: Option<Destination>,
}

impl Studio {
    pub(super) fn save(&mut self, destination: Destination) {
        if let Some(saving) = &mut self.saving {
            // A further Save still belongs to a pending Save As.
            if saving.again.is_none() || matches!(destination, Destination::Chosen(_)) {
                saving.again = Some(destination);
            }
            return;
        }
        let (path, revision) = match destination {
            Destination::Chosen(path) => (path, None),
            Destination::Current => {
                let Some(path) = self.path() else { return };
                (path.to_owned(), self.revision.clone())
            }
        };
        // The last worker can have handed over settings before its
        // replacement is ready to answer an explicit request.
        self.listen();
        let silent = self.recall();
        let song = self.path.as_deref();
        let whole = self.whole();
        let sounds = whole.saved_sounds();
        let sounds = sounds.map(|sound| (sound.clone(), self.library.places(sound, song)));
        let sounds: Vec<_> = sounds.collect();
        let (tell, told) = channel();
        if sounds.is_empty() {
            let _nobody_has_gone = tell.send(Gathered::default());
        } else {
            let (path, checked) = (path.clone(), self.checked.clone());
            thread::spawn(move || tell.send(gather(&sounds, &path, &checked)));
        }
        self.wait_for_sounds(path, revision, (whole, silent), told);
        self.go_on_saving(PATIENCE);
    }

    /// Save the song as it is now as soon as somebody says that its sounds are there.
    fn wait_for_sounds(
        &mut self,
        path: PathBuf,
        revision: Option<SongRevision>,
        (whole, silent): (Project, Vec<String>),
        sounds: Receiver<Gathered>,
    ) {
        self.saving = Some(Saving {
            path,
            revision,
            project: self.project().clone(),
            whole,
            is_turned: std::mem::take(&mut self.is_turned),
            silent,
            sounds,
            again: None,
        });
    }

    /// Write the song if its sounds are there by now.
    pub(super) fn go_on_saving(&mut self, patience: Duration) {
        let Some(saving) = &self.saving else { return };
        let gathered = match saving.sounds.recv_timeout(patience) {
            Ok(gathered) => Some(gathered),
            Err(RecvTimeoutError::Timeout) => return,
            Err(RecvTimeoutError::Disconnected) => None,
        };
        let Some(mut saving) = self.saving.take() else {
            return;
        };
        self.news += 1;
        let again = saving.again.take();
        let written = if let Some(gathered) = gathered {
            self.write(saving, gathered)
        } else {
            self.is_turned |= saving.is_turned;
            self.not_saved(&saving.path, &"its sounds can't be saved");
            false
        };
        if let Some(next) = again
            && (written || matches!(next, Destination::Chosen(_)))
        {
            self.save(next);
        }
    }

    /// Wait until nothing is being saved any more, but not for ever: a disk can be gone,
    /// and a file can be anything.
    pub(super) fn finish_saving(&mut self) {
        let until = Instant::now() + LEAVING;
        while self.saving.is_some() {
            let left = until.saturating_duration_since(Instant::now());
            self.go_on_saving(left);
            if left.is_zero() {
                break;
            }
        }
    }

    fn write(&mut self, saving: Saving, gathered: Gathered) -> bool {
        let Saving {
            path,
            revision,
            mut project,
            mut whole,
            is_turned,
            silent,
            ..
        } = saving;
        let Gathered { moved, left } = gathered;
        project.move_sounds(&moved);
        whole.move_sounds(&moved);
        match save_revision(&path, &whole, revision.as_ref()) {
            Ok(saved) => self.revision = Some(saved),
            Err(error) => {
                if error == SaveError::Changed {
                    self.revision = None;
                }
                self.is_turned |= is_turned;
                self.not_saved(&path, &error);
                return false;
            }
        }
        self.history.saved_as(project);
        if !moved.is_empty() {
            self.history
                .everywhere(|project| project.move_sounds(&moved));
        }
        self.path = Some(path);
        if !self.is_unsaved() {
            self.leave_failed_take();
        }
        self.forget_saved_files();
        self.library.look_again();
        self.want_sounds();
        // Whatever was said the last time is about a file that has been replaced.
        self.problems.forget(About::Saving);
        if !left.is_empty() {
            let left = left.iter().map(|(name, why)| format!("{name}: {why}"));
            let left: Vec<_> = left.collect();
            let words = some_of("Saved without some sounds", &left);
            self.problems.say_of(About::Saving, SOUNDS, words);
        }
        if !silent.is_empty() {
            let silent = silent.join(", ");
            let why = "didn't answer, so it is saved as it was before";
            let words = format!("{silent} {why}");
            self.problems.say_of(About::Saving, "plugins", words);
        }
        if !moved.is_empty() {
            let find = whole.sound_index();
            let mut shown = HashSet::new();
            let moved = moved.iter().filter_map(|(id, file)| {
                let name = &find(*id)?.name;
                shown
                    .insert((name, file))
                    .then(|| format!("{name} is saved as {file}"))
            });
            let moved: Vec<_> = moved.collect();
            let what = "Another file had the name of a sound and was left alone";
            let words = some_of(what, &moved);
            self.problems.say_of(About::Saving, "names", words);
        }
        true
    }

    fn not_saved(&mut self, path: &Path, why: &dyn fmt::Display) {
        let words = about(path, why);
        self.problems.say_of(About::Saving, FAILED, words);
    }
}

/// `WebAssembly` has no files to try this on.
#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use std::{
        fs,
        sync::mpsc::{Sender, channel},
    };

    use project::{Track, Vault, open, save};

    use super::*;
    use crate::{Command, Rehearsal};

    /// A folder of its own, removed afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("saving-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).expect("its own folder");
        }
    }

    /// A song that is being saved, with sounds that take as long as somebody likes.
    fn slow(path: &Path) -> (Studio, Sender<Gathered>) {
        let project = Project {
            tracks: vec![Track::default()].into(),
            ..Project::default()
        };
        let mut studio = Studio::new(project, Box::new(Rehearsal::default()));
        nudge(&mut studio, 1);
        let (tell, told) = channel();
        let whole = studio.whole();
        studio.wait_for_sounds(path.to_owned(), None, (whole, vec![]), told);
        studio.look();
        assert!(!path.exists() && studio.is_unsaved() && studio.path().is_none());
        (studio, tell)
    }

    fn nudge(studio: &mut Studio, microseconds: i64) {
        let track = 0;
        studio.act(Command::Nudge {
            track,
            microseconds,
        });
    }

    fn nudged(project: &Project) -> i64 {
        project.tracks[0].nudge_microseconds
    }

    #[test]
    fn a_song_can_be_edited_while_its_sounds_are_checked() {
        let folder = Folder::new("edited");
        let path = folder.0.join("jam.song");
        let (mut studio, sounds) = slow(&path);
        nudge(&mut studio, 2);
        sounds.send(Gathered::default()).unwrap();
        studio.look();
        // It is there as it was when somebody saved it, and the edit is still to be saved.
        assert_eq!(nudged(&open(&path).unwrap().project), 1);
        assert_eq!((studio.path(), nudged(studio.project())), (Some(&*path), 2));
        assert!(studio.is_unsaved());
        studio.act(Command::Undo);
        assert!(!studio.is_unsaved(), "that is what was saved");
    }

    #[test]
    fn a_song_that_is_saved_again_meanwhile_is_saved_with_everything() {
        let folder = Folder::new("again");
        let path = folder.0.join("jam.song");
        let (mut studio, sounds) = slow(&path);
        nudge(&mut studio, 2);
        // It has no other place yet than the one that it is on its way to.
        studio.act(Command::Save);
        assert!(!path.exists());
        sounds.send(Gathered::default()).unwrap();
        studio.look();
        assert_eq!(nudged(&open(&path).unwrap().project), 2);
        assert!(!studio.is_unsaved());
    }

    #[test]
    fn nobody_leaves_a_song_that_is_being_saved() {
        let folder = Folder::new("left");
        let (path, other) = (folder.0.join("jam.song"), folder.0.join("other.song"));
        save(&other, &Project::default()).unwrap();
        let (mut studio, sounds) = slow(&path);
        for leave in [Command::Open(other.clone()), Command::New] {
            studio.act(leave);
            assert_eq!(studio.problem(), Some("Wait until the song is saved"));
            assert_eq!(nudged(studio.project()), 1);
            studio.act(Command::Dismiss);
        }
        let saver = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            sounds.send(Gathered::default())
        });
        studio.close();
        assert_eq!(nudged(&open(&path).unwrap().project), 1);
        saver.join().unwrap().unwrap();
    }

    /// The next program has it then, like everything else that was not saved.
    #[test]
    fn leaving_does_not_wait_for_ever_and_loses_nothing() {
        let folder = Folder::new("stuck");
        let path = folder.0.join("jam.song");
        let (mut studio, sounds) = slow(&path);
        let vault = folder.0.join("vault");
        studio.keep_in(Vault::open(&vault).unwrap());
        let began = Instant::now();
        studio.close();
        assert!(began.elapsed() < Duration::from_secs(20));
        drop((studio, sounds));
        assert!(!path.exists());
        let lost = Vault::open(&vault).unwrap().lost();
        let kept: Vec<_> = lost.iter().map(|lost| lost.read().unwrap()).collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(nudged(&kept[0].project), 1);
    }

    #[test]
    fn a_song_whose_sounds_never_come_is_still_unsaved() {
        let folder = Folder::new("never");
        let path = folder.0.join("jam.song");
        let (mut studio, sounds) = slow(&path);
        drop(sounds);
        studio.look();
        assert_eq!(
            studio.problem(),
            Some("jam.song: its sounds can't be saved")
        );
        assert!(studio.is_unsaved() && !path.exists());
    }

    #[test]
    fn a_second_save_during_gathering_cannot_turn_a_conflict_into_a_replacement() {
        let folder = Folder::new("during-save");
        let path = folder.0.join("jam.song");
        let (mut studio, sounds) = slow(&path);
        sounds.send(Gathered::default()).unwrap();
        studio.look();
        let before = fs::read(&path).unwrap();
        nudge(&mut studio, 2);
        let (send, wait) = channel();
        studio.wait_for_sounds(
            path.clone(),
            studio.revision.clone(),
            (studio.whole(), vec![]),
            wait,
        );
        nudge(&mut studio, 3);
        studio.act(Command::Save);
        save(&path, &Project::default()).unwrap();
        let newer = fs::read(&path).unwrap();
        send.send(Gathered::default()).unwrap();
        studio.look();
        assert_eq!(fs::read(&path).unwrap(), newer);
        assert_eq!(fs::read(folder.0.join("jam.song.bak")).unwrap(), before);
        assert!(studio.is_unsaved());
        assert_eq!(studio.path(), None);
        assert_eq!(nudged(studio.project()), 3);
        assert!(studio.problems().any(|p| p.contains("Save As")));
    }

    #[test]
    fn a_queued_save_as_keeps_its_chosen_name_through_an_intervening_conflict() {
        let folder = Folder::new("other-name");
        let path = folder.0.join("jam.song");
        let copy = folder.0.join("copy.song");
        let (mut studio, sounds) = slow(&path);
        sounds.send(Gathered::default()).unwrap();
        studio.look();
        nudge(&mut studio, 2);
        let (send, wait) = channel();
        studio.wait_for_sounds(
            path.clone(),
            studio.revision.clone(),
            (studio.whole(), vec![]),
            wait,
        );
        studio.act(Command::SaveAs(copy.clone()));
        save(&path, &Project::default()).unwrap();
        let latest = fs::read(&path).unwrap();
        nudge(&mut studio, 3);
        studio.act(Command::Save);
        send.send(Gathered::default()).unwrap();
        studio.look();
        assert_eq!(fs::read(&path).unwrap(), latest);
        assert_eq!(nudged(&open(&copy).unwrap().project), 3);
        assert_eq!(studio.path(), Some(&*copy));
        assert!(!studio.is_unsaved());
        assert_eq!(studio.problem(), None);
    }
}
