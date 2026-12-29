use std::{
    ffi::{CStr, c_void},
    ptr, slice, thread,
};

use vst3::{
    ComPtr, ComRef,
    Steinberg::{
        Vst::{IAttributeList, IAttributeListTrait, IMessage, IMessageTrait, TChar},
        kInvalidArgument, kResultFalse, kResultOk, tresult,
    },
};

use super::{Attributes, Message, heap, holders, leaves_nothing, utf16};

fn list() -> ComPtr<IAttributeList> {
    Attributes::new().to_com_ptr().unwrap()
}

fn whole(list: &ComPtr<IAttributeList>, id: &CStr) -> (tresult, i64) {
    let mut value = -1;
    // SAFETY: the name ends, and there is room for the answer.
    let went = unsafe { list.getInt(id.as_ptr(), &raw mut value) };
    (went, value)
}

fn real(list: &ComPtr<IAttributeList>, id: &CStr) -> (tresult, f64) {
    let mut value = -1.0;
    // SAFETY: the name ends, and there is room for the answer.
    let went = unsafe { list.getFloat(id.as_ptr(), &raw mut value) };
    (went, value)
}

/// What a text is in this much room, of which it is only told `size` bytes.
fn string<const ROOM: usize>(
    list: &ComPtr<IAttributeList>,
    id: &CStr,
    size: u32,
) -> (tresult, [TChar; ROOM]) {
    let mut room = [7; ROOM];
    assert!(size as usize <= size_of_val(&room));
    // SAFETY: the name ends, and there is that much room.
    let went = unsafe { list.getString(id.as_ptr(), room.as_mut_ptr(), size) };
    (went, room)
}

/// Where some bytes are and how many. The plugin's own are in there before.
fn binary(list: &ComPtr<IAttributeList>, id: &CStr) -> (tresult, *const c_void, u32) {
    let (mut data, mut size) = (ptr::null(), 99);
    // SAFETY: the name ends, and there is room for the answers.
    let went = unsafe { list.getBinary(id.as_ptr(), &raw mut data, &raw mut size) };
    (went, data, size)
}

fn set_text(list: &ComPtr<IAttributeList>, id: &CStr, text: &str) {
    // SAFETY: both end.
    let went = unsafe { list.setString(id.as_ptr(), utf16(text).as_ptr()) };
    assert_eq!(went, kResultOk);
}

fn set_bytes(list: &ComPtr<IAttributeList>, id: &CStr, bytes: &[u8]) {
    let size = u32::try_from(bytes.len()).unwrap();
    // SAFETY: the name ends, and there are that many bytes.
    let went = unsafe { list.setBinary(id.as_ptr(), bytes.as_ptr().cast(), size) };
    assert_eq!(went, kResultOk);
}

#[test]
fn values_come_back_as_they_were_set() {
    let list = list();
    // SAFETY: the names end.
    unsafe {
        assert_eq!(list.setInt(c"whole".as_ptr(), i64::MIN), kResultOk);
        assert_eq!(list.setFloat(c"real".as_ptr(), 0.1), kResultOk);
    }
    set_text(&list, c"text", "Bass");
    set_bytes(&list, c"bytes", &[0, 1, 0, 255]);

    assert_eq!(whole(&list, c"whole"), (kResultOk, i64::MIN));
    assert_eq!(real(&list, c"real"), (kResultOk, 0.1));
    assert_eq!(
        string(&list, c"text", 10),
        (kResultOk, [66, 97, 115, 115, 0])
    );
    let (went, data, size) = binary(&list, c"bytes");
    assert_eq!((went, size), (kResultOk, 4));
    // SAFETY: that is how many there are.
    let bytes = unsafe { slice::from_raw_parts(data.cast::<u8>(), 4) };
    assert_eq!(bytes, [0, 1, 0, 255]);
}

#[test]
fn a_value_of_another_kind_or_name_is_not_there() {
    let list = list();
    // SAFETY: the name ends.
    unsafe { list.setInt(c"a".as_ptr(), 5) };
    assert_eq!(whole(&list, c"A"), (kResultFalse, -1), "it is left alone");
    assert_eq!(real(&list, c"a"), (kResultFalse, -1.0));
    assert_eq!(string(&list, c"a", 4), (kResultFalse, [7, 7]));
    assert_eq!(binary(&list, c"a"), (kResultFalse, ptr::null(), 0));

    // Setting it again makes it something else.
    set_text(&list, c"a", "");
    assert_eq!(whole(&list, c"a"), (kResultFalse, -1));
    assert_eq!(string(&list, c"a", 4), (kResultOk, [0, 7]));
}

#[test]
fn a_text_is_cut_to_the_room_there_is_and_always_ends() {
    let list = list();
    set_text(&list, c"a", "AB");
    assert_eq!(string(&list, c"a", 8), (kResultOk, [65, 66, 0, 7]));
    assert_eq!(string(&list, c"a", 6), (kResultOk, [65, 66, 0]));
    assert_eq!(
        string(&list, c"a", 5),
        (kResultOk, [65, 0, 7]),
        "it is bytes"
    );
    assert_eq!(string(&list, c"a", 4), (kResultOk, [65, 0]));
    assert_eq!(string(&list, c"a", 2), (kResultOk, [0]));
    assert_eq!(string(&list, c"a", 1), (kInvalidArgument, [7]));
    assert_eq!(string(&list, c"a", 0), (kInvalidArgument, [7]));

    // A clef is two units long, and half of one is no letter.
    set_text(&list, c"a", "A\u{1D11E}B");
    assert_eq!(string(&list, c"a", 6), (kResultOk, [65, 0, 7]));
    let clef = [65, 0xD834, 0xDD1E, 0];
    assert_eq!(string(&list, c"a", 8), (kResultOk, clef));
}

/// Some plugins pack what they send as tightly as they can.
#[test]
fn a_plugin_may_keep_its_answers_at_odd_addresses() {
    let list = list();
    let mut room = [0_u64; 3];
    // SAFETY: it stays inside the room.
    let odd = unsafe { room.as_mut_ptr().cast::<u8>().add(1) };
    // SAFETY: the names end, and there is room for each answer from there on.
    unsafe {
        odd.cast::<[TChar; 3]>().write_unaligned([65, 66, 0]);
        assert_eq!(list.setString(c"text".as_ptr(), odd.cast()), kResultOk);
        assert_eq!(string(&list, c"text", 6), (kResultOk, [65, 66, 0]));
        set_text(&list, c"text", "CD");
        assert_eq!(list.getString(c"text".as_ptr(), odd.cast(), 6), kResultOk);
        assert_eq!(odd.cast::<[TChar; 3]>().read_unaligned(), [67, 68, 0]);

        list.setInt(c"whole".as_ptr(), 0x0102_0304_0506_0708);
        assert_eq!(list.getInt(c"whole".as_ptr(), odd.cast()), kResultOk);
        assert_eq!(odd.cast::<i64>().read_unaligned(), 0x0102_0304_0506_0708);
    }
}

#[test]
fn nothing_happens_without_a_name_or_anywhere_to_put_it() {
    let list = list();
    let (nameless, name) = (ptr::null(), c"a".as_ptr());
    let (mut size, mut data, bytes) = (99, ptr::null(), [1_u8, 2]);
    let (text, data_at, size_at) = (utf16("A"), &raw mut data, &raw mut size);
    let bytes = bytes.as_ptr().cast();
    // SAFETY: the name ends, and everything else is null or there.
    unsafe {
        let mut room = [7; 2];
        for went in [
            list.setInt(nameless, 1),
            list.setFloat(nameless, 1.0),
            list.setString(nameless, text.as_ptr()),
            list.setBinary(nameless, bytes, 2),
            list.getInt(nameless, &raw mut *Box::new(0)),
            list.getFloat(nameless, &raw mut *Box::new(0.0)),
            list.getString(nameless, room.as_mut_ptr(), 4),
            list.getBinary(nameless, data_at, size_at),
            list.setString(name, ptr::null()),
            list.setBinary(name, ptr::null(), 2),
        ] {
            assert_eq!(went, kInvalidArgument);
        }
        assert_eq!(room, [7; 2]);

        assert_eq!(list.setInt(name, 1), kResultOk);
        assert_eq!(list.getInt(name, ptr::null_mut()), kInvalidArgument);
        assert_eq!(list.setFloat(name, 1.0), kResultOk);
        assert_eq!(list.getFloat(name, ptr::null_mut()), kInvalidArgument);
        assert_eq!(list.setString(name, text.as_ptr()), kResultOk);
        assert_eq!(list.getString(name, ptr::null_mut(), 4), kInvalidArgument);
        assert_eq!(list.setBinary(name, ptr::null(), 0), kResultOk);
        assert_eq!(
            list.getBinary(name, ptr::null_mut(), size_at),
            kInvalidArgument
        );
        assert_eq!(
            list.getBinary(name, data_at, ptr::null_mut()),
            kInvalidArgument
        );
    }
    let (went, _, size) = binary(&list, c"a");
    assert_eq!((went, size), (kResultOk, 0), "no bytes are bytes too");
}

#[test]
fn bytes_stay_where_they_are_until_they_are_set_again() {
    let list = list();
    set_bytes(&list, c"a", b"stay");
    let (_, data, _) = binary(&list, c"a");
    // Enough for the list to move everything that is in it.
    for n in 0..200 {
        let name = std::ffi::CString::new(format!("{n}")).unwrap();
        set_bytes(&list, &name, &[0; 4]);
    }
    assert_eq!(binary(&list, c"a"), (kResultOk, data, 4));
    // SAFETY: that is how many there are, and nobody has set them since.
    let bytes = unsafe { slice::from_raw_parts(data.cast::<u8>(), 4) };
    assert_eq!(bytes, b"stay");
}

fn name(message: &ComPtr<IMessage>) -> Option<&CStr> {
    // SAFETY: it is null or ends, and it is not set again while this is used.
    unsafe {
        let name = message.getMessageID();
        (!name.is_null()).then(|| CStr::from_ptr(name))
    }
}

#[test]
fn a_message_has_a_name_and_one_list() {
    let message: ComPtr<IMessage> = Message::new().to_com_ptr().unwrap();
    assert_eq!(name(&message), None);
    {
        let theirs = c"Hello".to_owned();
        // SAFETY: it ends.
        unsafe { message.setMessageID(theirs.as_ptr()) };
    }
    assert_eq!(name(&message), Some(c"Hello"), "it is a copy");
    // SAFETY: what it lends ends, and it is copied before it is let go.
    unsafe { message.setMessageID(message.getMessageID()) };
    assert_eq!(name(&message), Some(c"Hello"));
    // SAFETY: it may be null.
    unsafe { message.setMessageID(ptr::null()) };
    assert_eq!(name(&message), None);

    // SAFETY: the list is there as long as the message is.
    unsafe {
        let list = message.getAttributes();
        assert_eq!(message.getAttributes(), list);
        assert_eq!(holders(list), 1, "it is lent");
        let list = ComRef::from_raw(list).unwrap();
        assert_eq!(list.setInt(c"a".as_ptr(), 3), kResultOk);
        assert_eq!(whole(&list.to_com_ptr(), c"a"), (kResultOk, 3));
    }
}

#[test]
fn they_are_there_until_nobody_holds_them() {
    leaves_nothing(|| {
        let ours = Message::new();
        let theirs: ComPtr<IMessage> = ours.to_com_ptr().unwrap();
        assert_eq!(holders(theirs.as_ptr()), 2);
        drop(ours);
        // SAFETY: the name ends, and the message is still there.
        let list = unsafe {
            theirs.setMessageID(c"a".as_ptr());
            ComRef::from_raw(theirs.getAttributes())
                .unwrap()
                .to_com_ptr()
        };
        set_bytes(&list, c"a", &[1; 9]);
        set_bytes(&list, c"a", &[2; 9]);
        set_text(&list, c"b", "text");
        // A plugin that holds on to the list keeps only that.
        let (_, freed) = heap(|| drop(theirs));
        assert!(freed > 0);
        assert_eq!(holders(list.as_ptr()), 1);
        assert_eq!(binary(&list, c"a").2, 9);
    });
}

#[test]
fn both_halves_can_use_a_message_at_once() {
    const TIMES: i64 = if cfg!(miri) { 40 } else { 5_000 };
    let message: ComPtr<IMessage> = Message::new().to_com_ptr().unwrap();
    thread::scope(|scope| {
        for own in [c"0", c"1", c"2"] {
            let message = message.clone();
            scope.spawn(move || {
                // SAFETY: the list is there as long as the message is.
                let list = unsafe { ComRef::from_raw(message.getAttributes()) };
                let list = list.unwrap().to_com_ptr();
                for n in 0..TIMES {
                    // SAFETY: the names end.
                    unsafe {
                        list.setInt(own.as_ptr(), n);
                        list.setInt(c"shared".as_ptr(), n);
                        message.setMessageID(own.as_ptr());
                    }
                    set_text(&list, c"text", "whole");
                    assert_eq!(whole(&list, own), (kResultOk, n));
                    let (went, value) = whole(&list, c"shared");
                    assert_eq!(went, kResultOk);
                    assert!((0..TIMES).contains(&value));
                    let text = [119, 104, 111, 108, 101, 0];
                    assert_eq!(string(&list, c"text", 12), (kResultOk, text));
                }
            });
        }
    });
    assert_eq!(holders(message.as_ptr()), 1);
}
