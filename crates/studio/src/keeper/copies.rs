//! The last complete checkpoint and, only while a take cannot be kept,
//! a newer song in its own locked record.
use std::{collections::BTreeMap, io, path::PathBuf, sync::Arc};

use project::{Project, Refusal, RefusalReason, Unsaved, Vault};

#[derive(Default, PartialEq)]
pub(super) struct SongCopy {
    pub(super) project: Option<Project>,
    pub(super) path: Option<PathBuf>,
    pub(super) revision: Option<project::SongRevision>,
    pub(super) sounds: BTreeMap<String, PathBuf>,
}

#[derive(Default)]
pub(super) struct Copies {
    pub(super) restored: Option<Arc<SongCopy>>,
    written: Option<Arc<SongCopy>>,
    extra: Option<(Vault, Arc<SongCopy>)>,
}

impl Copies {
    /// Called only once the complete record was replaced or removed.
    pub(super) fn complete(&mut self, song: Option<Arc<SongCopy>>) -> io::Result<()> {
        self.restored = None;
        self.written = song;
        self.forget_extra()
    }

    /// No new performance belongs to this song. Leave the last good take
    /// and its tapes in their own record until they can be replaced together.
    pub(super) fn song_alone(
        &mut self,
        vault: &Vault,
        song: &Arc<SongCopy>,
        unsaved: bool,
        source: Option<&project::RecoverySource>,
    ) -> io::Result<()> {
        // A newer song-only copy of the unchanged work would hide the
        // take on restart. Check the original before relying on it.
        if !unsaved
            || self.written.as_ref() == Some(song)
            || (self.restored.as_ref() == Some(song)
                && source.is_some_and(project::RecoverySource::unchanged))
        {
            return self.forget_extra();
        }
        if self.extra.as_ref().is_some_and(|(_, kept)| kept == song) {
            return Ok(());
        }
        let Some(project) = &song.project else {
            return Ok(());
        };
        let next = Unsaved {
            project: project.clone(),
            path: song.path.clone(),
            revision: song.revision.clone(),
            sounds: song.sounds.clone(),
            before: None,
            taken: None,
            take: None,
            takes: vec![],
            tapes: BTreeMap::new(),
        };
        if let Some((copy, kept)) = &mut self.extra {
            copy.keep(&next)?;
            *kept = song.clone();
        } else {
            let copy = vault.beside()?;
            copy.keep(&next)?;
            self.extra = Some((copy, song.clone()));
        }
        Ok(())
    }

    fn forget_extra(&mut self) -> io::Result<()> {
        if let Some((copy, _)) = &self.extra {
            copy.forget()?;
            self.extra = None;
        }
        Ok(())
    }
}

/// A failed copy of an in-memory take or a move to another folder
/// needs the old record. Two references to the same missing file
/// preserve exactly the same information.
pub(super) struct Unwritten {
    pub(super) why: String,
    pub(super) same_file: bool,
    pub(super) refused: Option<Refusal>,
}

impl Unwritten {
    pub(super) fn new(
        vault: &Vault,
        take: &super::Finished,
        error: &io::Error,
        checkpoint: Option<project::VerifiedTake>,
    ) -> Self {
        let same_file = error.kind() == io::ErrorKind::NotFound
            && matches!(&take.held, super::Held::File(old) if *old == vault.kept_take(take.label.clone()).path);
        let refused = match (&take.held, error.kind()) {
            (super::Held::Here(_), io::ErrorKind::FileTooLarge) => Some(Refusal {
                reason: RefusalReason::TooLarge,
                checkpoint,
            }),
            (super::Held::Here(_), io::ErrorKind::InvalidData) => Some(Refusal {
                reason: RefusalReason::Unverified,
                checkpoint,
            }),
            (super::Held::File(_), io::ErrorKind::NotFound) => take.label.refused,
            _ => None,
        };
        Self {
            why: error.to_string(),
            same_file,
            refused,
        }
    }
}
