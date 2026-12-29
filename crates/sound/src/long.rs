//! A sound that is too long to be in memory as a whole. Its file stays open, and those pages
//! of it are there that are heard now, soon or lately.

mod marks;
mod pages;
mod scan;

use std::{
    ops::Range,
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{
            AtomicU64,
            Ordering::{Acquire, Relaxed, Release},
        },
    },
};

use marks::Marks;
use pages::{Entry, Full, Need};
pub use pages::{PAGE, Pages};
use scan::Overview;

use crate::{Frame, Patience, STEP, SoundError, Source, peak, wav::Layout};

/// A file that stays open, and what was found in it. The rates that it is played at share it.
pub(crate) struct Held {
    file: Mutex<Box<dyn Source + Send>>,
    _claim: pages::Claim,
    layout: Layout,
    pub(crate) overview: Overview,
    /// Why it can't be read any more.
    trouble: OnceLock<SoundError>,
}

impl Held {
    /// Find the waveform and the attacks in both directions before playback.
    pub(crate) fn new(
        (mut file, claim): (Box<dyn Source + Send>, pages::Claim),
        layout: Layout,
    ) -> Result<Self, SoundError> {
        let overview = Overview::of(&mut file, &layout)?;
        Ok(Self {
            file: Mutex::new(file),
            _claim: claim,
            layout,
            overview,
            trouble: OnceLock::new(),
        })
    }

    fn read(&self, frames: Range<u64>) -> Result<Vec<Frame>, SoundError> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        self.layout.read(&mut *file, frames)
    }
}

/// The same at the rate that it is played at.
pub(crate) struct Long {
    pub(crate) id: u64,
    pub(crate) rate: u32,
    pub(crate) length: usize,
    pub(crate) held: Arc<Held>,
    /// The same as in the overview, if this has another rate.
    attacks: Option<[Box<[usize]>; 2]>,
    pages: Pages,
    /// Where each page is.
    table: Box<[AtomicU64]>,
    marks: Marks,
    /// How many frames were not there when somebody heard them.
    missed: AtomicU64,
}

impl Long {
    pub(crate) fn new(
        id: u64,
        held: &Arc<Held>,
        rate: u32,
        pages: &Pages,
    ) -> Result<Arc<Self>, SoundError> {
        let Layout { frames, .. } = held.layout;
        let own = held.layout.rate();
        let converter = pages.0.converter(own, rate)?;
        let length = (converter.as_ref()).map_or(frames, |converter| converter.2.length(frames));
        let length = usize::try_from(length).map_err(|_| SoundError::TooLong)?;
        let attacks = converter.map(|_| {
            let [forward, reversed] = &held.overview.attacks;
            // An attack begins on a frame, and comes no earlier than that. Backwards that
            // is the other way round.
            let at = |frame: usize, up: u64| {
                let frame = (frame as u64 * u64::from(rate) + up) / u64::from(own);
                usize::try_from(frame).map_or(length, |frame| frame.min(length - 1))
            };
            let up = u64::from(own) - 1;
            [
                forward.iter().map(|&frame| at(frame, up)).collect(),
                reversed.iter().map(|&frame| at(frame, 0)).collect(),
            ]
        });
        let count = length.div_ceil(PAGE);
        let long = Arc::new(Self {
            id,
            rate,
            length,
            held: Arc::clone(held),
            attacks,
            pages: pages.clone(),
            table: (0..count).map(|_| AtomicU64::new(0)).collect(),
            marks: Marks::new(count, rate),
            missed: AtomicU64::new(0),
        });
        pages.0.enter(&long);
        Ok(long)
    }

    fn entry(&self, page: usize) -> Entry {
        let entry = self.table.get(page).map(|entry| entry.load(Acquire));
        entry.map_or(Entry::NOWHERE, Entry)
    }

    fn set_entry(&self, page: usize, entry: Entry) {
        if let Some(place) = self.table.get(page) {
            place.store(entry.0, Release);
        }
    }

    fn keeps(&self, page: usize) -> bool {
        self.marks.kept.has(page)
    }

    pub(crate) fn attacks(&self) -> &[Box<[usize]>; 2] {
        self.attacks.as_ref().unwrap_or(&self.held.overview.attacks)
    }

    pub(crate) fn trouble(&self) -> Option<SoundError> {
        self.held.trouble.get().copied()
    }

    pub(crate) fn missed(&self) -> u64 {
        self.missed.load(Relaxed)
    }

    fn load(&self, page: usize) -> Result<Vec<Frame>, SoundError> {
        let from = page * PAGE;
        let count = PAGE.min(self.length.saturating_sub(from));
        let (first, end) = (from as u64, (from + count) as u64);
        let layout = &self.held.layout;
        let Some(converter) = self.pages.0.converter(layout.rate(), self.rate)? else {
            return self.held.read(first..end);
        };
        let needs = converter.2.needs(first..end, layout.frames);
        let heard = self.held.read(needs.clone())?;
        let mut out = vec![[0.0; 2]; count];
        converter.2.convert((&heard, needs.start), first, &mut out);
        Ok(out)
    }

    /// Have a page, and return it. `None` if the file can't be read any more, which is so
    /// for good.
    fn bring(self: &Arc<Self>, page: usize, need: Need) -> Option<Vec<Frame>> {
        if self.trouble().is_some() {
            return None;
        }
        match self.load(page) {
            Ok(frames) => {
                self.pages.0.put(self, page, &frames, need);
                Some(frames)
            }
            Err(why) => {
                let _first = self.held.trouble.set(why);
                self.pages.0.has_failed();
                None
            }
        }
    }

    /// Bring a page unless it is there. Returns whether there was room for it.
    fn bring_missing(self: &Arc<Self>, page: usize, need: Need, full: &mut Full) -> bool {
        let entry = self.entry(page);
        if self.pages.0.has(entry) {
            if need != Need::Seen {
                self.pages.0.touch(entry);
            }
            return true;
        }
        let has_room = self.pages.0.has_room(need, full);
        if has_room {
            self.bring(page, need);
        }
        has_room
    }

    /// Bring all that is heard now or next. One without room doesn't keep the others from
    /// saying that they still need theirs.
    fn bring_next(self: &Arc<Self>, full: &mut Full) -> bool {
        let mut any = false;
        for page in self.marks.take_next() {
            any |= self.bring_missing(page, Need::Heard, full);
        }
        any
    }

    /// Bring the nearest of those after that for which there is room.
    fn bring_later(self: &Arc<Self>, full: &mut Full) -> bool {
        let mut pages = std::iter::from_fn(|| self.marks.take_later());
        pages.any(|page| self.bring_missing(page, Need::Heard, full))
    }

    /// Bring one of those that stay, if one is missing. Without room it is still missing.
    fn bring_kept(self: &Arc<Self>, full: &mut Full) -> bool {
        let Some(page) = self.marks.take_kept() else {
            return false;
        };
        let has_room = self.bring_missing(page, Need::Begin, full);
        if !has_room {
            self.marks.lack(page);
        }
        has_room
    }

    /// Bring one that somebody looks at. Without room they ask again.
    fn bring_seen(self: &Arc<Self>, full: &mut Full) -> bool {
        let page = self.marks.take_seen();
        page.is_some_and(|page| self.bring_missing(page, Need::Seen, full))
    }

    /// Somebody is about to hear it from a frame on.
    pub(crate) fn want(&self, from: usize, backwards: bool) {
        self.marks.want(from / PAGE, backwards);
    }

    /// The same for somebody who has time to wake the thread.
    pub(crate) fn want_now(&self, from: usize, backwards: bool) {
        self.want(from, backwards);
        self.pages.0.wake();
    }

    /// These pages stay, and no others.
    fn keep(&self, pages: impl Iterator<Item = usize>) {
        self.marks.keep(pages);
    }

    /// Whether all of it is there. If not, it is on its way.
    pub(crate) fn has(&self, frames: Range<usize>) -> bool {
        let pages = frames.start / PAGE..frames.end.min(self.length).div_ceil(PAGE);
        let mut is_there = true;
        for page in pages {
            if !self.pages.0.has(self.entry(page)) {
                self.marks.look_at(page);
                is_there = false;
            }
        }
        if !is_there {
            self.pages.0.wake();
        }
        is_there
    }

    /// Fill `out` with the frames from one on. All of them have to be in the sound.
    pub(crate) fn read(self: &Arc<Self>, from: usize, out: &mut [Frame], who: Patience) {
        self.read_checked(from, out, who);
    }

    /// A convolution must not use only the taps that arrived. Return
    /// the unavailable range as well as putting zeros in its place.
    /// A filter request spans at most two neighbouring pages.
    pub(crate) fn read_checked(
        self: &Arc<Self>,
        from: usize,
        out: &mut [Frame],
        who: Patience,
    ) -> Option<Range<usize>> {
        let mut gap: Option<Range<usize>> = None;
        for (page, at, part) in parts(from, out) {
            if !self.pages.0.read(self.entry(page), at, part)
                && !self.read_missing((page, at), part, who)
            {
                let start = page * PAGE + at;
                gap = Some(gap.map_or(start, |before| before.start)..start + part.len());
            }
        }
        gap
    }

    /// The same if all of it is there. If not, it is on its way.
    fn read_now(&self, from: usize, out: &mut [Frame]) -> bool {
        self.has(from..from + out.len())
            && parts(from, out)
                .all(|(page, at, part)| self.pages.0.read(self.entry(page), at, part))
    }

    #[cold]
    fn read_missing(
        self: &Arc<Self>,
        (page, at): (usize, usize),
        out: &mut [Frame],
        who: Patience,
    ) -> bool {
        match who {
            Patience::Glance => {}
            Patience::None => {
                self.missed.fetch_add(out.len() as u64, Relaxed);
            }
            Patience::Brief if self.pages.0.has_thread() => {
                self.marks.want_one(page);
                self.pages.0.wake();
                self.pages.0.wait_for(self, page);
                if self.pages.0.read(self.entry(page), at, out) {
                    return true;
                }
            }
            Patience::Brief | Patience::Endless => {
                if let Some(frames) = self.bring(page, Need::Seen) {
                    out.copy_from_slice(&frames[at..at + out.len()]);
                    return true;
                }
            }
        }
        out.fill([0.0; 2]);
        false
    }

    /// The lowest and the highest between two frames, as near as the overview has it. That
    /// goes by the rate of the file.
    pub(crate) fn peak(&self, from: usize, to: usize) -> [f32; 2] {
        let to = to.min(self.length);
        let from = from.min(to);
        if to - from < STEP {
            let mut near = [[0.0; 2]; STEP];
            let near = &mut near[..to - from];
            if near.is_empty() || self.read_now(from, near) {
                return peak(near);
            }
        }
        let (file, own) = (u64::from(self.held.layout.rate()), u64::from(self.rate));
        let step = STEP as u64;
        let first = from as u64 * file / own / step;
        let last = (to as u64 * file).div_ceil(own).div_ceil(step);
        self.held.overview.between(first, last)
    }
}

/// Which page and which place in it each part of `out` comes from.
fn parts(from: usize, out: &mut [Frame]) -> impl Iterator<Item = (usize, usize, &mut [Frame])> {
    let (first, rest) = out.split_at_mut(out.len().min(PAGE - from % PAGE));
    let first = (from / PAGE, from % PAGE, first);
    let rest = (from / PAGE + 1..).zip(rest.chunks_mut(PAGE));
    std::iter::once(first).chain(rest.map(|(page, part)| (page, 0, part)))
}
