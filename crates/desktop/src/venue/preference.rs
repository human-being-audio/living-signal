//! Keep only a frame count and an output, each in a file of its own. The
//! microphone and its monitor are forgotten.
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use studio::{Buffer, Destination, Pair};

/// Something that can be asked of the sound card.
pub(super) trait Kept: Clone + Default + PartialEq {
    /// How many bytes it takes at most. Anything longer isn't ours.
    const LONGEST: u64;

    fn read(words: &str) -> Option<Self>;

    fn written(&self) -> String;
}

impl Kept for Buffer {
    const LONGEST: u64 = 4;

    fn read(words: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|buffer| buffer.written() == words)
    }

    fn written(&self) -> String {
        self.frames().to_string()
    }
}

/// The number of the left channel, the id of the output and its name, each on a line.
/// Nothing at all is the output of the system.
impl Kept for Destination {
    const LONGEST: u64 = 1_024;

    fn read(words: &str) -> Option<Self> {
        if words.is_empty() {
            return Some(Self::System);
        }
        let mut lines = words.split('\n');
        let left: u16 = lines.next()?.parse().ok()?;
        let [output, name] = [lines.next()?, lines.next()?].map(str::to_owned);
        let is_plain = |words: &str| !words.is_empty() && !words.chars().any(char::is_control);
        let to = Self::Pair(Pair {
            first: left.checked_sub(1).filter(|first| first % 2 == 0)?,
            output: Some(output).filter(|output| is_plain(output))?,
            name: Some(name).filter(|name| is_plain(name))?,
        });
        Some(to).filter(|to| to.written() == words)
    }

    fn written(&self) -> String {
        self.pair().map_or_else(String::new, |pair| {
            let left = u32::from(pair.first) + 1;
            format!("{left}\n{}\n{}", pair.output, pair.name)
        })
    }
}

#[derive(Debug, Default)]
pub(super) struct Preference<T> {
    pub(super) request: T,
    confirmed: T,
    first: T,
    file: Option<PathBuf>,
}

impl<T: Kept> Preference<T> {
    pub(super) fn read(file: PathBuf) -> Self {
        let first: T = read(&file).unwrap_or_default();
        Self {
            request: first.clone(),
            confirmed: first.clone(),
            first,
            file: Some(file),
        }
    }

    /// Keep the request, even when this device rounded it up or down.
    pub(super) fn confirm(&mut self, frames: u32) {
        if frames != 0 {
            self.confirmed.clone_from(&self.request);
        }
    }

    /// Only at quit. A failed attempt leaves the old preference alone.
    pub(super) fn save(&self) -> io::Result<()> {
        let Some(file) = self.file.as_ref().filter(|_| self.first != self.confirmed) else {
            return Ok(());
        };
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let part = file.with_extension(format!("{}.part", project::Id::new()));
        let mut writing = File::create_new(&part)?;
        let written = write!(writing, "{}", self.confirmed.written())
            .and_then(|()| sound::make_last(&writing));
        drop(writing);
        let result = written.and_then(|()| fs::rename(&part, file));
        if result.is_err() {
            let _gone = fs::remove_file(part);
        }
        result
    }
}

fn read<T: Kept>(path: &Path) -> Option<T> {
    let mut words = String::new();
    let file = File::open(path).ok()?;
    let length = file.take(T::LONGEST + 1).read_to_string(&mut words).ok()?;
    T::read(&words).filter(|_| length as u64 <= T::LONGEST)
}
