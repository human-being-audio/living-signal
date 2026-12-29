//! An edit may bring its own recordings. Until the edit
//! succeeds, dropping the result also removes its files.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use super::{Offline, Wave};
use project::{Id, RackPreset};

pub(crate) type Records = BTreeMap<String, Record>;

/// One file per distinct hash. The view drops before its file.
pub(crate) struct Record {
    pub(crate) view: sound::Sound,
    pub(crate) about: project::Sound,
    pub(crate) existing: Option<PathBuf>,
    pub(super) draft: Draft,
}

impl Record {
    pub(crate) fn path(&self) -> &Path {
        &self.draft.path
    }

    pub(crate) fn keep(&mut self) {
        self.draft.keep = true;
    }
}

pub(super) struct Draft {
    pub(super) path: PathBuf,
    keep: bool,
}

impl Draft {
    fn create(path: PathBuf) -> io::Result<(Self, File)> {
        let mut options = File::options();
        options.create_new(true).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(&path)?;
        Ok((Self { path, keep: false }, file))
    }

    pub(super) fn new(path: PathBuf, rate: u32) -> io::Result<(Self, Wave)> {
        let (made, file) = Self::create(path)?;
        Ok((made, Wave::new(file, rate)?))
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        if !self.keep {
            let _left = fs::remove_file(&self.path);
        }
    }
}

impl Record {
    /// A file may be shared by several samplers with distinct
    /// names, ids or dropout marks. Never use a path from a rack.
    pub(crate) fn unpack(
        preset: &RackPreset,
        folder: Option<&Path>,
        rate: u32,
        sounds: &Offline,
    ) -> Result<Records, String> {
        let mut records = Records::new();
        for sample in preset.samples() {
            let about = sample.about().clone();
            let hash = about.hash.clone();
            if records.contains_key(&hash) {
                continue;
            }
            let folder = folder.ok_or("there is nowhere to keep the sample")?;
            let path = folder.join(format!("{:016x}.wav", Id::new().get()));
            let (draft, mut file) = Draft::create(path).map_err(|e| e.to_string())?;
            file.write_all(sample.bytes())
                .and_then(|()| sound::make_last(&file))
                .map_err(|e| e.to_string())?;
            drop(file);
            let view = sounds.read_rack_sample(&about, &draft.path, rate)?;
            // An import from outside the song may go away tomorrow.
            // Only reuse a copy we already own.
            let existing = sounds
                .existing(&hash)
                .filter(|p| p.parent() == Some(folder));
            records.insert(
                hash,
                Self {
                    view,
                    about,
                    existing,
                    draft,
                },
            );
        }
        Ok(records)
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn a_name_in_use_is_neither_written_nor_removed() {
        let file = std::env::temp_dir().join(format!("occupied-{}.wav", Id::new()));
        fs::write(&file, b"somebody else's take").unwrap();
        assert!(
            matches!(Draft::new(file.clone(), 48_000), Err(e) if e.kind() == io::ErrorKind::AlreadyExists)
        );
        assert_eq!(fs::read(&file).unwrap(), b"somebody else's take");
        fs::remove_file(&file).unwrap();
        let (made, mut wave) = Draft::new(file.clone(), 48_000).unwrap();
        wave.write(&[[0.0; 2]]).unwrap();
        // Simulate a refusal after writing but before the header can fit.
        let why = wave.finish(usize::MAX).unwrap_err();
        assert_eq!(why.kind(), io::ErrorKind::FileTooLarge);
        assert!(file.exists());
        drop(made);
        assert!(!file.exists());
    }
}
