//! Files that only their owner can read. What a microphone hears is nobody else's business.

use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    hash::{BuildHasher, RandomState},
    io,
    path::{Path, PathBuf},
};

/// Make a file that isn't there yet. If anything has its name, also a link to somewhere
/// else, it is left alone and this fails.
pub(crate) fn create(path: &Path) -> io::Result<File> {
    let mut private = OpenOptions::new();
    private.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut private, 0o600);
    private.open(path)
}

/// A name beside a file that nobody can know beforehand, for as long as it isn't whole.
pub(crate) fn part(path: &Path) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(format!(".{:016x}.part", RandomState::new().hash_one(0)));
    name.into()
}
