//! Which sound files have been read or written already, so that nobody has to read them
//! once more just to know what is in them. An hour of sound takes about half a second,
//! and a slow disk takes far longer than that.

use std::{
    collections::HashMap,
    fs::{self, File, Metadata},
    io::{self, ErrorKind, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::SystemTime,
};

use crate::file::TOO_LARGE;

/// How long a file is, and when it was changed the last time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp(u64, SystemTime);

impl Stamp {
    /// `None` if the system doesn't say, and then a file has to be read every time.
    fn of(about: &Metadata) -> Option<Self> {
        Some(Self(about.len(), about.modified().ok()?))
    }
}

/// A replacement can have the same length and modification time. Identify
/// the file on its volume too. Keep no extra open files in the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    stamp: Stamp,
    volume: u64,
    index: u64,
}

impl Key {
    #[cfg(unix)]
    fn from_metadata(about: &Metadata) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        (about.ino() != 0).then_some(Self {
            stamp: Stamp::of(about)?,
            volume: about.dev(),
            index: about.ino(),
        })
    }

    #[cfg(unix)]
    fn opened(_: &File, about: &Metadata) -> Option<Self> {
        Self::from_metadata(about)
    }

    #[cfg(windows)]
    fn opened(file: &File, about: &Metadata) -> Option<Self> {
        let info = winapi_util::file::information(file).ok()?;
        (info.file_index() != 0).then_some(Self {
            stamp: Stamp::of(about)?,
            volume: info.volume_serial_number(),
            index: info.file_index(),
        })
    }

    // On other systems an unknown identity always means a fresh read.
    #[cfg(not(any(unix, windows)))]
    fn opened(_: &File, _: &Metadata) -> Option<Self> {
        None
    }

    #[cfg(unix)]
    fn at(path: &Path) -> Option<Self> {
        let about = fs::metadata(path).ok()?;
        length(&about).ok()?;
        Self::from_metadata(&about)
    }

    #[cfg(windows)]
    fn at(path: &Path) -> Option<Self> {
        SoundFile::open(path).ok()?.key
    }

    #[cfg(not(any(unix, windows)))]
    fn at(_: &Path) -> Option<Self> {
        None
    }
}

/// A file that stays open. It can be read for as long as nobody changes it, whatever becomes
/// of its name.
#[derive(Debug)]
pub struct SoundFile {
    file: File,
    length: u64,
    stamp: Option<Stamp>,
    key: Option<Key>,
    cancelled: Option<Arc<AtomicBool>>,
}

impl SoundFile {
    /// Open a file that can be a sound.
    ///
    /// # Errors
    /// It isn't there, or can't be a sound.
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::open_within(path, Checked::LARGEST)
    }

    fn open_within(path: &Path, limit: u64) -> io::Result<Self> {
        // This comes first, because even opening it can take for ever.
        length_within(&fs::metadata(path)?, limit)?;
        Self::from_file(File::open(path)?, limit)
    }

    pub(crate) fn from_file(file: File, limit: u64) -> io::Result<Self> {
        let about = file.metadata()?;
        Ok(Self {
            length: length_within(&about, limit)?,
            stamp: Stamp::of(&about),
            key: Key::opened(&file, &about),
            cancelled: None,
            file,
        })
    }

    /// Read a freshly opened file once and check it before accepting the hash.
    pub(crate) fn digest(&self) -> io::Result<String> {
        let hash = hash_within(&self.file, self.length)?;
        self.check()?;
        Ok(hash)
    }

    /// Stop an optional search between disk reads. An input already in
    /// progress must return first. Ordinary playback never sets this.
    pub fn cancel_when(&mut self, flag: Arc<AtomicBool>) {
        self.cancelled = Some(flag);
    }

    /// How many bytes it has.
    #[must_use]
    pub const fn length(&self) -> u64 {
        self.length
    }

    fn check(&self) -> io::Result<()> {
        let about = self.file.metadata()?;
        if about.len() == self.length && Stamp::of(&about) == self.stamp {
            Ok(())
        } else {
            Err(io::Error::new(ErrorKind::InvalidData, CHANGED))
        }
    }
}

impl Read for SoundFile {
    /// What has been read is only good if the file is still the same afterwards.
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self
            .cancelled
            .as_ref()
            .is_some_and(|flag| flag.load(Relaxed))
        {
            return Err(io::Error::other("reading stopped"));
        }
        let count = self.file.read(out)?;
        self.check()?;
        Ok(count)
    }
}

impl Seek for SoundFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

/// What is in the files that somebody has read or written, by where they are. Every copy
/// knows what the others do, on any thread.
///
/// A hash belongs to the same file at the same size and time of change.
#[derive(Clone, Debug, Default)]
pub struct Checked(Arc<Mutex<HashMap<PathBuf, (Key, String)>>>);

/// What is said of a file that isn't what it was a moment ago.
pub(crate) const CHANGED: &str = "the file has changed since";

/// How long a file is that can be a sound.
pub(crate) fn length(about: &Metadata) -> io::Result<u64> {
    length_within(about, Checked::LARGEST)
}

fn length_within(about: &Metadata, limit: u64) -> io::Result<u64> {
    // Opening a pipe or a device could wait for ever.
    if !about.is_file() {
        return Err(io::Error::other("this is not a file"));
    }
    if about.len() > limit {
        return Err(io::Error::other(TOO_LARGE));
    }
    Ok(about.len())
}

/// The hash of something that has to be this long. One that has grown is read no further,
/// because it may never end.
fn hash_within(file: impl Read, length: u64) -> io::Result<String> {
    // One more than there should be, so that it shows.
    let mut file = file.take(length.saturating_add(1));
    let hash = sound::hash_of(&mut file)?;
    if file.limit() == 1 {
        Ok(hash)
    } else {
        Err(io::Error::other(CHANGED))
    }
}

/// The same with all of it.
fn all_within(file: impl Read, length: u64) -> io::Result<Vec<u8>> {
    let mut bytes = vec![];
    let read = file
        .take(length.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if read as u64 == length {
        Ok(bytes)
    } else {
        Err(io::Error::other(CHANGED))
    }
}

impl Checked {
    /// The largest file that anybody reads as a sound. A WAV file can't say that it is any
    /// longer.
    pub const LARGEST: u64 = u32::MAX as u64 + 8;

    /// The largest file that anybody has in memory as a whole.
    pub const WHOLE: u64 = 1 << 28;

    /// Use the file identity and stamp from before the read, even when a
    /// finished copy has since been renamed to its place beside the song.
    pub fn remember(&self, path: &Path, file: &SoundFile, hash: &str) {
        if let Some(key) = file.key {
            let mut files = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            files.insert(path.to_owned(), (key, hash.to_owned()));
        }
    }

    /// The hash of a file, if it is known. This doesn't read it.
    #[must_use]
    pub fn known(&self, path: &Path) -> Option<String> {
        self.with(path, Key::at(path)?)
    }

    fn with(&self, path: &Path, key: Key) -> Option<String> {
        let files = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (known, hash) = files.get(path)?;
        (*known == key).then(|| hash.clone())
    }

    /// The hash of a file, which is only read if it isn't known. That can take seconds.
    ///
    /// # Errors
    /// It can't be read, can't be a sound, or has changed meanwhile.
    pub fn hash_of(&self, path: &Path) -> io::Result<String> {
        if let Some(hash) = self.known(path) {
            return Ok(hash);
        }
        let file = SoundFile::open(path)?;
        let hash = file.digest()?;
        self.remember(path, &file, &hash);
        Ok(hash)
    }

    /// The hash of a file that is open, which is only read if that isn't known. It is at its
    /// beginning afterwards.
    ///
    /// # Errors
    /// It can't be read, or has changed since it was opened.
    pub fn hash(&self, path: &Path, file: &mut SoundFile) -> io::Result<String> {
        file.check()?;
        let known = file.key.and_then(|key| self.with(path, key));
        let hash = if let Some(hash) = known {
            hash
        } else {
            file.rewind()?;
            let length = file.length;
            let hash = hash_within(&mut *file, length)?;
            file.check()?;
            self.remember(path, file, &hash);
            hash
        };
        file.rewind()?;
        Ok(hash)
    }

    /// All of a file, and its hash.
    ///
    /// # Errors
    /// The same as for [`Self::hash_of`], and it can't be larger than [`Self::WHOLE`].
    pub fn read(&self, path: &Path) -> io::Result<(Vec<u8>, String)> {
        let file = SoundFile::open_within(path, Self::WHOLE)?;
        let bytes = all_within(&file.file, file.length)?;
        file.check()?;
        let hash = sound::hash(&bytes);
        self.remember(path, &file, &hash);
        Ok((bytes, hash))
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    // The hashes of "one" and "two", as given by shasum -a 256.
    const ONE: &str = "7692c3ad3540bb803c020b3aee66cd8887123234ea0c6e7143c0add73ff431ed";
    const TWO: &str = "3fc4ccfe745870e2c0d99f71f30ff0656c8dedd41cc1d7d3d376b0dbe685e2f3";

    /// A folder that goes when this does.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("checked-{}", crate::Id::new()));
            fs::create_dir(&path).expect("there is no such folder yet");
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).expect("its own folder");
        }
    }

    #[test]
    fn a_cancelled_reader_cannot_use_or_remember_an_unfinished_file() {
        let folder = Folder::new();
        let path = folder.0.join("Held.wav");
        fs::write(&path, "three").unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let mut file = SoundFile::open(&path).unwrap();
        file.cancel_when(Arc::clone(&stop));
        let mut first = [0; 2];
        file.read_exact(&mut first).unwrap();
        assert_eq!(&first, b"th");
        stop.store(true, Relaxed);
        let checked = Checked::default();
        let why = checked.hash(&path, &mut file).unwrap_err();
        assert_eq!(why.kind(), ErrorKind::Other);
        assert_eq!(checked.known(&path), None);
        let mut other = SoundFile::open(&path).unwrap();
        assert_eq!(
            checked.hash(&path, &mut other).unwrap(),
            sound::hash(b"three")
        );
    }

    // Two different files can have the same size and modification time.
    // Make that happen even on a disk with a fine clock.
    fn replace(path: &Path) -> io::Result<()> {
        let old = fs::metadata(path)?;
        fs::rename(path, path.with_file_name("Two.wav"))?;
        fs::write(path, "two")?;
        File::options()
            .write(true)
            .open(path)?
            .set_modified(old.modified()?)?;
        let new = fs::metadata(path)?;
        assert_eq!(new.len(), old.len());
        assert_eq!(new.modified()?, old.modified()?);
        Ok(())
    }

    #[test]
    fn a_file_that_is_open_is_read_until_somebody_changes_it() {
        let folder = Folder::new();
        let path = folder.0.join("One.wav");
        fs::write(&path, "one").unwrap();
        let checked = Checked::default();
        let mut file = SoundFile::open(&path).unwrap();
        assert_eq!(file.length(), 3);
        assert_eq!(checked.hash(&path, &mut file).unwrap(), ONE);
        assert_eq!(checked.known(&path).as_deref(), Some(ONE));
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "one", "from the beginning");
        // Another name is nothing to it, and neither is another file that has its own.
        replace(&path).unwrap();
        assert_eq!(checked.known(&path), None);
        file.rewind().unwrap();
        text.clear();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "one");
        // The new one has another hash, and what is known of the old one isn't that.
        let mut new = SoundFile::open(&path).unwrap();
        assert_eq!(checked.hash(&path, &mut new).unwrap(), TWO);
        assert_eq!(checked.known(&path).as_deref(), Some(TWO));
        assert_eq!(checked.hash(&path, &mut file).unwrap(), ONE);
        assert_eq!(checked.hash_of(&path).unwrap(), TWO);
        // As many bytes as before, and then more, at another time.
        for (words, seconds) in [("eno", 10), ("more", 20)] {
            let mut file = SoundFile::open(&path).unwrap();
            fs::write(&path, words).unwrap();
            let later = SystemTime::now() + std::time::Duration::from_secs(seconds);
            let changed = File::options().write(true).open(&path).unwrap();
            changed.set_modified(later).unwrap();
            let error = file.read(&mut [0; 2]).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidData);
            assert_eq!(error.to_string(), CHANGED);
            let error = checked.hash(&path, &mut file).unwrap_err();
            assert_eq!(error.to_string(), CHANGED);
        }
    }

    #[test]
    fn saving_does_not_accept_a_replacement_with_the_same_size_and_time() {
        let folder = Folder::new();
        let song = folder.0.join("jam.song");
        let sound = crate::Sound::new(Path::new("One.wav"), ONE.into(), (48_000, 100, 1));
        let path = sound.beside(&song).unwrap();
        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(&path, "one").unwrap();
        let checked = Checked::default();
        let sounds = [(sound, vec![])];
        assert_eq!(
            crate::gather(&sounds, &song, &checked),
            crate::Gathered::default()
        );
        assert_eq!(checked.known(&path).as_deref(), Some(ONE));
        replace(&path).unwrap();
        assert_eq!(
            crate::gather(&sounds, &song, &checked),
            crate::Gathered {
                left: vec![("One".into(), "the file has something else in it now".into())],
                moved: vec![],
            }
        );
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(checked.known(&path).as_deref(), Some(TWO));
    }

    #[test]
    fn neither_a_short_read_nor_a_completed_write_can_speak_for_a_replacement() {
        let folder = Folder::new();
        let path = folder.0.join("One.wav");
        fs::write(&path, "one").unwrap();
        let original = SoundFile::open(&path).unwrap();
        let checked = Checked::default();
        assert_eq!(checked.read(&path).unwrap(), (b"one".to_vec(), ONE.into()));
        assert_eq!(checked.known(&path).as_deref(), Some(ONE));
        replace(&path).unwrap();
        assert_eq!(checked.known(&path), None);
        checked.remember(&path, &original, ONE);
        assert_eq!(checked.known(&path), None);
        assert_eq!(checked.hash_of(&path).unwrap(), TWO);

        // A verified copy can change before its hash reaches the cache.
        let verified = SoundFile::open(&path).unwrap();
        assert_eq!(verified.digest().unwrap(), TWO);
        fs::write(&path, "later").unwrap();
        checked.remember(&path, &verified, TWO);
        assert_eq!(checked.known(&path), None);
    }

    #[test]
    fn a_file_is_read_as_far_as_it_said_and_no_further() {
        assert_eq!(hash_within(&b"one"[..], 3).unwrap(), ONE);
        assert_eq!(all_within(&b"one"[..], 3).unwrap(), b"one");
        // It has grown or shrunk since somebody asked how long it is.
        for length in [0, 2, 4, 1 << 40] {
            let error = hash_within(&b"one"[..], length).unwrap_err();
            assert_eq!(error.to_string(), CHANGED, "{length}");
            let error = all_within(&b"one"[..], length).unwrap_err();
            assert_eq!(error.to_string(), CHANGED, "{length}");
        }
        // This one never ends.
        let error = hash_within(io::repeat(7), 100_000).unwrap_err();
        assert_eq!(error.to_string(), CHANGED);
        let error = all_within(io::repeat(7), 100_000).unwrap_err();
        assert_eq!(error.to_string(), CHANGED);
    }
}
