//! Everything is used the way a plugin does, through its interfaces. What is
//! expected comes from the headers of the SDK and how its own host answers.

mod application;
mod changes;
mod events;
mod message;
mod stream;

use vst3::{Interface, Steinberg::Vst::TChar};

use super::{Application, Attributes, Changes, Events, Message, Stream, text, write_text};
use crate::allocation::heap;

/// Insist that whatever something takes is freed again, and only once.
fn leaves_nothing(what: impl FnOnce()) {
    let (taken, freed) = heap(what);
    assert!(taken > 0, "the counter is not counting");
    assert_eq!(taken, freed);
}

/// How many hold an object, which is only told when that changes.
fn holders<I: Interface>(object: *mut I) -> usize {
    // SAFETY: the tests only ask while it is there, and this is balanced.
    unsafe {
        I::add_ref(object);
        I::release(object)
    }
}

fn utf16(text: &str) -> Vec<TChar> {
    text.encode_utf16().chain([0]).collect()
}

#[test]
fn a_text_ends_at_the_first_null() {
    assert_eq!(text(&[]), "");
    assert_eq!(text(&[0, 65]), "");
    assert_eq!(text(&[65, 66, 0, 67]), "AB");
    assert_eq!(text(&[65, 66]), "AB", "or where the room does");
    assert_eq!(text(&[0xD834, 0xDD1E, 0]), "\u{1D11E}");
    assert_eq!(text(&[65, 0xD834, 0]), "A\u{FFFD}", "half a letter");
}

#[test]
fn a_text_is_written_in_whole_letters_with_a_null_at_the_end() {
    let write = |from: &str, room: usize| {
        let mut to = vec![7; room];
        write_text(from, &mut to);
        to
    };
    assert_eq!(write("AB", 4), [65, 66, 0, 0]);
    assert_eq!(write("AB", 3), [65, 66, 0]);
    assert_eq!(write("AB", 2), [65, 0]);
    assert_eq!(write("AB", 1), [0]);
    assert_eq!(write("AB", 0), [] as [TChar; 0]);
    assert_eq!(write("", 2), [0, 0]);
    // A clef is two units long.
    assert_eq!(write("A\u{1D11E}B", 5), [65, 0xD834, 0xDD1E, 66, 0]);
    assert_eq!(write("A\u{1D11E}B", 4), [65, 0xD834, 0xDD1E, 0]);
    assert_eq!(write("A\u{1D11E}B", 3), [65, 0, 0], "and nothing after it");
}

/// The host makes them on one thread and uses some of them on another.
#[test]
fn all_of_them_can_go_to_another_thread() {
    fn can_go<T: Send + Sync>() {}
    can_go::<vst3::ComWrapper<Application>>();
    can_go::<vst3::ComWrapper<Attributes>>();
    can_go::<vst3::ComWrapper<Changes>>();
    can_go::<vst3::ComWrapper<Events>>();
    can_go::<vst3::ComWrapper<Message>>();
    can_go::<vst3::ComWrapper<Stream>>();
}
