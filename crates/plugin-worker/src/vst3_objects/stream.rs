//! Bytes in memory that a plugin reads and writes like a file. It is how it says
//! what to remember, and how it is told.

use std::{
    ffi::c_void,
    mem,
    sync::{Mutex, MutexGuard, PoisonError},
};

use vst3::{
    Class, ComWrapper,
    Steinberg::{
        IBStream,
        IBStream_::{IStreamSeekMode, IStreamSeekMode_},
        IBStreamTrait, ISizeableStream, ISizeableStreamTrait, kInvalidArgument, kOutOfMemory,
        kResultOk, tresult,
    },
};

use super::put;

/// The longest that a plugin can make one, in bytes.
pub(crate) const MOST: usize = 256 << 20;

pub(crate) struct Stream(Mutex<Tape>);

#[derive(Debug, Default)]
struct Tape {
    bytes: Vec<u8>,
    /// Where the next byte is read or written. It can be past the end.
    at: usize,
}

impl Class for Stream {
    type Interfaces = (IBStream, ISizeableStream);
}

impl Stream {
    /// It starts at the first of these bytes.
    pub(crate) fn new(bytes: Vec<u8>) -> ComWrapper<Self> {
        ComWrapper::new(Self(Mutex::new(Tape { bytes, at: 0 })))
    }

    /// Everything in it, wherever it is by now. That leaves it empty.
    pub(crate) fn take(&self) -> Vec<u8> {
        mem::take(&mut *self.tape()).bytes
    }

    fn tape(&self) -> MutexGuard<'_, Tape> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Tape {
    /// Anything new in it is zero.
    fn resize(&mut self, length: usize) -> tresult {
        let more = length.saturating_sub(self.bytes.len());
        if length > MOST || self.bytes.try_reserve(more).is_err() {
            return kOutOfMemory;
        }
        self.bytes.resize(length, 0);
        kResultOk
    }
}

/// How many bytes there are to copy, unless that makes no sense.
fn length(buffer: *mut c_void, count: i32) -> Option<usize> {
    let count = usize::try_from(count).ok()?;
    (count == 0 || !buffer.is_null()).then_some(count)
}

impl IBStreamTrait for Stream {
    unsafe fn read(&self, buffer: *mut c_void, count: i32, done: *mut i32) -> tresult {
        // SAFETY: it is null or a number of the plugin's.
        unsafe { put(done, 0) };
        let Some(most) = length(buffer, count) else {
            return kInvalidArgument;
        };
        let mut tape = self.tape();
        // Reading past the end goes back to it, as it does in the SDK's own.
        let from = tape.at.min(tape.bytes.len());
        let left = &tape.bytes[from..];
        let length = left.len().min(most);
        // SAFETY: there is room for `count` bytes, and this is not more. They are
        // not in our own memory, which no plugin has a pointer to.
        unsafe {
            buffer
                .cast::<u8>()
                .copy_from_nonoverlapping(left.as_ptr(), length);
        };
        tape.at = from + length;
        // SAFETY: as above. It is no more than `count`.
        unsafe { put(done, i32::try_from(length).unwrap_or(count)) };
        kResultOk
    }

    unsafe fn write(&self, buffer: *mut c_void, count: i32, done: *mut i32) -> tresult {
        // SAFETY: it is null or a number of the plugin's.
        unsafe { put(done, 0) };
        let Some(length) = length(buffer, count) else {
            return kInvalidArgument;
        };
        if length == 0 {
            return kResultOk;
        }
        let mut tape = self.tape();
        let (from, end) = (tape.at, tape.at.saturating_add(length));
        if end > tape.bytes.len() {
            let went = tape.resize(end);
            if went != kResultOk {
                return went;
            }
        }
        let room = &mut tape.bytes[from..end];
        // SAFETY: there are `count` bytes there, and room for as many. They are not
        // in our own memory, which no plugin has a pointer to.
        unsafe {
            room.as_mut_ptr()
                .copy_from_nonoverlapping(buffer.cast(), length);
        };
        tape.at = end;
        // SAFETY: as above.
        unsafe { put(done, count) };
        kResultOk
    }

    unsafe fn seek(&self, by: i64, from: i32, now: *mut i64) -> tresult {
        let mut tape = self.tape();
        let from = match IStreamSeekMode::try_from(from) {
            Ok(IStreamSeekMode_::kIBSeekSet) => 0,
            Ok(IStreamSeekMode_::kIBSeekCur) => tape.at,
            Ok(IStreamSeekMode_::kIBSeekEnd) => tape.bytes.len(),
            _ => return kInvalidArgument,
        };
        let to = i64::try_from(from)
            .ok()
            .and_then(|from| from.checked_add(by));
        let Some((to, at)) = to.and_then(|to| Some((to, usize::try_from(to).ok()?))) else {
            return kInvalidArgument;
        };
        tape.at = at;
        // SAFETY: it is null or a number of the plugin's.
        unsafe { put(now, to) };
        kResultOk
    }

    unsafe fn tell(&self, now: *mut i64) -> tresult {
        let at = i64::try_from(self.tape().at).unwrap_or(i64::MAX);
        // SAFETY: it is null or a number of the plugin's.
        unsafe { put(now, at) }
    }
}

impl ISizeableStreamTrait for Stream {
    unsafe fn getStreamSize(&self, size: *mut i64) -> tresult {
        let length = i64::try_from(self.tape().bytes.len()).unwrap_or(i64::MAX);
        // SAFETY: it is null or a number of the plugin's.
        unsafe { put(size, length) }
    }

    unsafe fn setStreamSize(&self, size: i64) -> tresult {
        let Ok(length) = usize::try_from(size) else {
            return kInvalidArgument;
        };
        self.tape().resize(length)
    }
}
