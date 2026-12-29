use std::{mem::MaybeUninit, ptr, thread};

use vst3::{
    ComPtr, ComWrapper,
    Steinberg::{
        Vst::{
            DataEvent, Event, Event__type0, IEventList, IEventListTrait, NoteOffEvent, NoteOnEvent,
        },
        kInvalidArgument, kResultFalse, kResultOk, tresult,
    },
};

use super::{Events, heap, holders, leaves_nothing};

// From `Event::EventTypes`.
const NOTE_ON: u16 = 0;
const NOTE_OFF: u16 = 1;
const DATA: u16 = 2;

fn events(room: usize) -> (ComWrapper<Events>, ComPtr<IEventList>) {
    let ours = Events::new(room);
    let theirs = ours.to_com_ptr().unwrap();
    (ours, theirs)
}

fn event(offset: i32, kind: u16, what: Event__type0) -> Event {
    Event {
        busIndex: 1,
        sampleOffset: offset,
        ppqPosition: 2.5,
        flags: 1,
        r#type: kind,
        __field0: what,
    }
}

fn on(offset: i32, pitch: i16) -> Event {
    let note = NoteOnEvent {
        channel: 3,
        pitch,
        tuning: 0.5,
        velocity: 0.75,
        length: 0,
        noteId: -1,
    };
    event(offset, NOTE_ON, Event__type0 { noteOn: note })
}

fn off(offset: i32, pitch: i16) -> Event {
    let note = NoteOffEvent {
        channel: 3,
        pitch,
        velocity: 0.25,
        noteId: -1,
        tuning: 0.0,
    };
    event(offset, NOTE_OFF, Event__type0 { noteOff: note })
}

fn get(theirs: &ComPtr<IEventList>, index: i32) -> Result<Event, tresult> {
    let mut room = MaybeUninit::uninit();
    // SAFETY: there is room for one, and it is there if it says so.
    unsafe {
        match theirs.getEvent(index, room.as_mut_ptr()) {
            went if went == kResultOk => Ok(room.assume_init()),
            why => Err(why),
        }
    }
}

fn add(theirs: &ComPtr<IEventList>, mut event: Event) -> tresult {
    // SAFETY: it is an event.
    unsafe { theirs.addEvent(&raw mut event) }
}

/// Which note, when, and whether it starts.
fn note(event: &Event) -> (i32, i16, bool) {
    assert_eq!((event.busIndex, event.flags), (1, 1));
    assert_eq!(event.ppqPosition.to_bits(), 2.5_f64.to_bits());
    // SAFETY: the kind says which of them it is. Reading the other one is not
    // allowed, because it can be longer.
    let (pitch, channel, velocity) = unsafe {
        match event.r#type {
            NOTE_ON => {
                let on = event.__field0.noteOn;
                (on.pitch, on.channel, on.velocity)
            }
            NOTE_OFF => {
                let off = event.__field0.noteOff;
                (off.pitch, off.channel, off.velocity + 0.5)
            }
            other => panic!("{other} is no note"),
        }
    };
    assert_eq!((channel, velocity.to_bits()), (3, 0.75_f32.to_bits()));
    (event.sampleOffset, pitch, event.r#type == NOTE_ON)
}

#[test]
fn a_plugin_reads_what_we_put_in_and_the_other_way_round() {
    let (ours, theirs) = events(3);
    assert!(ours.push(&on(0, 60)));
    assert!(ours.push(&off(5, 60)));
    assert_eq!(add(&theirs, on(5, 62)), kResultOk);
    // SAFETY: it may always be asked.
    assert_eq!(unsafe { theirs.getEventCount() }, 3);
    assert_eq!(ours.len(), 3);
    let expected = [(0, 60, true), (5, 60, false), (5, 62, true)];
    let seen = (0..3).map(|index| note(&ours.get(index).unwrap()));
    assert!(seen.eq(expected));
    let read = (0..3).map(|index| note(&get(&theirs, index).unwrap()));
    assert!(read.eq(expected));
}

#[test]
fn there_is_only_the_room_that_was_made() {
    let (ours, theirs) = events(2);
    assert!(ours.push(&on(0, 60)) && ours.push(&on(1, 61)));
    assert!(!ours.push(&on(2, 62)));
    assert_eq!(add(&theirs, on(2, 62)), kResultFalse);
    assert_eq!(ours.len(), 2);
    assert_eq!(note(&ours.get(1).unwrap()), (1, 61, true));

    ours.clear();
    assert_eq!(ours.len(), 0);
    assert!(ours.get(0).is_none(), "it is gone");
    assert_eq!(get(&theirs, 0).err(), Some(kResultFalse));
    assert_eq!(add(&theirs, off(3, 63)), kResultOk);
    assert_eq!(note(&ours.get(0).unwrap()), (3, 63, false));

    let (ours, theirs) = events(0);
    assert!(!ours.push(&on(0, 60)));
    assert_eq!(add(&theirs, on(0, 60)), kResultFalse);
}

#[test]
fn a_plugin_that_asks_for_nonsense_gets_nothing() {
    let (ours, theirs) = events(4);
    assert!(ours.push(&on(0, 60)));
    for index in [-1, 1, 4, i32::MAX, i32::MIN] {
        assert_eq!(get(&theirs, index).err(), Some(kResultFalse), "{index}");
    }
    assert!(ours.get(1).is_none() && ours.get(usize::MAX).is_none());
    // SAFETY: both may be null.
    unsafe {
        assert_eq!(theirs.getEvent(0, ptr::null_mut()), kInvalidArgument);
        assert_eq!(theirs.addEvent(ptr::null_mut()), kInvalidArgument);
    }
    assert_eq!(ours.len(), 1);
}

#[test]
fn data_is_passed_on_as_a_pointer() {
    let (ours, theirs) = events(1);
    let bytes = [0xF0, 0x7E, 0xF7];
    let data = DataEvent {
        size: 3,
        r#type: 0,
        bytes: bytes.as_ptr(),
    };
    assert_eq!(
        add(&theirs, event(0, DATA, Event__type0 { data })),
        kResultOk
    );
    let found = ours.get(0).unwrap();
    // SAFETY: the kind says that it is data.
    let data = unsafe { found.__field0.data };
    assert_eq!((found.r#type, data.size), (DATA, 3));
    assert_eq!(data.bytes, bytes.as_ptr());
}

#[test]
fn it_is_there_until_nobody_holds_it() {
    leaves_nothing(|| {
        let (ours, theirs) = events(4);
        assert_eq!(holders(theirs.as_ptr()), 2);
        assert!(ours.push(&on(7, 60)));
        drop(ours);
        assert_eq!(holders(theirs.as_ptr()), 1);
        assert_eq!(note(&get(&theirs, 0).unwrap()), (7, 60, true));
    });
}

#[test]
fn nothing_touches_the_heap_after_it_is_made() {
    let (ours, theirs) = events(16);
    let mut read = 0;
    let touched = heap(|| {
        for _ in 0..3 {
            ours.clear();
            for n in 0..20 {
                // Some find no room.
                ours.push(&on(n, 60));
                add(&theirs, off(n, 60));
            }
            read += (0..20).filter(|&n| get(&theirs, n).is_ok()).count();
            read += (0..20).filter(|&n| ours.get(n).is_some()).count();
        }
        drop(theirs.clone());
    });
    assert_eq!((touched, read), ((0, 0), 96));
}

#[test]
fn it_is_made_on_one_thread_and_used_on_another() {
    let (ours, theirs) = events(2);
    assert!(ours.push(&on(0, 60)));
    let ours = thread::spawn(move || {
        assert_eq!(note(&get(&theirs, 0).unwrap()), (0, 60, true));
        ours.clear();
        assert!(ours.push(&off(1, 61)));
        ours
    });
    let ours = ours.join().unwrap();
    assert_eq!(note(&ours.get(0).unwrap()), (1, 61, false));
}
