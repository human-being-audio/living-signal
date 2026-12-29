//! The last complete checkpoint and, only while a take cannot be kept,
//! a newer song in its own locked record.
use std::{collections::BTreeMap, io, path::PathBuf, sync::Arc};

use project::{Project, Unsaved, Vault};

#[derive(Default, PartialEq)]
pub(super) struct SongCopy {
    pub(super) project: Option<Project>,
    pub(super) path: Option<PathBuf>,
    pub(super) revision: Option<project::SongRevision>,
    pub(super) sounds: BTreeMap<String, PathBuf>,
}

#[derive(Default)]
pub(super) struct Copies {
    written: Option<Arc<SongCopy>>,
    extra: Option<(Vault, Arc<SongCopy>)>,
}

impl Copies {
    /// Called only once the complete record was replaced or removed.
    pub(super) fn complete(&mut self, song: Option<Arc<SongCopy>>) -> io::Result<()> {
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
    ) -> io::Result<()> {
        if !unsaved || self.written.as_ref() == Some(song) {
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
