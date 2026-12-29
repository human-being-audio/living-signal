//! Room for the pages of all long sounds, and the thread that brings them.
//!
//! One thread at a time writes a page, and any number read it meanwhile. Its number changes
//! before it is written over and once more after that. A copy counts only if the number was
//! the right one before and after it.

use std::{
    collections::{BTreeSet, HashMap},
    fmt,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak,
        atomic::{
            AtomicBool, AtomicU64,
            Ordering::{Acquire, Relaxed, Release},
            fence,
        },
    },
    thread::{self, Thread},
    time::{Duration, Instant},
};

use super::Long;
use crate::{Body, Frame, Sound, SoundError, rate::Converter};

/// How many frames a page has.
pub const PAGE: usize = 8_192;

/// A page that somebody has asked for so lately is in use, and nobody gets its place.
const IN_USE: Duration = Duration::from_millis(500);

/// How often the thread looks for marks while there are any, and for how long after that.
const LOOK: Duration = Duration::from_millis(3);
const LOOKS: u32 = 300;

/// The same while nothing plays. Whoever hands over a cue wakes it.
const REST: Duration = Duration::from_millis(250);

/// How long somebody waits for a page whom nobody hears yet.
const BRIEF: Duration = Duration::from_millis(25);

/// A song hardly ever has files of more different rates than this.
const CONVERTERS: usize = 4;

/// The room that all long sounds share. A copy is the same room.
#[derive(Clone)]
pub struct Pages(pub(super) Arc<Shelf>);

pub(super) struct Shelf {
    places: Box<[OnceLock<Place>]>,
    /// Who has which place. Whoever has this is the only one who writes a page.
    taken: Mutex<Vec<Taken>>,
    came: Condvar,
    /// Somebody has waited in vain, and no page has come since.
    is_stuck: AtomicBool,
    sounds: Mutex<Vec<Weak<Long>>>,
    converters: Mutex<Vec<Arc<Between>>>,
    thread: OnceLock<Thread>,
    /// Everybody who has a file open has a copy.
    open: Arc<()>,
}

/// Somebody has a file open.
pub(crate) struct Claim(#[expect(dead_code, reason = "it is only counted")] Arc<()>);

/// Two rates, and what brings a sound from one to the other.
type Between = (u32, u32, Converter);

/// What a page is brought for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Need {
    /// Somebody hears it now or soon.
    Heard,
    /// A cut begins there.
    Begin,
    /// Somebody looks at it, or can wait for it.
    Seen,
}

/// What there was no room for in a round. That takes a look at every place, so nobody asks
/// again for each page.
#[derive(Default)]
pub(super) struct Full {
    heard: bool,
    others: bool,
}

struct Taken {
    by: Weak<Long>,
    page: usize,
    last: Instant,
    /// Only somebody who can wait has needed it so far. So it can go at any time.
    can_wait: bool,
}

/// Room for one page.
struct Place {
    /// Odd only while somebody writes.
    number: AtomicU64,
    /// Both sides of each.
    frames: Box<[AtomicU64]>,
}

/// Where a page is, and the number that the place had then. Zero is nowhere.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Entry(pub(super) u64);

/// More places than this can't be told apart.
const PLACES: usize = 1 << 16;

impl Entry {
    pub(super) const NOWHERE: Self = Self(0);

    const fn new(place: usize, number: u64) -> Self {
        Self(number << 16 | place as u64)
    }

    const fn place(self) -> usize {
        (self.0 & 0xFFFF) as usize
    }

    const fn number(self) -> u64 {
        self.0 >> 16
    }
}

impl Place {
    fn new() -> Self {
        Self {
            number: AtomicU64::new(0),
            frames: (0..PAGE).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    /// Only for whoever has [`Shelf::taken`].
    fn write(&self, frames: impl Iterator<Item = Frame>) -> u64 {
        let number = self.number.load(Relaxed);
        self.number.store(number + 1, Relaxed);
        // Whoever sees one of the frames below sees that number as well.
        fence(Release);
        for (place, [left, right]) in self.frames.iter().zip(frames) {
            let both = u64::from(left.to_bits()) << 32 | u64::from(right.to_bits());
            place.store(both, Relaxed);
        }
        self.number.store(number + 2, Release);
        number + 2
    }

    /// Whether `out` has what was written with this number. If not, it can have anything.
    fn read(&self, number: u64, at: usize, out: &mut [Frame]) -> bool {
        if self.number.load(Acquire) != number {
            return false;
        }
        for (out, place) in out.iter_mut().zip(self.frames.iter().skip(at)) {
            let both = place.load(Relaxed);
            #[expect(clippy::cast_possible_truncation, reason = "each side has its half")]
            let sides = [(both >> 32) as u32, both as u32];
            *out = sides.map(f32::from_bits);
        }
        fence(Acquire);
        self.number.load(Relaxed) == number
    }
}

fn open<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl fmt::Debug for Pages {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let taken = open(&self.0.taken).len();
        f.debug_struct("Pages")
            .field("room", &self.0.places.len())
            .field("taken", &taken)
            .finish()
    }
}

impl Pages {
    /// How many files can be open at once. A program on macOS has 256 altogether unless it
    /// asks for more, and it needs some to save a song.
    pub const FILES: usize = 128;

    pub(crate) fn claim(&self) -> Result<Claim, SoundError> {
        // One at a time, so that nobody comes between the count and the claim.
        let _sounds = open(&self.0.sounds);
        if self.is_full() {
            return Err(SoundError::TooMany);
        }
        Ok(Claim(Arc::clone(&self.0.open)))
    }

    /// Whether no other file can be opened before one is closed.
    #[must_use]
    pub fn is_full(&self) -> bool {
        Arc::strong_count(&self.0.open) > Self::FILES
    }

    /// Whether a file has a claim on this cache. No list or lock is
    /// needed to skip planning disk reads in a song without long files.
    #[must_use]
    pub fn has_files(&self) -> bool {
        Arc::strong_count(&self.0.open) > 1
    }

    /// Room for so many bytes of sound. It is only taken once somebody needs it.
    #[must_use]
    pub fn new(bytes: usize) -> Self {
        let places = (bytes / (PAGE * size_of::<Frame>())).clamp(1, PLACES);
        Self(Arc::new(Shelf {
            places: (0..places).map(|_| OnceLock::new()).collect(),
            taken: Mutex::default(),
            came: Condvar::new(),
            is_stuck: AtomicBool::new(false),
            sounds: Mutex::default(),
            converters: Mutex::default(),
            thread: OnceLock::new(),
            open: Arc::default(),
        }))
    }

    /// Have a thread bring what is marked, for as long as anybody has this room or a sound
    /// in it. Without one somebody has to call [`Self::work`].
    pub fn start(&self) {
        let room = Arc::downgrade(&self.0);
        self.0.thread.get_or_init(|| {
            let bring = move || {
                let mut looks = 0;
                while let Some(room) = room.upgrade() {
                    let is_busy = Self(room).work();
                    looks = if is_busy { 0 } else { LOOKS.min(looks + 1) };
                    thread::park_timeout(if looks < LOOKS { LOOK } else { REST });
                }
            };
            thread::spawn(bring).thread().clone()
        });
    }

    /// Bring whatever is marked, the most urgent first. Returns whether anything was.
    #[expect(
        clippy::must_use_candidate,
        reason = "most callers only want the pages, and don't ask whether there were any"
    )]
    pub fn work(&self) -> bool {
        let mut any = false;
        loop {
            // With a slow disk this can go on for long, and others are opened meanwhile.
            let sounds = self.0.sounds();
            let full = &mut Full::default();
            let mut more = false;
            for sound in &sounds {
                // What is heard next never waits for what still has time.
                for urgent in &sounds {
                    more |= urgent.bring_next(full);
                }
                more |= sound.bring_later(full);
            }
            // Nobody is in a hurry now. Look again after each, because that can change.
            more = more
                || sounds.iter().any(|sound| sound.bring_kept(full))
                || sounds.iter().any(|sound| sound.bring_seen(full));
            if !more {
                return any;
            }
            any = true;
        }
    }

    /// Keep where these begin in memory, because they can be heard at any moment: the sound,
    /// the first frame that is heard, and whether it goes backwards from there. Each has two
    /// pages, and all of them half of the room at most. Those that come first get it. Any
    /// that were kept before and aren't among these can go.
    pub fn keep(&self, begins: impl IntoIterator<Item = (Sound, usize, bool)>) {
        let mut left = self.room() / 2;
        let mut kept: HashMap<u64, BTreeSet<usize>> = HashMap::new();
        for (sound, frame, backwards) in begins {
            if left == 0 {
                break;
            }
            let Body::Long(long) = &sound.0 else { continue };
            let first = frame.min(long.length.saturating_sub(1)) / PAGE;
            let next = if backwards {
                first.checked_sub(1)
            } else {
                Some(first + 1).filter(|page| page * PAGE < long.length)
            };
            let pages = kept.entry(long.id).or_default();
            for page in std::iter::once(first).chain(next) {
                if left > 0 && pages.insert(page) {
                    left -= 1;
                }
            }
        }
        for sound in self.0.sounds() {
            let pages = kept.remove(&sound.id).unwrap_or_default();
            sound.keep(pages.into_iter());
        }
        self.0.wake();
    }

    /// How many pages the room has.
    #[must_use]
    pub fn room(&self) -> usize {
        self.0.places.len()
    }
}

impl Shelf {
    pub(super) fn enter(&self, sound: &Arc<Long>) {
        let mut sounds = open(&self.sounds);
        sounds.retain(|sound| sound.strong_count() > 0);
        sounds.push(Arc::downgrade(sound));
    }

    fn sounds(&self) -> Vec<Arc<Long>> {
        let sounds = open(&self.sounds);
        sounds.iter().filter_map(Weak::upgrade).collect()
    }

    /// Have the thread look now. Not for the audio thread.
    pub(super) fn wake(&self) {
        if let Some(thread) = self.thread.get() {
            thread.unpark();
        }
    }

    pub(super) fn converter(&self, from: u32, to: u32) -> Result<Option<Arc<Between>>, SoundError> {
        let mut known = open(&self.converters);
        if let Some(at) = known.iter().position(|one| (one.0, one.1) == (from, to)) {
            // The one that was used last is the last to go.
            known[at..].rotate_left(1);
            return Ok(known.last().cloned());
        }
        let Some(converter) = Converter::new(from, to)? else {
            return Ok(None);
        };
        let made = Arc::new((from, to, converter));
        if known.len() >= CONVERTERS {
            known.remove(0);
        }
        known.push(Arc::clone(&made));
        Ok(Some(made))
    }

    /// Whether `out` has the frames of a page from `at` on.
    pub(super) fn read(&self, entry: Entry, at: usize, out: &mut [Frame]) -> bool {
        entry != Entry::NOWHERE
            && (self.places.get(entry.place()).and_then(OnceLock::get))
                .is_some_and(|place| place.read(entry.number(), at, out))
    }

    /// Whether that is still there.
    pub(super) fn has(&self, entry: Entry) -> bool {
        self.read(entry, 0, &mut [])
    }

    /// Somebody still needs a page that is there.
    pub(super) fn touch(&self, entry: Entry) {
        if let Some(taken) = open(&self.taken).get_mut(entry.place()) {
            taken.last = Instant::now();
            taken.can_wait = false;
        }
    }

    /// Whether a page would find room now. Ask before it is read, which takes far longer.
    pub(super) fn has_room(&self, need: Need, full: &mut Full) -> bool {
        let is_full = match need {
            Need::Heard => &mut full.heard,
            Need::Begin | Need::Seen => &mut full.others,
        };
        if !*is_full {
            let taken = open(&self.taken);
            *is_full = taken.len() == self.places.len() && oldest(&taken, need).is_none();
        }
        !*is_full
    }

    /// Put a page where there is room. If all of it is in use, it stays away.
    pub(super) fn put(&self, sound: &Arc<Long>, page: usize, frames: &[Frame], need: Need) {
        let mut taken = open(&self.taken);
        if self.has(sound.entry(page)) {
            return;
        }
        let new = Taken {
            by: Arc::downgrade(sound),
            page,
            last: Instant::now(),
            can_wait: need == Need::Seen,
        };
        let at = if taken.len() < self.places.len() {
            taken.push(new);
            taken.len() - 1
        } else {
            let Some(at) = oldest(&taken, need) else {
                return;
            };
            let old = std::mem::replace(&mut taken[at], new);
            if let Some(by) = old.by.upgrade() {
                by.set_entry(old.page, Entry::NOWHERE);
                by.marks.lack(old.page);
            }
            at
        };
        let place = self.places[at].get_or_init(Place::new);
        sound.set_entry(page, Entry::new(at, place.write(frames.iter().copied())));
        self.is_stuck.store(false, Relaxed);
        self.came.notify_all();
        drop(taken);
    }

    /// Wait a little until a page is there, or until its file has failed. If the disk
    /// doesn't answer, nobody else waits until it does.
    pub(super) fn wait_for(&self, sound: &Long, page: usize) {
        let until = Instant::now() + BRIEF;
        let mut taken = open(&self.taken);
        while !self.has(sound.entry(page)) && sound.trouble().is_none() {
            let left = until.saturating_duration_since(Instant::now());
            if self.is_stuck.load(Relaxed) || left.is_zero() {
                self.is_stuck.store(true, Relaxed);
                return;
            }
            let waited = self.came.wait_timeout(taken, left);
            taken = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Whoever waits looks again.
    pub(super) fn has_failed(&self) {
        let _taken = open(&self.taken);
        self.came.notify_all();
    }

    /// Whether there is a thread that brings pages.
    pub(super) fn has_thread(&self) -> bool {
        self.thread.get().is_some()
    }
}

/// The place that nobody has needed for the longest. What is in use doesn't go at all. The
/// beginnings of cuts go last, and only for something that is heard.
fn oldest(taken: &[Taken], need: Need) -> Option<usize> {
    let now = Instant::now();
    let places = taken.iter().enumerate().filter_map(|(at, taken)| {
        let Some(by) = taken.by.upgrade() else {
            return Some((at, (false, None)));
        };
        let is_free = taken.can_wait || now.saturating_duration_since(taken.last) > IN_USE;
        let stays = by.keeps(taken.page);
        (is_free && (!stays || need == Need::Heard)).then_some((at, (stays, Some(taken.last))))
    });
    places.min_by_key(|&(_, age)| age).map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_somebody_writes_is_not_read() {
        let place = Place::new();
        let mut out = [[0.0; 2]; 2];
        let first = place.write([[1.0, 2.0], [3.0, 4.0]].into_iter());
        assert!(place.read(first, 0, &mut out));
        assert_eq!(
            out.map(|out| out.map(f32::to_bits)),
            [
                [1.0_f32, 2.0].map(f32::to_bits),
                [3.0_f32, 4.0].map(f32::to_bits)
            ]
        );
        // From before the first new frame until after the last, neither of the two is there.
        let is_free = |number| !place.read(number, 0, &mut [[0.0; 2]; 2]);
        let mut steps = 0;
        let next = first + 2;
        let frames = [[5.0; 2]; 3].into_iter().inspect(|_| {
            assert!(is_free(first) && is_free(next));
            steps += 1;
        });
        assert_eq!(place.write(frames), next);
        assert_eq!(steps, 3);
        assert!(!is_free(next) && is_free(first));
    }

    #[test]
    fn an_entry_says_where_and_which_and_is_never_nowhere() {
        for (place, number) in [(0, 2), (PLACES - 1, 2), (77, 1 << 40)] {
            let entry = Entry::new(place, number);
            assert_eq!((entry.place(), entry.number()), (place, number));
            assert!(entry != Entry::NOWHERE);
        }
    }
}
