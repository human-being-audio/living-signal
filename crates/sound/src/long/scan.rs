//! What a file has all along, found while reading it page by page.

use std::cell::{Cell, RefCell};

use super::PAGE;
use crate::{
    Frame, STEP, SoundError, Source,
    attacks::{self, Frames},
    peak,
    wav::Layout,
};

const _: () = assert!(PAGE.is_multiple_of(STEP));

/// At the rate of the file.
pub(crate) struct Overview {
    /// The lowest and the highest of every step.
    peaks: Box<[[f32; 2]]>,
    pub(crate) attacks: [Box<[usize]>; 2],
    /// Whether it leaves enough room above it to be played at another speed.
    pub(crate) has_headroom: bool,
}

/// Two pages next to each other, which is all that the search for attacks looks at.
struct Scan<'a, File: ?Sized> {
    file: RefCell<&'a mut File>,
    layout: &'a Layout,
    pages: RefCell<[(usize, Vec<Frame>); 2]>,
    peaks: RefCell<Vec<[f32; 2]>>,
    trouble: Cell<Option<SoundError>>,
}

impl<File: Source + ?Sized> Scan<'_, File> {
    fn page(&self, page: usize) -> Option<Vec<Frame>> {
        let from = page as u64 * PAGE as u64;
        let to = (from + PAGE as u64).min(self.layout.frames);
        let read = self.layout.read(&mut *self.file.borrow_mut(), from..to);
        let frames = read.inspect_err(|why| self.trouble.set(Some(*why))).ok()?;
        // The forward search visits every frame and can look ahead. Put
        // each page in its own place, even if it is read more than once.
        let mut peaks = self.peaks.borrow_mut();
        if !peaks.is_empty() {
            let first = page * (PAGE / STEP);
            for (into, step) in peaks[first..].iter_mut().zip(frames.chunks(STEP)) {
                *into = peak(step);
            }
        }
        Some(frames)
    }

    fn attacks(&self, reverse: bool) -> Result<Box<[usize]>, SoundError> {
        let hits = attacks::find(self.layout.rate(), self, reverse);
        self.trouble.get().map_or(Ok(hits), Err)
    }
}

impl<File: Source + ?Sized> Frames for Scan<'_, File> {
    fn count(&self) -> usize {
        usize::try_from(self.layout.frames).unwrap_or(usize::MAX)
    }

    fn get(&self, index: usize) -> Option<Frame> {
        if index >= self.count() || self.trouble.get().is_some() {
            return None;
        }
        let page = index / PAGE;
        let (is, frames) = &mut self.pages.borrow_mut()[page % 2];
        if *is != page {
            (*is, *frames) = (page, self.page(page)?);
        }
        frames.get(index % PAGE).copied()
    }
}

impl Overview {
    pub(super) fn of(
        file: &mut (impl Source + ?Sized),
        layout: &Layout,
    ) -> Result<Self, SoundError> {
        let count = usize::try_from(layout.frames).map_err(|_| SoundError::TooLong)?;
        let scan = Scan {
            file: RefCell::new(file),
            layout,
            pages: RefCell::new([(usize::MAX, vec![]), (usize::MAX, vec![])]),
            peaks: RefCell::new(vec![[0.0; 2]; count.div_ceil(STEP)]),
            trouble: Cell::new(None),
        };
        let forward = scan.attacks(false)?;
        // Keep both cached pages for the return trip. The peaks are done.
        let peaks = scan.peaks.take();
        let reverse = scan.attacks(true)?;
        let has_headroom = peaks
            .iter()
            .flatten()
            .all(|end| end.abs() <= f32::MAX / 16.0);
        Ok(Self {
            peaks: peaks.into(),
            attacks: [forward, reverse],
            has_headroom,
        })
    }

    /// The same between two steps.
    pub(super) fn between(&self, first: u64, last: u64) -> [f32; 2] {
        let place = |step: u64| {
            usize::try_from(step).map_or(self.peaks.len(), |step| step.min(self.peaks.len()))
        };
        let (first, last) = (place(first), place(last));
        let ends = |[low, high]: [f32; 2], [lower, higher]: &[f32; 2]| {
            [low.min(*lower), high.max(*higher)]
        };
        self.peaks[first..last.max(first)]
            .iter()
            .fold([0.0; 2], ends)
    }
}

#[cfg(test)]
mod tests;
