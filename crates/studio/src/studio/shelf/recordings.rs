//! An id tells us which file a clip uses. It cannot tell us that
//! the file is still there when its last backup is about to go.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::channel,
    },
    time::Duration,
};

use project::{Checked, Id, SoundFile};

use super::{super::Studio, Shelf};
use crate::library::Reading;

impl Shelf {
    fn recordings(&self) -> HashSet<Id> {
        let mut ids = HashSet::new();
        for item in &self.all {
            if item.take.label.tapes.is_empty() {
                continue;
            }
            let passes = item.passes.iter().map(|pass| &pass.part);
            for part in item.parts.iter().chain(passes) {
                ids.extend(&part.recordings);
            }
        }
        ids
    }
}

impl Studio {
    /// The ordinary reader has finished checking one or more inputs.
    /// Offer a take again even if its clip is still in the song.
    pub(in crate::studio) fn check_takes(&mut self) {
        let mut missing = self.takes.recordings();
        if missing.is_empty() && self.takes.unavailable.is_empty() {
            return;
        }
        let song = self.history.now();
        let find = song.sound_index();
        missing.retain(
            |&id| match find(id).and_then(|file| self.library.reading_file(file)) {
                Some(Reading::Ready(_)) => false,
                Some(Reading::Missing(_)) => true,
                _ => self.takes.unavailable.contains(&id),
            },
        );
        if self.takes.unavailable != missing {
            self.takes.unavailable = missing;
            self.takes.look(song);
            self.news += 1;
        }
    }

    /// Recheck the actual bytes before giving up Undo. Losing the
    /// race with a slow disk keeps the tape and the take together.
    pub(in crate::studio) fn close_takes(&mut self, patience: Duration) {
        let mut needed = self.takes.recordings();
        if !needed.is_empty() {
            let mut copies = vec![];
            for file in &self.project().sounds {
                if needed.contains(&file.id) {
                    let places = self.library.places(file, self.path.as_deref());
                    copies.push((file.id, file.hash.clone(), places));
                }
            }
            verify(&mut needed, copies, patience);
            self.takes.unavailable = needed;
            self.takes.look(self.history.now());
        }
        self.takes.close();
    }
}

fn verify(needed: &mut HashSet<Id>, copies: Vec<(Id, String, Vec<PathBuf>)>, patience: Duration) {
    if cfg!(target_family = "wasm") || copies.is_empty() {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let cancel = Arc::clone(&stop);
    let (tell, told) = channel();
    let check = move || {
        // A library cache hit from before a long editing session
        // cannot authorize deletion. Share only within this check.
        let checked = Checked::default();
        let mut safe = vec![];
        for (id, expected, places) in copies {
            for path in places {
                if cancel.load(Relaxed) {
                    return;
                }
                let Ok(mut file) = SoundFile::open(&path) else {
                    continue;
                };
                file.cancel_when(Arc::clone(&cancel));
                if checked.hash(&path, &mut file).ok().as_ref() == Some(&expected) {
                    safe.push(id);
                    break;
                }
            }
        }
        let _closed = tell.send(safe);
    };
    if std::thread::Builder::new().spawn(check).is_ok()
        && let Ok(safe) = told.recv_timeout(patience)
    {
        for id in safe {
            needed.remove(&id);
        }
    }
    stop.store(true, Relaxed);
}
