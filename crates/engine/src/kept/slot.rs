//! One owner at a time, even while two engines have a place for the device.
//! Move one pointer. The device and its history stay at the same address.

use crossbeam_utils::atomic::AtomicCell;

pub(super) struct Slot<T>(AtomicCell<Option<Box<T>>>);

impl<T> Slot<T> {
    pub(super) fn new(value: T) -> Self {
        // In particular, a Box<dyn Processor> by itself is two words.
        // Never fall back to the library's table of locks.
        const { assert!(AtomicCell::<Option<Box<T>>>::is_lock_free()) }
        Self(AtomicCell::new(Some(Box::new(value))))
    }

    /// Try once. Only the owner of the box can put it back.
    pub(super) fn visit<R>(&self, use_it: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut taken = Taken {
            home: self,
            value: Some(self.0.take()?),
        };
        taken.value.as_deref_mut().map(use_it)
    }
}

struct Taken<'a, T> {
    home: &'a Slot<T>,
    value: Option<Box<T>>,
}

impl<T> Drop for Taken<'_, T> {
    fn drop(&mut self) {
        // Return it on unwind too. The slot is empty until this store.
        self.home.0.store(self.value.take());
    }
}
