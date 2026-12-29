//! Threads that help with offline rendering. A job owns the only copy of its
//! processor, so a live callback must never put work on this table.
//!
//! Each device that is worth it puts its work on a table when everything it hears
//! is there. Whoever is free takes it: a helper, or the thread that plays, as soon
//! as it needs the result. So nothing ever waits for a helper to wake up. It only
//! waits for one that has already begun, and does something else meanwhile.
//!
//! Who does the work can't be heard. A device gets the same sound and events in
//! the same order, whichever thread it runs on.

use std::{
    fmt,
    hint::spin_loop,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{
            AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize,
            Ordering::{AcqRel, Acquire, Relaxed, Release},
        },
    },
    thread::{self, Thread},
};

use timing::Block;

use crate::{engine::RenderError, seat::Seat};

/// The most helpers there can be.
const MOST: usize = 64;

/// How often a helper looks again before it goes to sleep. It takes about 20 µs,
/// and a callback rarely has a longer gap in it.
const LOOKS: u32 = 1_000;

/// Nothing to do, waiting for anyone, being done, and done.
const IDLE: u8 = 0;
const READY: u8 = 1;
const BEGUN: u8 = 2;
const DONE: u8 = 3;

/// A device and the block that it has to work through.
pub(crate) struct Desk {
    pub(crate) seat: Seat,
    pub(crate) block: Option<Block>,
    pub(crate) result: Result<(), RenderError>,
}

/// The work of one device. Only one thread has it at a time, so its lock is
/// always free.
pub(crate) struct Job {
    step: AtomicU8,
    desk: Mutex<Desk>,
}

impl Job {
    pub(crate) fn new(seat: Seat) -> Self {
        let desk = Desk {
            seat,
            block: None,
            result: Ok(()),
        };
        let job = Self {
            step: AtomicU8::new(IDLE),
            desk: Mutex::new(desk),
        };
        // On some systems a lock asks for memory the first time it is used, and
        // that must not happen on the audio thread.
        drop(job.desk());
        job
    }

    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begin, unless someone else has.
    fn claim(&self) -> bool {
        let claimed = self.step.compare_exchange(READY, BEGUN, AcqRel, Acquire);
        claimed.is_ok()
    }

    fn work(&self) {
        // Even if the device panics, whoever waits for it goes on.
        let _done = Finished(&self.step);
        let mut desk = self.desk();
        if let Some(block) = desk.block.take() {
            let node = desk.seat.node();
            desk.result = Err(RenderError::NotANumber { node });
            desk.result = desk.seat.run(block);
        }
    }
}

struct Finished<'a>(&'a AtomicU8);

impl Drop for Finished<'_> {
    fn drop(&mut self) {
        self.0.store(DONE, Release);
    }
}

/// The work of one engine that waits for anyone. Only the thread that plays puts
/// anything here, and everything is gone from it at the end of a callback.
pub(crate) struct Table {
    jobs: Box<[Job]>,
    /// The numbers of the jobs in the order they came. It is a ring.
    waiting: Box<[AtomicU32]>,
    /// How many ever came, and how many of them have been taken.
    came: AtomicU64,
    taken: AtomicU64,
    /// Whether it is worth asking for help.
    pub(crate) helped: AtomicBool,
    crew: OnceLock<Arc<Crew>>,
}

impl Table {
    pub(crate) fn new(jobs: Vec<Job>) -> Self {
        Self {
            waiting: jobs.iter().map(|_| AtomicU32::new(0)).collect(),
            jobs: jobs.into(),
            came: AtomicU64::new(0),
            taken: AtomicU64::new(0),
            helped: AtomicBool::new(false),
            crew: OnceLock::new(),
        }
    }

    pub(crate) fn crew(&self) -> Option<&Arc<Crew>> {
        self.crew.get()
    }

    /// The desk of a job that nobody is at.
    pub(crate) fn desk(&self, number: usize) -> MutexGuard<'_, Desk> {
        self.jobs[number].desk()
    }

    /// Have a job done by anyone, or do it now if nobody could.
    pub(crate) fn put(&self, number: usize) {
        let job = &self.jobs[number];
        job.step.store(READY, Release);
        let crew = self.crew().filter(|_| self.helped.load(Relaxed));
        let came = self.came.load(Relaxed);
        let has_room = came - self.taken.load(Acquire) < self.waiting.len() as u64;
        let (Some(crew), Ok(place), true) = (crew, u32::try_from(number), has_room) else {
            if job.claim() {
                job.work();
            }
            return;
        };
        self.slot(came).store(place, Relaxed);
        self.came.store(came + 1, Release);
        crew.wake();
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "what is left over is less than a length"
    )]
    fn slot(&self, count: u64) -> &AtomicU32 {
        &self.waiting[(count % self.waiting.len() as u64) as usize]
    }

    /// Do something that nobody has begun. `false` if there is nothing.
    pub(crate) fn help(&self) -> bool {
        loop {
            let taken = self.taken.load(Acquire);
            if taken >= self.came.load(Acquire) {
                return false;
            }
            let number = self.slot(taken).load(Relaxed);
            // If someone else was faster, the number may be another one's already.
            let next = self
                .taken
                .compare_exchange(taken, taken + 1, AcqRel, Relaxed);
            if next.is_ok() {
                let job = &self.jobs[number as usize];
                if job.claim() {
                    job.work();
                    return true;
                }
            }
        }
    }

    /// Have a job done, and return the desk with the result on it.
    pub(crate) fn get(&self, number: usize) -> MutexGuard<'_, Desk> {
        let job = &self.jobs[number];
        loop {
            match job.step.load(Acquire) {
                DONE | IDLE => break,
                READY if job.claim() => {
                    job.work();
                    break;
                }
                _ if self.help() => {}
                _ => spin_loop(),
            }
        }
        job.step.store(IDLE, Relaxed);
        job.desk()
    }

    /// Nothing here is for anyone any more. Everything has been done by whoever
    /// needed it.
    pub(crate) fn clear(&self) {
        let came = self.came.load(Relaxed);
        self.taken.fetch_max(came, AcqRel);
    }
}

/// Threads that help whoever plays, for as many engines as there are.
pub struct Crew {
    helpers: Box<[OnceLock<Thread>]>,
    /// One bit for each helper that is asleep.
    asleep: AtomicU64,
    tables: Mutex<Vec<Arc<Table>>>,
    /// Goes up whenever the tables change.
    version: AtomicUsize,
    /// From which share of the time on they are asked for help.
    from: f32,
    over: AtomicBool,
}

impl fmt::Debug for Crew {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Crew")
            .field("helpers", &self.helpers.len())
            .field("from", &self.from)
            .finish_non_exhaustive()
    }
}

impl Crew {
    /// Room for some helpers. Each has to be a thread that calls [`Crew::help`]
    /// with a number of its own. They are only asked once playing takes more than
    /// a share of the time there is, because waking them costs something too.
    #[must_use]
    pub fn new(helpers: usize, from: f32) -> Arc<Self> {
        let helpers = helpers.min(MOST);
        Arc::new(Self {
            helpers: (0..helpers).map(|_| OnceLock::new()).collect(),
            asleep: AtomicU64::new(0),
            tables: Mutex::default(),
            version: AtomicUsize::new(0),
            from,
            over: AtomicBool::new(false),
        })
    }

    /// How many helpers there is room for.
    #[must_use]
    pub const fn size(&self) -> usize {
        self.helpers.len()
    }

    /// Whether help is worth it, if playing took this share of the time. Once it
    /// is, it stays so until there is very little left to do.
    pub(crate) fn is_worth_it(&self, share: f32, before: bool) -> bool {
        share > if before { self.from / 8.0 } else { self.from }
    }

    /// Work for an engine from now on.
    pub(crate) fn join(self: &Arc<Self>, table: &Arc<Table>) {
        if table.crew.set(Arc::clone(self)).is_ok() {
            self.tables().push(Arc::clone(table));
            self.version.fetch_add(1, Release);
        }
    }

    /// Work for it no more. The helpers let go of it when they next look.
    pub(crate) fn leave(&self, table: &Arc<Table>) {
        self.tables().retain(|other| !Arc::ptr_eq(other, table));
        self.version.fetch_add(1, Release);
        self.wake_all();
    }

    fn tables(&self) -> MutexGuard<'_, Vec<Arc<Table>>> {
        self.tables.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wake one helper, if any is asleep. It is the only thing here that asks the
    /// system for anything, and it returns at once.
    fn wake(&self) {
        let asleep = self.asleep.load(Acquire);
        if asleep == 0 {
            return;
        }
        let one = asleep.trailing_zeros();
        let bit = 1_u64 << one;
        if self.asleep.fetch_and(!bit, AcqRel) & bit != 0 {
            let helper = self.helpers.get(one as usize);
            if let Some(helper) = helper.and_then(OnceLock::get) {
                helper.unpark();
            }
        }
    }

    fn wake_all(&self) {
        while self.asleep.load(Acquire) != 0 {
            self.wake();
        }
    }

    /// Help until the crew is dismissed. This belongs on a thread of its own.
    pub fn help(&self, number: usize) {
        let Some(own) = self.helpers.get(number) else {
            return;
        };
        if own.set(thread::current()).is_err() {
            return;
        }
        let bit = 1_u64 << number;
        let (mut tables, mut version, mut looks) = (vec![], usize::MAX, 0);
        while !self.over.load(Acquire) {
            let newest = self.version.load(Acquire);
            if version != newest {
                tables.clone_from(&self.tables());
                version = newest;
            }
            if tables.iter().any(|table| table.help()) {
                looks = 0;
                continue;
            }
            if looks < LOOKS {
                looks += 1;
                spin_loop();
                continue;
            }
            // Say so first and look once more, so that nothing can come unseen.
            self.asleep.fetch_or(bit, AcqRel);
            let is_quiet = version == self.version.load(Acquire)
                && !self.over.load(Acquire)
                && !tables.iter().any(|table| table.has_work());
            if is_quiet {
                thread::park();
            }
            self.asleep.fetch_and(!bit, AcqRel);
            looks = 0;
        }
    }

    /// Send every helper home.
    pub fn dismiss(&self) {
        self.over.store(true, Release);
        for helper in self.helpers.iter().filter_map(OnceLock::get) {
            helper.unpark();
        }
    }
}

impl Table {
    fn has_work(&self) -> bool {
        self.taken.load(Acquire) < self.came.load(Acquire)
    }
}
