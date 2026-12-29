//! See the events through the same interface as the processor.

use std::{mem::MaybeUninit, sync::mpsc::sync_channel};

use ::vst3::Steinberg::Vst::IEventListTrait;

use super::*;
use crate::vst3::remap::Processor;

fn playing(held: Box<Held>) -> Playing {
    let (to_sound, from_window) = sync_channel(1);
    let line = Line {
        handler: ComWrapper::new(Handler::new(to_sound)),
        known: Known::default(),
        from_window,
        to_window: sync_channel(1).0,
    };
    let processor = ComWrapper::new(Processor::default()).to_com_ptr().unwrap();
    let mut playing = Playing::new(
        processor,
        line,
        (48_000, 0),
        crate::ports::Layout::default(),
        (0, None),
        held,
    );
    playing.arrive();
    playing
}

fn hear(
    playing: &mut Playing,
    starts_over: bool,
    told: &[(u32, What)],
) -> Vec<(i32, bool, i16, f32, f32)> {
    let piece = Piece {
        starts_over,
        ..Piece::default()
    };
    let mut block = Block::default();
    block
        .told
        .extend(told.iter().map(|&(at, what)| Told { at, what }));
    let touched = crate::allocation::heap(|| {
        playing.play(Job { frames: 64, piece }, &mut block);
    });
    assert_eq!(touched, (0, 0));
    assert!(!block.failed);
    let list = playing.told.to_com_ptr::<IEventList>().unwrap();
    let mut notes = Vec::new();
    // SAFETY: the list is ours until the next block. Each successful read
    // initializes one event and its type determines which field is live.
    unsafe {
        for index in 0..list.getEventCount() {
            let mut room = MaybeUninit::uninit();
            assert_eq!(list.getEvent(index, room.as_mut_ptr()), kResultOk);
            let event = room.assume_init();
            let at = event.sampleOffset;
            if event.r#type == 0 {
                let on = event.__field0.noteOn;
                assert_eq!((on.channel, on.noteId), (0, -1));
                notes.push((at, true, on.pitch, on.velocity, on.tuning));
            } else {
                assert_eq!(event.r#type, 1);
                let off = event.__field0.noteOff;
                assert_eq!((off.channel, off.noteId), (0, -1));
                notes.push((at, false, off.pitch, off.velocity, off.tuning));
            }
        }
    }
    notes
}

fn on(key: u8, velocity: u16, parts: i32) -> What {
    What::NoteOn {
        key,
        velocity: Velocity::new(velocity),
        tuning: Tuning::new(parts),
    }
}

fn full(key: u8) -> What {
    What::NoteOff {
        key,
        velocity: Velocity::FULL,
    }
}

#[test]
fn a_release_keeps_the_tuning_of_its_own_strike() {
    let mut current = playing(Box::default());
    let mut hear = |starts_over, told: &[(u32, What)]| hear(&mut current, starts_over, told);
    assert_eq!(
        hear(
            false,
            &[
                (2, on(60, 65_535, -(1 << 24))),
                (9, on(60, 0, 0)),
                (15, full(60))
            ]
        ),
        [
            (2, true, 60, 1.0, -50.0),
            (9, false, 60, 0.0, -50.0),
            (9, true, 60, 0.0, 0.0),
            (15, false, 60, 1.0, 0.0)
        ],
    );
    assert_eq!(
        hear(
            false,
            &[(1, on(0, 0, i32::MIN)), (63, on(127, 65_535, i32::MAX))]
        ),
        [(1, true, 0, 0.0, -6_400.0), (63, true, 127, 1.0, 6_400.0)],
    );
    assert_eq!(
        hear(
            false,
            &[
                (0, What::off(0)),
                (0, on(0, 65_535, 1 << 24)),
                (5, full(127))
            ]
        ),
        [
            (0, false, 0, 0.0, -6_400.0),
            (0, true, 0, 1.0, 50.0),
            (5, false, 127, 1.0, 6_400.0)
        ],
    );
    assert_eq!(hear(true, &[]), [(0, false, 0, 0.0, 50.0)]);
    assert_eq!(hear(false, &[(2, full(0))]), [(2, false, 0, 1.0, 0.0)]);

    current.rest();
}

#[test]
fn the_same_plugin_can_resume_with_a_key_down() {
    let mut first = playing(Box::default());
    let cent = 100.0_f32 / 33_554_432.0;
    assert_eq!(
        hear(&mut first, false, &[(63, on(60, 1, 1))]),
        [(63, true, 60, 1.0 / 65_535.0, cent)]
    );
    first.rest();
    first.arrive();
    assert_eq!(
        hear(&mut first, false, &[(0, full(60))]),
        [(0, false, 60, 1.0, cent)]
    );
    assert_eq!(
        hear(&mut first, false, &[(1, on(60, 65_535, -1))]),
        [(1, true, 60, 1.0, -cent)]
    );
    first.rest();
    let mut next = playing(first.held);
    assert_eq!(
        hear(&mut next, false, &[(1, full(60))]),
        [(1, false, 60, 1.0, -cent)]
    );
    next.rest();
}

#[test]
fn every_replacement_fits_even_when_all_keys_were_down() {
    let mut current = playing(Box::default());
    let held: Vec<_> = (0..128).map(|key| (0, on(key, 1, 1))).collect();
    assert_eq!(hear(&mut current, false, &held).len(), 128);
    let repeated = vec![(63, on(60, 65_535, 1 << 24)); 4_480];
    let notes = hear(&mut current, true, &repeated);
    assert_eq!(notes.len(), 9_087);
    assert_eq!(notes[9_085], (63, false, 60, 0.0, 50.0));
    assert_eq!(notes[9_086], (63, true, 60, 1.0, 50.0));
    current.rest();
}

#[test]
fn an_oversize_request_cannot_take_a_release_from_the_next_block() {
    let mut current = playing(Box::default());
    let _first = hear(&mut current, false, &[(0, on(60, 65_535, 1 << 24))]);
    let mut block = Block::default();
    block.told.resize(
        4_481,
        Told {
            at: 1,
            what: What::off(60),
        },
    );
    let job = Job {
        frames: 64,
        piece: Piece::default(),
    };
    current.play(job, &mut block);
    assert!(block.failed);
    assert_eq!(
        hear(&mut current, false, &[(2, full(60))]),
        [(2, false, 60, 1.0, 50.0)]
    );
    current.rest();
}
