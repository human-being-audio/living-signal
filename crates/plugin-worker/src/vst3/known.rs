//! Where the settings of a plugin are, as far as anyone has said.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering::Relaxed},
};

use super::handler::Turned;

/// Every setting by its number, the lowest first. Whoever hears of a new value
/// writes it down: what a song says comes in while sound is made, and what the
/// plugin remembered comes in between.
#[derive(Clone, Debug, Default)]
pub(super) struct Known(Arc<[(u32, AtomicU64)]>);

impl Known {
    pub(super) fn new(settings: impl IntoIterator<Item = Turned>) -> Self {
        let mut settings: Vec<_> = settings.into_iter().collect();
        settings.sort_by_key(|&(id, _)| id);
        settings.dedup_by_key(|&mut (id, _)| id);
        let bits = settings
            .into_iter()
            .map(|(id, value)| (id, AtomicU64::new(value.to_bits())));
        Self(bits.collect())
    }

    /// Write down where a setting is now. This is where it was, if it has one
    /// like that.
    pub(super) fn set(&self, (id, value): Turned) -> Option<f64> {
        let at = self.0.binary_search_by_key(&id, |&(id, _)| id).ok()?;
        let before = self.0[at].1.swap(value.to_bits(), Relaxed);
        Some(f64::from_bits(before))
    }

    pub(super) fn has(&self, setting: u32) -> bool {
        self.0.binary_search_by_key(&setting, |&(id, _)| id).is_ok()
    }

    pub(super) fn ids(&self) -> impl Iterator<Item = u32> {
        self.0.iter().map(|&(id, _)| id)
    }
}
