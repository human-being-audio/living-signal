//! The settings that change during a block, in either direction. All the room for
//! them is made in advance, so none of this allocates, frees or waits.
//!
//! One thread at a time uses these. Everything in them is atomic all the same,
//! which costs nothing without an order to keep, and leaves nothing for a plugin
//! to break if it uses more. Whatever passes them to the audio thread also has to
//! make sure that it sees what was put in before.

use std::{
    ptr,
    sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed},
};

use vst3::{
    Class, ComWrapper,
    Steinberg::{
        Vst::{IParamValueQueue, IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait},
        kInvalidArgument, kResultFalse, kResultOk, tresult,
    },
};

use super::put;

pub(crate) struct Changes {
    /// Each has room of its own, so one that a plugin holds on to can stay.
    queues: Box<[ComWrapper<Queue>]>,
    /// How many are in use. The others are only room.
    used: AtomicUsize,
}

/// How one setting changes. No two points are at the same offset, and the
/// earliest comes first.
struct Queue {
    id: AtomicU32,
    points: Box<[Point]>,
    used: AtomicUsize,
}

#[derive(Debug, Default)]
struct Point {
    offset: AtomicI32,
    /// The bits of an `f64`.
    value: AtomicU64,
}

impl Point {
    fn get(&self) -> (i32, f64) {
        let value = f64::from_bits(self.value.load(Relaxed));
        (self.offset.load(Relaxed), value)
    }

    fn set(&self, (offset, value): (i32, f64)) {
        self.offset.store(offset, Relaxed);
        self.value.store(value.to_bits(), Relaxed);
    }
}

/// VST3 counts in these.
fn count(many: usize) -> i32 {
    i32::try_from(many).unwrap_or(i32::MAX)
}

fn at<T>(all: &[T], index: i32) -> Option<&T> {
    all.get(usize::try_from(index).ok()?)
}

impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}

impl Queue {
    fn new(room: usize) -> ComWrapper<Self> {
        ComWrapper::new(Self {
            id: AtomicU32::new(0),
            points: (0..room).map(|_| Point::default()).collect(),
            used: AtomicUsize::new(0),
        })
    }

    fn points(&self) -> &[Point] {
        &self.points[..self.used.load(Relaxed)]
    }

    /// Where the point is now, unless there is no room for it.
    fn add(&self, offset: i32, value: f64) -> Option<usize> {
        let used = self.points();
        let after = used.partition_point(|point| point.get().0 <= offset);
        if let Some(same) = after.checked_sub(1)
            && used[same].get().0 == offset
        {
            used[same].set((offset, value));
            return Some(same);
        }
        let end = used.len();
        let room = self.points.get(after..=end)?;
        for pair in room.windows(2).rev() {
            pair[1].set(pair[0].get());
        }
        room[0].set((offset, value));
        self.used.store(end + 1, Relaxed);
        Some(after)
    }
}

impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> u32 {
        self.id.load(Relaxed)
    }

    unsafe fn getPointCount(&self) -> i32 {
        count(self.points().len())
    }

    unsafe fn getPoint(&self, index: i32, offset: *mut i32, value: *mut f64) -> tresult {
        if offset.is_null() || value.is_null() {
            return kInvalidArgument;
        }
        let Some(point) = at(self.points(), index) else {
            return kResultFalse;
        };
        let point = point.get();
        // SAFETY: neither is null, so they are numbers of the plugin's.
        unsafe {
            put(offset, point.0);
            put(value, point.1);
        }
        kResultOk
    }

    unsafe fn addPoint(&self, offset: i32, value: f64, index: *mut i32) -> tresult {
        let Some(at) = self.add(offset, value) else {
            return kResultFalse;
        };
        // SAFETY: it is null or a number of the plugin's.
        unsafe { put(index, count(at)) };
        kResultOk
    }
}

impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}

impl Changes {
    /// Room for this many settings, and for this many points of each. Not every
    /// plugin expects to be refused, so make room for all of its settings.
    pub(crate) fn new(queues: usize, points: usize) -> ComWrapper<Self> {
        Self::with_room(queues, |_| points)
    }

    /// The first queues can have more room than the rest.
    pub(crate) fn with_room(queues: usize, points: impl Fn(usize) -> usize) -> ComWrapper<Self> {
        ComWrapper::new(Self {
            queues: (0..queues).map(|index| Queue::new(points(index))).collect(),
            used: AtomicUsize::new(0),
        })
    }

    /// Give this setting a queue before putting any points in it.
    pub(crate) fn reserve(&self, id: u32) {
        let _full = self.queue(id);
    }

    pub(crate) fn clear(&self) {
        self.used.store(0, Relaxed);
    }

    /// Put a point where it belongs, in place of one that is there already. False
    /// if there is no room.
    pub(crate) fn add(&self, id: u32, offset: i32, value: f64) -> bool {
        let queue = self.queue(id);
        queue.is_some_and(|(_, queue)| queue.add(offset, value).is_some())
    }

    /// Every point of one setting after the other, the earliest first. A plugin
    /// can have said anything, even what is no number or not in the block.
    pub(crate) fn each(&self, take: &mut dyn FnMut(u32, i32, f64)) {
        for queue in self.queues() {
            let id = queue.id.load(Relaxed);
            for point in queue.points() {
                let (offset, value) = point.get();
                take(id, offset, value);
            }
        }
    }

    fn queues(&self) -> &[ComWrapper<Queue>] {
        &self.queues[..self.used.load(Relaxed)]
    }

    /// The queue of a setting and where it is. It is a new one if need be, unless
    /// there is no room.
    fn queue(&self, id: u32) -> Option<(usize, &ComWrapper<Queue>)> {
        let used = self.queues();
        let is_it = |queue: &ComWrapper<Queue>| queue.id.load(Relaxed) == id;
        if let Some(index) = used.iter().position(is_it) {
            return Some((index, &used[index]));
        }
        let index = used.len();
        let queue = self.queues.get(index)?;
        queue.id.store(id, Relaxed);
        queue.used.store(0, Relaxed);
        self.used.store(index + 1, Relaxed);
        Some((index, queue))
    }
}

/// Lend a queue to a plugin. It is not counted for it.
fn lend(queue: &ComWrapper<Queue>) -> *mut IParamValueQueue {
    let queue = queue.as_com_ref();
    queue.map_or(ptr::null_mut(), |queue| queue.as_ptr())
}

impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> i32 {
        count(self.queues().len())
    }

    unsafe fn getParameterData(&self, index: i32) -> *mut IParamValueQueue {
        at(self.queues(), index).map_or(ptr::null_mut(), lend)
    }

    unsafe fn addParameterData(&self, id: *const u32, index: *mut i32) -> *mut IParamValueQueue {
        if id.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: it is not null, so it is an id.
        let Some((at, queue)) = self.queue(unsafe { id.read_unaligned() }) else {
            return ptr::null_mut();
        };
        // SAFETY: it is null or a number of the plugin's.
        unsafe { put(index, count(at)) };
        lend(queue)
    }
}
