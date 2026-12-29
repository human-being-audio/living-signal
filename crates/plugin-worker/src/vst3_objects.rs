//! What a VST3 plugin gets from the program that hosts it. Both sides count who
//! holds each of these, and it is gone once nobody does.
//!
//! A pointer that a plugin passes in is only borrowed. One that it gets back is
//! counted for it, except where VST3 lends it, which is noted there.

#![expect(
    unsafe_code,
    reason = "a plugin passes bare pointers, and only it knows what is there"
)]

mod application;
mod changes;
mod events;
mod message;
mod stream;
#[cfg(test)]
mod tests;

use vst3::Steinberg::{Vst::TChar, kInvalidArgument, kResultOk, tresult};

use self::message::{Attributes, Message};
pub(crate) use self::{application::Application, changes::Changes, events::Events, stream::Stream};

/// What a text says, up to the first null.
pub(crate) fn text(from: &[TChar]) -> String {
    let ends = from.iter().position(|&unit| unit == 0);
    String::from_utf16_lossy(&from[..ends.unwrap_or(from.len())])
}

/// Write as many whole letters as there is room for, and nulls after them. There
/// is always at least one.
pub(crate) fn write_text(from: &str, to: &mut [TChar]) {
    let mut length = 0;
    for letter in from.chars() {
        let mut units = [0; 2];
        let units = letter.encode_utf16(&mut units);
        let end = length + units.len();
        if end >= to.len() {
            break;
        }
        to[length..end].copy_from_slice(units);
        length = end;
    }
    to[length..].fill(0);
}

/// Put an answer where a plugin wants it. That only fails if it has not said where.
///
/// # Safety
///
/// Unless `to` is null, there is room for a `T`. It may lie anywhere.
unsafe fn put<T>(to: *mut T, what: T) -> tresult {
    if to.is_null() {
        return kInvalidArgument;
    }
    // SAFETY: there is room for it, as the caller promises.
    unsafe { to.write_unaligned(what) };
    kResultOk
}
