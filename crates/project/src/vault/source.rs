//! Hold the selected record until the keeper has its replacement.
//! The lock excludes other keepers. Check the contents too. A retry
//! may be much later than the first attempt.

use std::{fs::File, io::Read};

use super::{LARGEST, Lost, OpenError, Unsaved, read_text, remove};

#[derive(Debug)]
pub struct RecoverySource {
    record: Lost,
    hash: String,
}

impl Lost {
    /// Read the work and keep its lock for the session that restores it.
    ///
    /// # Errors
    /// The work cannot be read. It stays on disk.
    pub fn resume(self) -> Result<(RecoverySource, Unsaved), OpenError> {
        let text = read_text(&self.place.kept)?;
        let work = self.decode_record(&text)?;
        let source = RecoverySource {
            record: self,
            hash: sound::hash(text.as_bytes()),
        };
        Ok((source, work))
    }
}

impl RecoverySource {
    /// Time of the original checkpoint, if the system knows.
    #[must_use]
    pub fn written(&self) -> Option<std::time::SystemTime> {
        self.record.written()
    }

    /// Whether the original still holds the bytes we read. Only rely
    /// on it when an otherwise redundant fallback would hide its take.
    #[must_use]
    pub fn unchanged(&self) -> bool {
        self.matches_record() == Some(true)
    }

    /// Absence is distinct from a changed or unreadable record. Never
    /// follow a replacement link to check its target as the original.
    fn matches_record(&self) -> Option<bool> {
        let path = &self.record.place.kept;
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Ok(m) if m.is_file() && m.len() <= LARGEST => Some(
                File::open(path)
                    .and_then(|f| sound::hash_of(f.take(LARGEST + 1)))
                    .is_ok_and(|hash| hash == self.hash),
            ),
            Ok(_) | Err(_) => Some(false),
        }
    }

    /// Retire just the record that was read, after the replacement is safe.
    /// If it is already gone, only the lock remains.
    ///
    /// # Errors
    /// If the contents no longer match, or removal fails, keep the
    /// lock so a later checkpoint can try again.
    pub fn retire(self) -> Result<(), Self> {
        let place = &self.record.place;
        if let Some(same) = self.matches_record()
            && (!same || remove(&place.kept).is_err())
        {
            return Err(self);
        }
        // As with a normal close, an empty lock file can be tidied at startup.
        let _still_there = remove(&place.held);
        Ok(())
    }
}
