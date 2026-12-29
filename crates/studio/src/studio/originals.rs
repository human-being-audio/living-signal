//! Private WAVs can belong to a clip, a waiting take, or both.

use std::{
    collections::{BTreeSet, HashSet},
    fs,
    path::{Path, PathBuf},
};

use super::{Studio, inputs::Folder};
use project::Id;

impl Studio {
    /// Delete the files that were made for clips and are safe beside the song now. Only
    /// one whose copy there is known to be the same goes.
    pub(super) fn forget_saved_files(&mut self) {
        let Some(song) = self.path.clone() else {
            return;
        };
        let is_safe = |hash: &String| {
            let mut sounds = self.project().sounds.iter();
            let sound = sounds.find(|sound| sound.hash == *hash);
            let mut places = sound.into_iter().flat_map(|sound| sound.places(&song));
            places.any(|place| self.checked.known(&place).as_ref() == Some(hash))
        };
        self.forget_files(&self.own_files(is_safe));
    }

    /// Recovery can restore the take before it assigns the vault
    /// folder. Here an original can only be protected, never deleted.
    pub(super) fn borrowed_files(
        &self,
        base: &project::Project,
        used: impl IntoIterator<Item = Id>,
    ) -> BTreeSet<String> {
        let origins = self.library.origins();
        if origins.is_empty() {
            return BTreeSet::new();
        }
        let find = base.sound_index();
        let files = used.into_iter().filter_map(find);
        let private = files.filter(|sound| {
            origins
                .get(&sound.hash)
                .is_some_and(|path| private_wave(path).is_some())
        });
        private.map(|sound| sound.hash.clone()).collect()
    }

    /// The Undo history ends at close. A waiting take or an unsaved
    /// song can still need the only private copy of a recording.
    pub(super) fn forget_unwanted_files(&mut self) {
        if self.library.origins().is_empty() {
            return;
        }
        let heard = self.project().saved_sounds().map(|sound| &sound.hash);
        let borrowed = self.takes.waiting().flat_map(|take| &take.label.borrowed);
        let wanted: HashSet<_> = heard.chain(borrowed).collect();
        self.forget_files(&self.own_files(|hash| !wanted.contains(hash)));
    }

    /// The hashes of the files that were made here, and where they are.
    fn own_files(&self, which: impl Fn(&String) -> bool) -> Vec<(String, PathBuf)> {
        let folder = self.inputs.folder.as_ref().map(Folder::path);
        // Recovery can name other files. Only retire the names we create.
        let is_own = |path: &PathBuf| {
            let id = private_wave(path);
            folder
                .zip(id)
                .is_some_and(|(dir, id)| dir.join(format!("{id:016x}.wav")) == *path)
        };
        let origins = self.library.origins().iter();
        let own = origins.filter(|(hash, path)| is_own(path) && which(hash));
        own.map(|(hash, path)| (hash.clone(), path.clone()))
            .collect()
    }

    fn forget_files(&mut self, files: &[(String, PathBuf)]) {
        for (hash, path) in files {
            if self.keeper.is_some() {
                self.inputs.retired.push(path.clone());
            } else {
                let _it_stays = fs::remove_file(path);
            }
            self.library.forget_origin(hash);
        }
    }
}

fn private_wave(path: &Path) -> Option<u64> {
    let id = u64::from_str_radix(path.file_stem()?.to_str()?, 16).ok()?;
    (path.file_name()?.to_str()? == format!("{id:016x}.wav")).then_some(id)
}
