//! The scheduler resolves names. A pair takes one small number on
//! the audio thread, regardless of how many files a song has.

use std::sync::Arc;

use project::Playback;

use super::Source;

#[derive(Clone, Debug)]
pub(crate) struct Table {
    pub(super) keys: Arc<[Source]>,
    pub(super) pairs: Arc<[(usize, usize)]>,
}

impl Table {
    pub(crate) fn new(playback: Playback) -> Self {
        let keys: Arc<[_]> = playback.sources.into_iter().collect();
        let indices = playback.pairs.iter().filter_map(|&(a, b)| {
            Some((keys.binary_search(&a).ok()?, keys.binary_search(&b).ok()?))
        });
        // Both parts are in key order, so the indices are in order too.
        let pairs = indices.collect();
        Self { keys, pairs }
    }

    /// Could this engine start both sides of the reading now?
    pub(crate) fn knows(&self, cut: &model::Cut) -> bool {
        let source = (cut.sound, cut.window());
        if let Some(old) = &cut.crossfade {
            self.pair(source, (old.sound, old.window)).is_some()
        } else {
            self.keys.binary_search(&source).is_ok()
        }
    }

    pub(super) fn pair(&self, a: Source, b: Source) -> Option<u32> {
        let both = (
            self.keys.binary_search(&a).ok()?,
            self.keys.binary_search(&b).ok()?,
        );
        u32::try_from(self.pairs.binary_search(&both).ok()?).ok()
    }

    /// A launch can add a pair of files that were both there on their own.
    pub(crate) fn include(&mut self, mut more: Playback) -> bool {
        if more
            .sources
            .iter()
            .all(|k| self.keys.binary_search(k).is_ok())
            && more.pairs.iter().all(|&(a, b)| self.pair(a, b).is_some())
        {
            return false;
        }
        more.sources.extend(self.keys.iter().copied());
        for &(a, b) in &*self.pairs {
            more.pairs.insert((self.keys[a], self.keys[b]));
        }
        *self = Self::new(more);
        true
    }
}
