//! Which private files can be retired after replacing a recovery record.

use std::{collections::HashSet, path::PathBuf};

use serde::Deserialize;

use super::{FORMAT, KEPT, VERSION, Vault, fs, read_text};
use crate::Id;

/// Read just the references. A song can have millions of notes.
/// Nothing here opens the paths in a record or adds a deletion candidate.
#[derive(Deserialize)]
struct References {
    format: String,
    version: u64,
    #[serde(rename = "project")]
    _project: serde::de::IgnoredAny,
    sounds: std::collections::BTreeMap<String, PathBuf>,
    tapes: std::collections::BTreeMap<u64, PathBuf>,
    #[serde(default)]
    takes: Vec<Named>,
}

#[derive(Deserialize)]
struct Named {
    id: Id,
}

impl Vault {
    /// Leave out anything another record can still need. Even a record
    /// locked by a running studio can use the same file. If any record
    /// cannot be checked, return `None` and leave the whole batch on disk.
    #[must_use]
    pub fn unshared(
        &self,
        mut files: HashSet<PathBuf>,
        mut takes: HashSet<Id>,
    ) -> Option<(HashSet<PathBuf>, HashSet<Id>)> {
        if !files.is_empty() || !takes.is_empty() {
            self.exclude_shared(&mut files, &mut takes)?;
        }
        Some((files, takes))
    }

    /// On Discard, warn while the player is still here. Undo can
    /// postpone the real check until the song closes.
    #[must_use]
    pub fn can_check_files(&self) -> bool {
        self.exclude_shared(&mut HashSet::new(), &mut HashSet::new())
            .is_some()
    }

    fn exclude_shared(&self, files: &mut HashSet<PathBuf>, takes: &mut HashSet<Id>) -> Option<()> {
        let inspect_all = files.is_empty() && takes.is_empty();
        for entry in fs::read_dir(&self.folder).ok()? {
            let entry = entry.ok()?;
            let path = entry.path();
            if path == self.place.kept || path.extension().is_none_or(|ext| ext != KEPT) {
                continue;
            }
            if !entry.file_type().ok()?.is_file() {
                return None;
            }
            let text = read_text(&path).ok()?;
            let other: References = serde_json::from_str(&text).ok()?;
            if other.format != FORMAT || other.version != VERSION {
                return None;
            }
            for name in other.takes {
                takes.remove(&name.id);
            }
            for file in other.tapes.values().chain(other.sounds.values()) {
                files.remove(file);
            }
            if !inspect_all && files.is_empty() && takes.is_empty() {
                break;
            }
        }
        Some(())
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use crate::{Project, Unsaved};

    #[test]
    fn an_unreadable_sibling_never_authorizes_cleanup() {
        let folder = std::env::temp_dir().join(format!("siblings-{}", Id::new()));
        let current = Vault::open(&folder).unwrap();
        let other = current.beside().unwrap();
        let file = folder.join("test.tape");
        let id = Id::new();
        let candidates = || current.unshared([file.clone()].into(), [id].into());
        assert_eq!(candidates(), Some(([file.clone()].into(), [id].into())));
        let path = &other.place.kept;
        fs::create_dir(path).unwrap();
        assert_eq!(candidates(), None);
        assert!(!current.can_check_files());
        fs::remove_dir(path).unwrap();
        fs::write(path, b"{").unwrap();
        assert_eq!(candidates(), None);
        assert!(!current.can_check_files());
        fs::write(
            path,
            br#"{"format":"unsaved song","version":999,"project":{},"sounds":{},"tapes":{}}"#,
        )
        .unwrap();
        assert_eq!(candidates(), None);
        assert!(!current.can_check_files());
        fs::write(
            path,
            br#"{"format":"unsaved song","version":4,"sounds":{},"tapes":{}}"#,
        )
        .unwrap();
        assert_eq!(candidates(), None);
        assert!(!current.can_check_files());
        other.forget().unwrap();
        drop((current, other));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn unshared_files_are_the_remainder_of_the_original_candidates() {
        let folder = std::env::temp_dir().join(format!("files-{}", Id::new()));
        let current = Vault::open(&folder).unwrap();
        let other = current.beside().unwrap();
        let tape = folder.join("first.tape");
        let wave = folder.join("other.wav");
        let last = folder.join("last.wav");
        let id = Id::new();
        let candidates = || {
            current
                .unshared(
                    [tape.clone(), wave.clone(), last.clone()].into(),
                    [id].into(),
                )
                .expect("readable siblings")
        };
        let record = Unsaved {
            path: None,
            revision: None,
            project: Project::default(),
            take: None,
            before: None,
            taken: None,
            takes: vec![],
            tapes: [(1, tape.clone())].into(),
            sounds: [
                ("older".into(), wave.clone()),
                ("outside".into(), folder.join("missing.wav")),
            ]
            .into(),
        };
        other.keep(&record).unwrap();
        assert_eq!(candidates(), ([last.clone()].into(), [id].into()));
        drop(other);
        assert_eq!(candidates(), ([last.clone()].into(), [id].into()));
        let left = current.lost().pop().unwrap();
        left.discard();
        assert_eq!(
            candidates(),
            (
                [last.clone(), tape.clone(), wave.clone()].into(),
                [id].into()
            )
        );
        drop(current);
        fs::remove_dir_all(folder).unwrap();
    }
}
