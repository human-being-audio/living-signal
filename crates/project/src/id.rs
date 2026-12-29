use std::{
    fmt,
    hash::{BuildHasher, RandomState},
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

/// What tells one part of a song from all others, for as long as the song is
/// around. It never changes, whatever is moved, renamed or deleted around it.
///
/// It is 64 random bits, so parts that two people add to two copies of a song are
/// different parts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(u64);

impl Id {
    /// No part has this one.
    pub const NOBODY: Self = Self(0);

    /// The master has the same one in every song, because there is only ever one.
    pub(crate) const MASTER: Self = Self(1);

    /// One that nothing else has.
    #[must_use]
    pub fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let made = MADE.fetch_add(1, Relaxed);
        Self(RandomState::new().hash_one(made).max(2))
    }

    /// The same as a number, for those who know nothing of songs.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl Id {
    /// The one with this number, which came from [`Self::get`].
    #[must_use]
    pub const fn numbered(number: u64) -> Self {
        Self(number)
    }
}

/// A new one, so that no part is ever without.
impl Default for Id {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Serialize for Id {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        let is_plain = text.len() == 16 && text.bytes().all(|letter| letter.is_ascii_hexdigit());
        let read = u64::from_str_radix(&text, 16).ok().filter(|_| is_plain);
        let read = read.ok_or_else(|| D::Error::custom(format_args!("{text:?} is not an id")))?;
        Ok(Self(read))
    }
}
