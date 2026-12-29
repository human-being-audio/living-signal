//! What a file has all along, found while reading it page by page.

use std::cell::{Cell, RefCell};

use super::PAGE;
use crate::{
    Frame, STEP, SoundError, Source,
    attacks::{self, Frames},
    peak,
    wav::Layout,
};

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
    trouble: Cell<Option<SoundError>>,
}

impl<File: Source + ?Sized> Scan<'_, File> {
    fn page(&self, page: usize) -> Vec<Frame> {
        let from = page as u64 * PAGE as u64;
        let to = (from + PAGE as u64).min(self.layout.frames);
        let read = self.layout.read(&mut *self.file.borrow_mut(), from..to);
        read.unwrap_or_else(|why| {
            self.trouble.set(Some(why));
            vec![]
        })
    }
}

impl<File: Source + ?Sized> Frames for Scan<'_, File> {
    fn count(&self) -> usize {
        usize::try_from(self.layout.frames).unwrap_or(usize::MAX)
    }

    fn get(&self, index: usize) -> Option<Frame> {
        if index >= self.count() {
            return None;
        }
        let page = index / PAGE;
        let (is, frames) = &mut self.pages.borrow_mut()[page % 2];
        if *is != page {
            (*is, *frames) = (page, self.page(page));
        }
        // It goes on in silence after a failure, which is said at the end.
        Some(frames.get(index % PAGE).copied().unwrap_or_default())
    }
}

impl Overview {
    pub(super) fn of(
        file: &mut (impl Source + ?Sized),
        layout: &Layout,
    ) -> Result<Self, SoundError> {
        let scan = Scan {
            file: RefCell::new(file),
            layout,
            pages: RefCell::new([(usize::MAX, vec![]), (usize::MAX, vec![])]),
            trouble: Cell::new(None),
        };
        let count = usize::try_from(layout.frames).map_err(|_| SoundError::TooLong)?;
        let mut peaks = Vec::with_capacity(count.div_ceil(STEP));
        let mut has_headroom = true;
        for page in 0..count.div_ceil(PAGE) {
            for step in scan.page(page).chunks(STEP) {
                let ends = peak(step);
                has_headroom &= ends.iter().all(|end| end.abs() <= f32::MAX / 16.0);
                peaks.push(ends);
            }
            if let Some(why) = scan.trouble.get() {
                return Err(why);
            }
        }
        let attacks = [false, true].map(|reverse| attacks::find(layout.rate(), &scan, reverse));
        scan.trouble.get().map_or(Ok(()), Err)?;
        Ok(Self {
            peaks: peaks.into(),
            attacks,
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
