//! Which pages of a sound somebody needs. A mark is one bit, so whoever plays never waits to
//! set one, and it makes no difference how many do.

use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};

use super::PAGE;

/// How far ahead of what is heard, in milliseconds. At twice the speed that is half as long.
const AHEAD: u64 = 1_500;

/// One bit for each page.
pub(super) struct Bits(Box<[AtomicU64]>);

impl Bits {
    fn new(count: usize) -> Self {
        Self((0..count.div_ceil(64)).map(|_| AtomicU64::new(0)).collect())
    }

    pub(super) fn has(&self, page: usize) -> bool {
        let word = self.0.get(page / 64).map(|word| word.load(Relaxed));
        word.is_some_and(|word| word >> (page % 64) & 1 == 1)
    }

    fn set(&self, page: usize) {
        if let Some(word) = self.0.get(page / 64) {
            word.fetch_or(1 << (page % 64), Relaxed);
        }
    }

    /// Clear one that is set and return it: the first, or else the last.
    fn take(&self, last: bool) -> Option<usize> {
        // Look at each word once. Others clear and set them meanwhile.
        let words = self.0.iter().map(|word| word.load(Acquire));
        let mut words = words.enumerate();
        let is_set = |(_, bits): &(usize, u64)| *bits != 0;
        let (at, bits) = if last {
            words.rfind(is_set)
        } else {
            words.find(is_set)
        }?;
        let bit = if last {
            bits.ilog2()
        } else {
            bits.trailing_zeros()
        };
        self.0[at].fetch_and(!(1 << bit), Relaxed);
        Some(at * 64 + bit as usize)
    }
}

pub(super) struct Marks {
    count: usize,
    ahead: usize,
    /// What is heard now or next, what comes after that, and what somebody only looks at.
    next: Bits,
    later: Bits,
    seen: Bits,
    /// Whether there may be any of those.
    any: [AtomicBool; 3],
    /// Which way it goes, so that the nearest comes first.
    backwards: AtomicBool,
    /// The beginnings of the cuts, and those that may still be missing.
    pub(super) kept: Bits,
    missing: Bits,
}

impl Marks {
    pub(super) fn new(count: usize, rate: u32) -> Self {
        let ahead = (u64::from(rate) * AHEAD).div_ceil(1_000 * PAGE as u64);
        let bits = || Bits::new(count);
        Self {
            count,
            ahead: usize::try_from(ahead).unwrap_or(1).clamp(2, 64),
            next: bits(),
            later: bits(),
            seen: bits(),
            any: [const { AtomicBool::new(false) }; 3],
            backwards: AtomicBool::new(false),
            kept: bits(),
            missing: bits(),
        }
    }

    pub(super) fn want(&self, page: usize, backwards: bool) {
        let after = |by: usize| {
            let page = if backwards {
                page.checked_sub(by)
            } else {
                page.checked_add(by)
            };
            page.filter(|&page| page < self.count)
        };
        for by in 0..=self.ahead {
            let bits = if by < 2 { &self.next } else { &self.later };
            if let Some(page) = after(by) {
                bits.set(page);
            }
        }
        self.backwards.store(backwards, Relaxed);
        for any in &self.any[..2] {
            any.store(true, Release);
        }
    }

    /// Only this one, whichever way it goes from there.
    pub(super) fn want_one(&self, page: usize) {
        self.next.set(page);
        self.any[0].store(true, Release);
    }

    pub(super) fn look_at(&self, page: usize) {
        self.seen.set(page);
        self.any[2].store(true, Release);
    }

    fn take(&self, bits: &Bits, any: &AtomicBool) -> Option<usize> {
        if !any.load(Acquire) {
            return None;
        }
        // Whoever sets one after this says so again.
        any.swap(false, AcqRel);
        let page = bits.take(self.backwards.load(Relaxed))?;
        any.store(true, Release);
        Some(page)
    }

    /// All that are heard now or next, the nearest first. Those that somebody marks meanwhile
    /// come the next time.
    pub(super) fn take_next(&self) -> Vec<usize> {
        if !self.any[0].swap(false, AcqRel) {
            return vec![];
        }
        let words = self.next.0.iter().enumerate();
        let pages = words.flat_map(|(at, word)| {
            let bits = word.swap(0, Relaxed);
            let is_set = move |bit: &usize| bits >> bit & 1 == 1;
            (0..64).filter(is_set).map(move |bit| at * 64 + bit)
        });
        let mut pages: Vec<_> = pages.collect();
        if self.backwards.load(Relaxed) {
            pages.reverse();
        }
        pages
    }

    pub(super) fn take_later(&self) -> Option<usize> {
        self.take(&self.later, &self.any[1])
    }

    pub(super) fn take_seen(&self) -> Option<usize> {
        self.take(&self.seen, &self.any[2])
    }

    pub(super) fn take_kept(&self) -> Option<usize> {
        self.missing.take(false)
    }

    /// One that stays isn't there, or not any more. So it is brought when there is time.
    pub(super) fn lack(&self, page: usize) {
        if self.kept.has(page) {
            self.missing.set(page);
        }
    }

    pub(super) fn keep(&self, pages: impl Iterator<Item = usize>) {
        let mut words = vec![0_u64; self.kept.0.len()];
        for page in pages {
            if let Some(word) = words.get_mut(page / 64) {
                *word |= 1 << (page % 64);
            }
        }
        for ((kept, missing), word) in self.kept.0.iter().zip(&self.missing.0).zip(words) {
            kept.store(word, Relaxed);
            // Whoever sees that it is missing sees that it stays.
            missing.store(word, Release);
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    /// One thread says what stays while another takes what is missing.
    #[test]
    fn a_mark_that_goes_meanwhile_is_nobody_s() {
        let marks = Marks::new(100, 48_000);
        let is_done = AtomicBool::new(false);
        std::thread::scope(|threads| {
            threads.spawn(|| {
                for _ in 0..200_000 {
                    marks.keep([3, 70].into_iter());
                    marks.keep([].into_iter());
                }
                is_done.store(true, Relaxed);
            });
            while !is_done.load(Relaxed) {
                let page = marks.take_kept();
                assert!(page.is_none_or(|page| [3, 70].contains(&page)), "{page:?}");
            }
        });
    }
}
