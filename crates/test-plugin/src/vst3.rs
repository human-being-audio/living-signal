//! The plugin as a VST3, in two halves that only know each other through the host:
//! one makes the sound, and the other knows what can be set.
//!
//! It holds a host to its side of the contract. It plays nothing before it is told
//! to start processing, and doesn't use a bus that the host hasn't activated.

#![expect(
    unsafe_code,
    reason = "VST3 is made of C++ objects, which nobody has written a safe way to"
)]

mod controller;
mod factory;
mod ports;
mod processor;

use std::{
    ffi::{CStr, c_char},
    mem::{self, MaybeUninit},
    ptr,
    sync::{Mutex, MutexGuard, PoisonError},
};

use vst3::{
    ComPtr, ComRef, ComWrapper,
    Steinberg::{
        IBStream, IBStreamTrait, IPluginFactory, TUID,
        Vst::{
            AudioBusBuffers, BusDirection, BusDirections_, Event, Event_::EventTypes_, IEventList,
            IEventListTrait, IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait,
            MediaType, MediaTypes, MediaTypes_, ParamID, ParamValue, ProcessContext,
            ProcessContext_::StatesAndFlags_, TChar,
        },
        int16, int32, kInvalidArgument, kResultFalse, kResultOk, tresult,
    },
    uid,
};

use crate::sound::{GAIN, MOST, NAMES, Settings, Song, Told, Touch};
use factory::Factory;

#[cfg(test)]
mod tests;

/// The half that makes the sound, which is what a host looks for:
/// `35AE7D30054A46A19E40E223DA852534`.
const PROCESSOR: TUID = uid(0x35AE_7D30, 0x054A_46A1, 0x9E40_E223, 0xDA85_2534);

/// The half that knows what can be set: `91345AAED5AB413987F632F7698CBBA4`.
const CONTROLLER: TUID = uid(0x9134_5AAE, 0xD5AB_4139, 0x87F6_32F7, 0x698C_BBA4);

/// What the second half remembers of its own.
const MAGIC: [u8; 4] = *b"ctrl";

/// What the halves say to each other when they are connected.
const HELLO: &CStr = c"hello";
const N: &CStr = c"n";
const SEVEN: i64 = 7;

/// The buses, in an order of our own.
const HEARD: usize = 0;
const SIDE_CHAIN: usize = 1;
const SAID: usize = 2;
const NOTES: usize = 3;

/// The constants of VST3 are of another type than what they are for, and of a
/// different one on Windows. All of them have the type of `MediaTypes`.
const fn number(of: MediaTypes) -> int32 {
    int32::from_ne_bytes(of.to_ne_bytes())
}

/// Every range goes from 0 to a power of two. Multiplying by that and dividing by it
/// only change the exponent, so nothing is ever rounded: a gain of 0.5 is 0.125 of
/// the way, and that is a gain of exactly 0.5 again.
fn plain(which: usize, normalized: ParamValue) -> f64 {
    normalized * f64::from(MOST[which])
}

fn normalized(which: usize, plain: f64) -> ParamValue {
    plain / f64::from(MOST[which])
}

/// Which setting has this number, if any does.
fn setting(id: ParamID) -> Option<usize> {
    let which = id as usize;
    (which < NAMES.len()).then_some(which)
}

#[expect(clippy::cast_possible_truncation, reason = "they are small numbers")]
const fn short(value: f64) -> f32 {
    value as f32
}

/// Nothing in here is left half done by a panic.
fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keep something of the host's, or nothing. What was there is let go of after the
/// lock, because that calls the host, which may call back.
fn keep<T>(place: &Mutex<Option<T>>, what: Option<T>) {
    let _gone = mem::replace(&mut *lock(place), what);
}

/// A text with zeros after it. There is always at least one.
fn narrow<const ROOM: usize>(text: &str) -> [c_char; ROOM] {
    let mut room = [0; ROOM];
    for (to, byte) in room.iter_mut().zip(text.bytes().take(ROOM - 1)) {
        *to = c_char::from_ne_bytes([byte]);
    }
    room
}

/// The same in 16 bits.
fn wide<const ROOM: usize>(text: &str) -> [TChar; ROOM] {
    let mut room = [0; ROOM];
    for (to, unit) in room.iter_mut().zip(text.encode_utf16().take(ROOM - 1)) {
        *to = unit;
    }
    room
}

/// Answer the host where it wants the answer.
///
/// # Safety
/// `to` is null, or there is room for a `T`.
unsafe fn give<T>(to: *mut T, what: Option<T>) -> tresult {
    match what {
        Some(what) if !to.is_null() => {
            // SAFETY: it isn't null, so there is room.
            unsafe { to.write(what) };
            kResultOk
        }
        _ => kInvalidArgument,
    }
}

/// The next bytes of a stream, or nothing if there are fewer.
///
/// # Safety
/// `from` is null or a stream.
unsafe fn read<const LENGTH: usize>(from: *mut IBStream) -> Option<[u8; LENGTH]> {
    // SAFETY: the caller promises this very thing.
    let from = unsafe { ComRef::from_raw(from) }?;
    let mut bytes = [0; LENGTH];
    let mut left = bytes.as_mut_slice();
    while !left.is_empty() {
        let (most, mut got) = (int32::try_from(left.len()).ok()?, 0);
        // SAFETY: there is room for that many.
        let went = unsafe { from.read(left.as_mut_ptr().cast(), most, &raw mut got) };
        // At the end it is not an error, only nothing.
        let got = usize::try_from(got).ok().filter(|&got| got > 0)?;
        left = left.get_mut(got..).filter(|_| went == kResultOk)?;
    }
    Some(bytes)
}

/// Write all of it, or say that it didn't go.
///
/// # Safety
/// `to` is null or a stream.
unsafe fn write(to: *mut IBStream, mut bytes: &[u8]) -> tresult {
    // SAFETY: the caller promises this very thing.
    let Some(to) = (unsafe { ComRef::from_raw(to) }) else {
        return kInvalidArgument;
    };
    while let Ok(most @ 1..) = int32::try_from(bytes.len()) {
        let mut took = 0;
        let from = bytes.as_ptr().cast_mut().cast();
        // SAFETY: there are that many, and a stream only reads them.
        let went = unsafe { to.write(from, most, &raw mut took) };
        let took = usize::try_from(took).ok().filter(|&took| took > 0);
        match took.and_then(|took| bytes.get(took..)) {
            Some(left) if went == kResultOk => bytes = left,
            _ => return kResultFalse,
        }
    }
    kResultOk
}

/// Which of our buses this is, if it is one.
fn bus(kind: MediaType, direction: BusDirection, index: int32) -> Option<usize> {
    const AUDIO: MediaType = number(MediaTypes_::kAudio);
    const EVENT: MediaType = number(MediaTypes_::kEvent);
    const IN: BusDirection = number(BusDirections_::kInput);
    const OUT: BusDirection = number(BusDirections_::kOutput);
    match (kind, direction, index) {
        (AUDIO, IN, 0) => Some(HEARD),
        (AUDIO, IN, 1) => Some(SIDE_CHAIN),
        (AUDIO, OUT, 0) => Some(SAID),
        (EVENT, IN, 0) => Some(NOTES),
        _ => None,
    }
}

/// The two sides of the first bus, if it has two.
///
/// # Safety
/// `buses` is null, or there are `count` of them, in 32 bits, as in a `ProcessData`.
unsafe fn sides(buses: *const AudioBusBuffers, count: int32) -> Option<[*mut f32; 2]> {
    if count < 1 {
        return None;
    }
    // SAFETY: there is at least one.
    let bus = unsafe { buses.as_ref() }.filter(|bus| bus.numChannels == 2)?;
    // SAFETY: it has a pointer for each of its two channels.
    let sides = unsafe {
        bus.__field0
            .channelBuffers32
            .cast::<[*mut f32; 2]>()
            .as_ref()
    }?;
    let is_there = sides.iter().all(|side| !side.is_null());
    is_there.then_some(*sides)
}

/// Where the song is, if the host says so.
///
/// # Safety
/// `context` is null or what the host has put in a `ProcessData`.
unsafe fn song(context: *const ProcessContext) -> Option<Song> {
    // SAFETY: the caller promises this very thing.
    let context = unsafe { context.as_ref() }?;
    // A beat that is not marked as valid says nothing, whatever it is.
    let needed = StatesAndFlags_::kPlaying
        | StatesAndFlags_::kProjectTimeMusicValid
        | StatesAndFlags_::kTempoValid;
    let needed = number(needed).cast_unsigned();
    Some(Song {
        is_playing: context.state & needed == needed,
        beat: context.projectTimeMusic,
        tempo: context.tempo,
        // It has no word for that.
        tempo_inc: 0.0,
    })
}

/// The frame that something is for. Nothing is for one before the block.
fn frame(offset: int32) -> u32 {
    u32::try_from(offset).unwrap_or(0)
}

/// Every setting that is turned during a block. From one point to the next it goes
/// in a straight line. The line to the first begins on the frame before the block,
/// with what it is `now`. Only a gain can be anywhere between, and the others stay
/// where they are until the frame of the next point.
fn turned(
    changes: ComRef<'_, IParameterChanges>,
    now: &Settings,
    tell: &mut impl FnMut(u32, Told),
) {
    // SAFETY: a plain question.
    let count = unsafe { changes.getParameterCount() };
    for index in 0..count {
        // SAFETY: the host still owns what it gives here.
        let Some(points) = (unsafe { ComRef::from_raw(changes.getParameterData(index)) }) else {
            continue;
        };
        // SAFETY: two plain questions.
        let (id, count) = unsafe { (points.getParameterId(), points.getPointCount()) };
        let Some(which) = setting(id) else { continue };
        let (mut before, mut from) = (-1, now.get(which));
        for point in 0..count {
            let (mut offset, mut value) = (0, 0.0);
            // SAFETY: it puts its answers in there.
            let went = unsafe { points.getPoint(point, &raw mut offset, &raw mut value) };
            if went == kResultOk {
                let value = short(plain(which, value));
                if which == GAIN {
                    let length = f64::from(offset - before);
                    for at in before + 1..offset {
                        let share = short(f64::from(at - before) / length);
                        let there = from + (value - from) * share;
                        tell(frame(at), Told::Set(which, there));
                    }
                }
                tell(frame(offset), Told::Set(which, value));
                (before, from) = (offset, value);
            }
        }
    }
}

/// Every note that begins or ends during a block.
fn played(events: ComRef<'_, IEventList>, tell: &mut impl FnMut(u32, Told)) {
    const ON: int32 = number(EventTypes_::kNoteOnEvent);
    const OFF: int32 = number(EventTypes_::kNoteOffEvent);
    let key = |pitch: int16| u16::try_from(pitch).ok();
    // SAFETY: a plain question.
    let count = unsafe { events.getEventCount() };
    for index in 0..count {
        let mut event = MaybeUninit::<Event>::zeroed();
        // SAFETY: there is room for one.
        let went = unsafe { events.getEvent(index, event.as_mut_ptr()) };
        // SAFETY: zeros are an event too, so it doesn't matter what was filled in.
        let event = unsafe { event.assume_init() };
        if went != kResultOk || event.busIndex != 0 {
            continue;
        }
        let told = match event.r#type.into() {
            ON => {
                // SAFETY: the type says which one it is.
                let on = unsafe { event.__field0.noteOn };
                // It counts in cents.
                let touch = Touch {
                    velocity: on.velocity.into(),
                    tuning: f64::from(on.tuning) / 100.0,
                };
                Told::NoteOn(key(on.pitch), touch)
            }
            OFF => {
                // SAFETY: the same.
                let off = unsafe { event.__field0.noteOff };
                let tuning = f64::from(off.tuning) / 100.0;
                Told::NoteOff(key(off.pitch), off.velocity.into(), Some(tuning))
            }
            _ => continue,
        };
        tell(frame(event.sampleOffset), told);
    }
}

/// Where a host starts. It owns what it gets.
// SAFETY: nothing else in here has that name.
#[unsafe(no_mangle)]
extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    let factory = ComWrapper::new(Factory).to_com_ptr();
    factory.map_or(ptr::null_mut(), ComPtr::into_raw)
}

/// A host calls this first, with the bundle. Hosts look for this very name, and the
/// example of the bindings has another one.
// SAFETY: nothing else in here has that name.
#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "C" fn bundleEntry(_: *mut std::ffi::c_void) -> bool {
    true
}

/// A host calls this last.
// SAFETY: nothing else in here has that name.
#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "C" fn bundleExit() -> bool {
    true
}

/// A host calls this first, with the library.
// SAFETY: nothing else in here has that name.
#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "C" fn ModuleEntry(_: *mut std::ffi::c_void) -> bool {
    true
}

/// A host calls this last.
// SAFETY: nothing else in here has that name.
#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "C" fn ModuleExit() -> bool {
    true
}
