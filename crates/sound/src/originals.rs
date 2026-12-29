//! Additional full-rate sources. Ordinary playback has its own storage.
//! Only file workers claim a source or wait for another worker preparing
//! the same file. A reader simply holds the resulting immutable Sound.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicUsize, Ordering},
    },
};

use super::{Body, Frame, Inside, LONGEST, Recording, STEP, Sound};

/// One shared allowance for extra PCM and indexes, including older
/// engines and exports that still own the original.
#[derive(Clone, Debug)]
pub struct Originals(Arc<Pool>);

#[derive(Debug)]
struct Pool {
    files: Mutex<BTreeMap<String, Weak<Claim>>>,
    limit: usize,
    free: AtomicUsize,
}

pub(super) struct Claim {
    owner: Arc<Pool>,
    bytes: usize,
    prepared: Mutex<Weak<Inside>>,
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.owner.free.fetch_add(self.bytes, Ordering::Release);
    }
}

/// The peak table has one entry per block. Attacks in either direction
/// are at least ten milliseconds apart, even when the two channels differ.
fn cost(file: &Recording) -> Option<usize> {
    let n = file.frames.len();
    if n == 0 || n as u64 > u64::from(file.rate) * u64::from(LONGEST) {
        return None;
    }
    let gap = file.rate.div_ceil(100) as usize;
    let indexes = n.div_ceil(gap).checked_mul(2 * size_of::<usize>())?;
    n.checked_add(n.div_ceil(STEP))?
        .checked_mul(size_of::<Frame>())?
        .checked_add(indexes)
}

impl Originals {
    /// Bound the payload in bytes and the number of different sources.
    #[must_use]
    pub fn new(bytes: usize, sources: usize) -> Self {
        Self(Arc::new(Pool {
            files: Mutex::new(BTreeMap::new()),
            limit: sources,
            free: AtomicUsize::new(bytes),
        }))
    }

    fn claim(&self, hash: &str, bytes: usize) -> Option<Arc<Claim>> {
        let mut files = self.0.files.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(claim) = files.get(hash).and_then(Weak::upgrade) {
            return (claim.bytes == bytes).then_some(claim);
        }
        files.retain(|_, claim| claim.strong_count() > 0);
        if files.len() >= self.0.limit || self.0.free.load(Ordering::Acquire) < bytes {
            return None;
        }
        // The map lock serializes every withdrawal. Returning unused
        // room on last drop never needs this lock.
        self.0.free.fetch_sub(bytes, Ordering::Relaxed);
        let claim = Arc::new(Claim {
            owner: self.0.clone(),
            bytes,
            prepared: Mutex::new(Weak::new()),
        });
        files.insert(hash.to_owned(), Arc::downgrade(&claim));
        Some(claim)
    }

    /// Retain an already verified recording by its whole-file digest.
    /// The caller must have authenticated the bytes before this call.
    /// Returns None if the recording does not fit or a limit was reached.
    #[must_use]
    pub fn retain(&self, hash: &str, file: Recording) -> Option<Sound> {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let claim = self.claim(hash, cost(&file)?)?;
        let mut ready = claim
            .prepared
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(inside) = ready.upgrade() {
            return (inside.rate == file.rate && inside.frames.len() == file.frames.len())
                .then_some(Sound(Body::Whole(inside), super::Original::OwnRate));
        }
        let sound = Sound::from_frames(file.rate, file.frames, Some(claim.clone()));
        if let Body::Whole(inside) = &sound.0 {
            *ready = Arc::downgrade(inside);
        }
        Some(sound)
    }
}
