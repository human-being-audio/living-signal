//! Sound between two frames, and files that grow.

use std::{
    f64::consts::TAU,
    io::{Cursor, ErrorKind},
};

use sound::{Filter, Frame, HEAD, Recording, SoundError, Writer};

#[expect(
    clippy::cast_possible_truncation,
    reason = "it is as exact as sound can be"
)]
fn wave(at: f64, turn: f64) -> Frame {
    [
        (libm::sin(TAU * turn * at) * 0.5) as f32,
        (libm::cos(TAU * turn * at) * 0.25) as f32,
    ]
}

fn tone(turn: f64) -> Vec<Frame> {
    (0..4_000_u32).map(|at| wave(f64::from(at), turn)).collect()
}

fn apart(one: Frame, other: Frame) -> f32 {
    (one[0] - other[0]).abs().max((one[1] - other[1]).abs())
}

#[test]
fn a_tone_is_the_same_between_its_frames() {
    let filter = Filter::new(1.0);
    // Turns for each frame. The last is at 21 kHz of 48.
    for turn in [0.001, 0.1, 0.437_5] {
        let sound = tone(turn);
        for step in 0..3_000_u32 {
            let place = 500.0 + f64::from(step) * 0.999_83;
            let apart = apart(filter.at(&sound, place), wave(place, turn));
            assert!(apart < 2e-6, "{apart} at {place}, {turn} turns a frame");
        }
    }
}

#[test]
fn what_never_changes_stays_and_silence_is_around_it() {
    let filter = Filter::new(1.0);
    let still = vec![[0.75, -1.0]; 1_000];
    for place in [300.0, 300.25, 499.999_9] {
        assert!(apart(filter.at(&still, place), [0.75, -1.0]) < 1e-6);
    }
    assert_eq!(filter.at(&still, -500.0), [0.0; 2]);
    assert_eq!(filter.at(&still, 1_500.0), [0.0; 2]);
    assert_eq!(filter.at(&[], 0.0), [0.0; 2]);
}

#[test]
fn what_is_too_high_for_the_slower_rate_is_gone() {
    // From 96 to 48 kHz, 30 kHz would come back as 18.
    let filter = Filter::new(0.5);
    let sound = tone(30.0 / 96.0);
    for step in 0..1_000_u32 {
        let heard = filter.at(&sound, 1_000.0 + f64::from(step) * 2.0);
        assert!(apart(heard, [0.0; 2]) < 1e-5, "{heard:?}");
    }
}

#[test]
fn a_file_that_grows_can_be_read_whenever_it_is_settled() {
    for channels in [1_u16, 2] {
        let mut file = Writer::new(Cursor::new(vec![]), 44_100, channels).unwrap();
        let mut whole: Vec<f32> = vec![];
        for part in 1..5_u8 {
            let some = vec![f32::from(part) / 8.0; usize::from(part) * 6];
            file.write(&some).unwrap();
            whole.extend(some);
            file.settle().unwrap();
            let read = Recording::read(file.get().get_ref()).unwrap();
            assert_eq!((read.rate, read.channels), (44_100, channels));
            let wide = |samples: &[f32]| [samples[0], samples[samples.len() - 1]];
            let heard: Vec<_> = whole.chunks(channels.into()).map(wide).collect();
            assert_eq!(read.frames, heard);
        }
    }
}

#[test]
fn blocks_and_slices_keep_the_sample_bits_and_channel_order() {
    let mut file = Writer::new(Cursor::new(vec![]), 48_000, 2).unwrap();
    let frames = [[0.5, -0.0], [-0.25, 1.0]];
    file.write_samples(frames.into_iter().flatten()).unwrap();
    file.write(&[0.0, 0.0]).unwrap();
    file.settle().unwrap();

    assert_eq!(file.frames(), 3);
    assert_eq!(
        &file.get().get_ref()[40..],
        &[
            24, 0, 0, 0, // Data length
            0, 0, 0, 0x3f, 0, 0, 0, 0x80, // 0.5 and negative zero
            0, 0, 0x80, 0xbe, 0, 0, 0x80, 0x3f, // -0.25 and 1
            0, 0, 0, 0, 0, 0, 0, 0, // Silence
        ],
    );
}

#[test]
fn a_block_that_cannot_be_written_in_full_is_not_counted() {
    let mut bytes = [0; HEAD + 8];
    let mut file = Writer::new(Cursor::new(&mut bytes[..]), 48_000, 1).unwrap();
    file.write(&[0.75]).unwrap();
    let error = file.write_samples([0.5, 0.25].into_iter()).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::WriteZero);
    assert_eq!(file.frames(), 1);
    file.settle().unwrap();
    assert_eq!(&file.get().get_ref()[40..44], &[4, 0, 0, 0]);
}

#[test]
fn a_file_that_was_never_settled_has_everything_all_the_same() {
    let mut file = Writer::new(Cursor::new(vec![]), 48_000, 1).unwrap();
    let nothing = Recording::read(file.get().get_ref());
    assert_eq!(nothing, Err(SoundError::Empty));
    file.write(&[0.5, -0.5]).unwrap();
    let read = Recording::read(file.get().get_ref()).unwrap();
    assert_eq!(read.frames, [[0.5; 2], [-0.5; 2]]);
}
