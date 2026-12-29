//! A list belongs to a single choice of folder. A row from an old
//! list must never select the same position in a new list.

use std::{
    collections::VecDeque,
    fs::{self, Metadata},
    path::{Path, PathBuf},
    sync::Arc,
};

use project::Id;

const ENTRIES: usize = 65_536;
const FILES: usize = 8_192;
const BYTES: usize = 8 << 20;
const DEPTH: usize = 32;
const CHANGED: &str = "The folder changed. Choose the folder again";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SoundChoice {
    list: Id,
    position: usize,
}

/// Only names for the window. Paths for reading stay with the list.
#[derive(Debug)]
pub struct Candidate {
    pub choice: SoundChoice,
    pub name: String,
    pub folder: String,
    words: String,
    path: PathBuf,
    heard: Option<String>,
}

/// Share the root and keep the choice valid for a reader, even if
/// another folder is opened while the file is on its way into a song.
#[derive(Clone, Debug)]
pub(crate) struct Pick {
    root: Arc<Path>,
    pub(crate) path: PathBuf,
    pub(crate) heard: Option<String>,
}

/// The result of an explicit choice, independent of the song.
#[derive(Debug)]
pub struct Catalog {
    pub id: Id,
    pub folder: String,
    pub incomplete: bool,
    root: Arc<Path>,
    files: Vec<Candidate>,
}

fn shown(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT includes junctions.
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

fn ordinary(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_HIDDEN
        if meta.file_attributes() & 2 != 0 {
            return false;
        }
    }
    !linked(meta)
}

/// Walk from the chosen root again before each directory read or file
/// open. A chosen root can itself be hidden. Never follow a newly
/// inserted link, even if its target is still somewhere in the tree.
fn check(root: &Path, end: &Path, file: bool) -> Result<(), String> {
    let tail = end.strip_prefix(root).map_err(|_| CHANGED)?;
    let mut path = PathBuf::new();
    for part in root.components() {
        path.push(part);
        if let std::path::Component::Normal(_) = part {
            let meta = fs::symlink_metadata(&path).map_err(|why| why.to_string())?;
            if linked(&meta) || !meta.is_dir() {
                return Err(CHANGED.into());
            }
        }
    }
    for name in tail {
        path.push(name);
        let meta = fs::symlink_metadata(&path).map_err(|why| why.to_string())?;
        let right = if file && path == end {
            meta.is_file()
        } else {
            meta.is_dir()
        };
        if !ordinary(&meta) || !right {
            return Err(CHANGED.into());
        }
    }
    Ok(())
}

impl Pick {
    pub(crate) fn check(&self) -> Result<(), String> {
        check(&self.root, &self.path, true)
    }
}

impl Catalog {
    pub(super) fn scan(folder: &Path, cancelled: impl Fn() -> bool) -> Result<Self, String> {
        let root = folder.canonicalize().map_err(|why| why.to_string())?;
        let mut list = Self {
            id: Id::new(),
            folder: shown(root.file_name().map_or(&root, Path::new)),
            root: root.clone().into(),
            files: Vec::new(),
            incomplete: false,
        };
        let mut queue = VecDeque::from([(root.clone(), 0)]);
        let (mut entries, mut bytes) = (ENTRIES, BYTES);
        'walk: while let Some((here, depth)) = queue.pop_front() {
            if cancelled() {
                break;
            }
            if check(&root, &here, false).is_err() {
                list.incomplete = true;
                continue;
            }
            let contents = match fs::read_dir(&here) {
                Ok(contents) => contents,
                Err(why) if here == root => return Err(why.to_string()),
                Err(_) => {
                    list.incomplete = true;
                    continue;
                }
            };
            for item in contents {
                if entries == 0 || cancelled() {
                    list.incomplete = true;
                    break 'walk;
                }
                entries -= 1;
                let Ok(entry) = item else {
                    list.incomplete = true;
                    continue;
                };
                let name = entry.file_name();
                if name.as_encoded_bytes().starts_with(b".") {
                    continue;
                }
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    list.incomplete = true;
                    continue;
                };
                if !ordinary(&meta) {
                    continue;
                }
                let wav = meta.is_file()
                    && path.extension().is_some_and(|s| {
                        s.eq_ignore_ascii_case("wav") || s.eq_ignore_ascii_case("wave")
                    });
                if !(wav || meta.is_dir()) {
                    continue;
                }
                let Some(left) = bytes.checked_sub(path.as_os_str().len()) else {
                    list.incomplete = true;
                    break 'walk;
                };
                bytes = left;
                if meta.is_dir() {
                    if depth < DEPTH {
                        queue.push_back((path, depth + 1));
                    } else {
                        list.incomplete = true;
                    }
                } else if list.files.len() == FILES {
                    list.incomplete = true;
                    break 'walk;
                } else {
                    list.found(path, &here, Path::new(&name));
                }
            }
        }
        list.order();
        Ok(list)
    }

    fn found(&mut self, path: PathBuf, here: &Path, name: &Path) {
        let folder = shown(here.strip_prefix(&self.root).unwrap_or(here));
        let name = shown(name);
        self.files.push(Candidate {
            choice: SoundChoice {
                list: self.id,
                position: 0,
            },
            words: format!("{folder}/{name}").to_lowercase(),
            name,
            folder,
            path,
            heard: None,
        });
    }

    fn order(&mut self) {
        self.files
            .sort_unstable_by(|a, b| a.words.cmp(&b.words).then_with(|| a.path.cmp(&b.path)));
        for (position, file) in self.files.iter_mut().enumerate() {
            file.choice.position = position;
        }
    }

    /// The results in folder and file order. Each word must occur.
    pub fn matching(&self, query: &str) -> impl Iterator<Item = &Candidate> {
        let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
        self.files
            .iter()
            .filter(move |file| words.iter().all(|word| file.words.contains(word)))
    }

    #[must_use]
    pub fn get(&self, choice: SoundChoice) -> Option<&Candidate> {
        if choice.list != self.id {
            return None;
        }
        self.files.get(choice.position)
    }

    pub(super) fn pick(&self, choice: SoundChoice) -> Option<Pick> {
        let file = self.get(choice)?;
        Some(Pick {
            root: Arc::clone(&self.root),
            path: file.path.clone(),
            heard: file.heard.clone(),
        })
    }

    pub(super) fn heard(&mut self, choice: SoundChoice, hash: String) {
        if choice.list == self.id
            && let Some(file) = self.files.get_mut(choice.position)
        {
            file.heard = Some(hash);
        }
    }
}
