//! The notes of a block, in either direction. All the room for them is made in
//! advance, so none of this allocates, frees or waits.

use std::cell::Cell;

use vst3::{
    Class, ComWrapper,
    Steinberg::{
        Vst::{Event, Event__type0, IEventList, IEventListTrait, NoteOnEvent},
        kInvalidArgument, kResultFalse, kResultOk, tresult,
    },
};

use super::put;

/// What fills the room until something is put there.
const BLANK: Event = Event {
    busIndex: 0,
    sampleOffset: 0,
    ppqPosition: 0.0,
    flags: 0,
    r#type: 0,
    __field0: Event__type0 {
        noteOn: NoteOnEvent {
            channel: 0,
            pitch: 0,
            tuning: 0.0,
            velocity: 0.0,
            length: 0,
            noteId: 0,
        },
    },
};

pub(crate) struct Events {
    events: Box<[Cell<Event>]>,
    used: Cell<usize>,
}

// SAFETY: nothing in here keeps two threads apart, so whoever has it must. One
// thread makes it and passes it on to the audio thread through something that
// keeps their order. From then on only that thread uses it, by itself or through
// the plugin, which may do so only while it is in `process`. Clones can be kept and
// dropped anywhere, since only the count is touched then, and that is atomic.
//
// An event has bytes that nobody has set, so it can't be made of atomics. If a
// plugin breaks its promise, it finds a mixture of two events. It never gets out of
// the list, because every place is checked against its length, which doesn't change.
unsafe impl Sync for Events {}

impl Class for Events {
    type Interfaces = (IEventList,);
}

impl Events {
    pub(crate) fn new(room: usize) -> ComWrapper<Self> {
        ComWrapper::new(Self {
            events: vec![Cell::new(BLANK); room].into(),
            used: Cell::new(0),
        })
    }

    pub(crate) fn clear(&self) {
        self.used.set(0);
    }

    /// Put one at the end. False if there is no room. Data and texts are not
    /// copied, so what it points to has to outlast its place in here.
    pub(crate) fn push(&self, event: &Event) -> bool {
        let used = self.used.get();
        let Some(room) = self.events.get(used) else {
            return false;
        };
        room.set(*event);
        self.used.set(used + 1);
        true
    }

    pub(crate) fn len(&self) -> usize {
        self.used.get()
    }

    /// If a plugin has put it there, what it points to is gone as soon as the
    /// plugin is called again.
    pub(crate) fn get(&self, index: usize) -> Option<Event> {
        self.events[..self.len()].get(index).map(Cell::get)
    }
}

impl IEventListTrait for Events {
    unsafe fn getEventCount(&self) -> i32 {
        i32::try_from(self.len()).unwrap_or(i32::MAX)
    }

    unsafe fn getEvent(&self, index: i32, event: *mut Event) -> tresult {
        let index = usize::try_from(index).ok();
        let Some(found) = index.and_then(|index| self.get(index)) else {
            return kResultFalse;
        };
        // SAFETY: it is null or room for an event.
        unsafe { put(event, found) }
    }

    unsafe fn addEvent(&self, event: *mut Event) -> tresult {
        if event.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: it is not null, so it is an event.
        if self.push(&unsafe { event.read_unaligned() }) {
            kResultOk
        } else {
            kResultFalse
        }
    }
}
