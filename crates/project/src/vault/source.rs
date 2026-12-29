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

    /// Retire just the record that was read, after the replacement is safe.
    ///
    /// # Errors
    /// If the contents no longer match, or removal fails, keep the
    /// lock so a later checkpoint can try again.
    pub fn retire(self) -> Result<(), Self> {
        let place = &self.record.place;
        let path = &place.kept;
        let same = path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= LARGEST)
            && File::open(path)
                .and_then(|f| sound::hash_of(f.take(LARGEST + 1)))
                .is_ok_and(|hash| hash == self.hash);
        if !same || remove(path).is_err() {
            return Err(self);
        }
        // As with a normal close, an empty lock file can be tidied at startup.
        let _still_there = remove(&place.held);
        Ok(())
    }
}
