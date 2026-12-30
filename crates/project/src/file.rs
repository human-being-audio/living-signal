use std::{
    error::Error,
    ffi::OsString,
    fmt,
    fs::{self, File, Permissions},
    hash::{BuildHasher, RandomState},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use crate::{OpenError, Opened, Project};

/// The largest song that is read or written. It holds notes, not sound, but some plugins
/// remember a lot: one may keep 256 MiB, which is a third more as text.
pub(crate) const LARGEST: u64 = 1 << 30;

pub(crate) const TOO_LARGE: &str = "the file is too large";

/// The exact bytes opened or saved, before repairs or later edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SongRevision(String);

impl SongRevision {
    fn of(text: &str) -> Self {
        Self(sound::hash(text.as_bytes()))
    }

    pub(crate) fn read(text: &str) -> Option<Self> {
        (text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| Self(text.to_owned()))
    }

    pub(crate) fn text(&self) -> &str {
        &self.0
    }
}

/// Why a project was not saved. The file that was there is as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// This window no longer knows the version on disk.
    Changed,
    /// Something is there that we could not have read, so it isn't ours to
    /// replace.
    WouldOverwrite(OpenError),
    /// It could not be opened again.
    Broken(OpenError),
    File(String),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Changed => f.write_str(
                "The song on disk has changed or is missing. Use Save As to keep both versions.",
            ),
            Self::WouldOverwrite(error) => write!(f, "the file there was left alone: {error}"),
            Self::Broken(error) => write!(f, "the song could not be opened again: {error}"),
            Self::File(reason) => f.write_str(reason),
        }
    }
}

impl Error for SaveError {}

/// Open a project, which may come from anyone. What is wrong with it is left out or set
/// back.
///
/// # Errors
/// It is not a song, or one that is not for us.
pub fn open(path: &Path) -> Result<Opened, OpenError> {
    Project::read(&read_text(path)?)
}

/// Read a song and remember the same bytes for the next Save.
///
/// # Errors
/// As for [`open`].
pub fn open_revision(path: &Path) -> Result<(Opened, SongRevision), OpenError> {
    let text = read_text(path)?;
    Ok((Project::read(&text)?, SongRevision::of(&text)))
}

/// The text of a file that may come from anyone.
pub(crate) fn read_text(path: &Path) -> Result<String, OpenError> {
    let failed = |error: io::Error| OpenError::File(error.to_string());
    let about = fs::metadata(path).map_err(failed)?;
    // Opening a pipe or a device could wait for ever.
    if !about.is_file() {
        return Err(OpenError::File("this is not a file".into()));
    }
    if about.len() > LARGEST {
        return Err(OpenError::File(TOO_LARGE.into()));
    }
    let mut text = String::new();
    let file = File::open(path).map_err(failed)?;
    let read = file.take(LARGEST + 1).read_to_string(&mut text);
    match read {
        Ok(length) if length as u64 > LARGEST => Err(OpenError::File(TOO_LARGE.into())),
        Ok(_) => Ok(text),
        Err(error) if error.kind() == ErrorKind::InvalidData => Err(OpenError::NotASong),
        Err(error) => Err(failed(error)),
    }
}

/// Save a project, keeping the version before it beside it as `.bak`. At every
/// moment there is a whole file at `path`: the old one, or the new one. Both
/// keep the permissions that the old one had.
///
/// # Errors
/// The project was not saved, and the file that was there is untouched.
pub fn save(path: &Path, project: &Project) -> Result<(), SaveError> {
    save_revision(path, project, None).map(drop)
}

/// Save and return the revision of the bytes written. For an ordinary
/// Save, supply the revision this window opened or last saved. Only a
/// chosen destination can start without one.
///
/// # Errors
/// As for [`save`]. A different or missing original stops an ordinary Save.
pub fn save_revision(
    path: &Path,
    project: &Project,
    previous: Option<&SongRevision>,
) -> Result<SongRevision, SaveError> {
    save_within(LARGEST, path, project, previous)
}

fn save_within(
    most: u64,
    path: &Path,
    project: &Project,
    previous: Option<&SongRevision>,
) -> Result<SongRevision, SaveError> {
    let text = project.to_text();
    if text.len() as u64 > most {
        return Err(SaveError::Broken(OpenError::File(TOO_LARGE.into())));
    }
    Project::from_text(&text).map_err(SaveError::Broken)?;
    save_text(
        path,
        &text,
        |old| Project::read(old).map(|_| ()),
        "the song is locked",
        previous,
    )?;
    Ok(SongRevision::of(&text))
}

/// Replace only something of the same kind, with one whole backup.
pub(crate) fn save_text(
    path: &Path,
    text: &str,
    check: impl FnOnce(&str) -> Result<(), OpenError>,
    locked: &str,
    previous: Option<&SongRevision>,
) -> Result<(), SaveError> {
    let failed = |error: io::Error| SaveError::File(error.to_string());
    if let Err(error) = fs::symlink_metadata(path)
        && error.kind() == ErrorKind::NotFound
    {
        if previous.is_some() {
            return Err(SaveError::Changed);
        }
        return replace(path, text.as_bytes(), None).map_err(failed);
    }
    // A link is followed once, so that it is still a link afterwards and
    // everything below is about the same file.
    let path = &fs::canonicalize(path).map_err(failed)?;
    let before = read_text(path).map_err(SaveError::WouldOverwrite)?;
    if previous.is_some_and(|known| known != &SongRevision::of(&before)) {
        return Err(SaveError::Changed);
    }
    check(&before).map_err(SaveError::WouldOverwrite)?;
    let permissions = fs::metadata(path).map_err(failed)?.permissions();
    if permissions.readonly() {
        return Err(SaveError::File(locked.into()));
    }
    let backup = beside(path, ".bak");
    replace(&backup, before.as_bytes(), Some(permissions.clone())).map_err(failed)?;
    replace(path, text.as_bytes(), Some(permissions)).map_err(failed)
}

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(ending);
    name.into()
}

/// Write a file under another name, make sure it has reached the disk, and only
/// then give it its own.
fn replace(path: &Path, contents: &[u8], permissions: Option<Permissions>) -> io::Result<()> {
    let (part, file) = create(path, permissions.is_some())?;
    settle(path, &part, file, contents, permissions)
}

/// The same for a file that only its owner can read.
pub(crate) fn replace_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    replace_private_as(path, path, contents)
}

/// The same, with the other name made from that of a file in the same folder.
pub(crate) fn replace_private_as(part_of: &Path, path: &Path, contents: &[u8]) -> io::Result<()> {
    let (part, file) = create(part_of, true)?;
    settle(path, &part, file, contents, None)
}

fn settle(
    path: &Path,
    part: &Path,
    mut file: File,
    contents: &[u8],
    permissions: Option<Permissions>,
) -> io::Result<()> {
    let written = file.write_all(contents).and_then(|()| {
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        sound::make_last(&file)
    });
    drop(file);
    let done = written.and_then(|()| fs::rename(part, path));
    if done.is_err() {
        // There is nothing in it that is not also here.
        let _already_gone = fs::remove_file(part);
    }
    done
}

/// What a file is called until all of it is there. The name can't be guessed.
pub(crate) fn part(of: &Path) -> PathBuf {
    let name = RandomState::new().hash_one(std::process::id());
    beside(of, &format!(".{name:016x}.part"))
}

/// A new file next to where it will end up. Its name can't be guessed, and
/// nothing that is already there is opened, so it is always ours.
fn create(beside_this: &Path, private: bool) -> io::Result<(PathBuf, File)> {
    let part = part(beside_this);
    let file = if private {
        create_private(&part)?
    } else {
        File::create_new(&part)?
    };
    Ok((part, file))
}

/// A new file that only its owner can read, where the system has such a thing.
pub(crate) fn create_private(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// `WebAssembly` has no files to try this on.
#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn a_song_too_large_to_open_again_is_not_saved() {
        let folder = std::env::temp_dir().join(format!("sizing-{}", std::process::id()));
        fs::create_dir_all(&folder).expect("there is room");
        let path = folder.join("jam.song");
        let named = |name: &str| Project {
            name: name.into(),
            ..Project::default()
        };
        let most = named("good").to_text().len() as u64;
        assert_eq!(
            save_within(most, &path, &named("good"), None).map(drop),
            Ok(())
        );
        let refused = save_within(most, &path, &named("a longer one"), None);
        assert!(matches!(refused, Err(SaveError::Broken(_))), "{refused:?}");
        assert_eq!(fs::read_dir(&folder).map(Iterator::count).ok(), Some(1));
        assert_eq!(open(&path).map(|opened| opened.project), Ok(named("good")));
        fs::remove_dir_all(&folder).expect("it is ours");
    }
}
