//! The decisions are the same whichever microphone is first or
//! whichever parts of a file happen to be in memory.

use sound::{Frame, Pages, Periods, Sound, write};
use std::{cell::Cell, io::Cursor};

const RATE: u32 = 48_000;

fn tone(i: usize) -> Frame {
    let phase = i16::try_from(i % 128).expect("one cycle");
    let sample = f32::from((phase - 64).abs() - 32) / 64.0;
    [sample, -sample]
}

#[test]
fn the_nearest_whole_number_of_cycles_to_thirteen_ms_wins() {
    let tone = Sound::new(RATE, (0..96_000).map(tone).collect());
    let quiet = Sound::new(RATE, vec![[0.0; 2]; 96_000]);
    let silent = Periods::find(std::slice::from_ref(&quiet), || false).unwrap();
    assert_eq!(silent.forward, [[0, 624]]);
    for files in [[tone.clone(), quiet.clone()], [quiet, tone]] {
        let guide = Periods::find(&files, || false).unwrap();
        assert_eq!(guide.forward, [[0, 640]]);
        assert_eq!(guide.reverse, [[0, 640]]);
    }
}

fn mic(hits: &[usize]) -> Sound {
    let mut frames = vec![[0.0; 2]; 96_000];
    for &at in hits {
        frames[at] = [0.25; 2];
    }
    Sound::new(RATE, frames)
}

#[test]
fn an_attack_in_either_microphone_begins_the_same_interval_for_both() {
    let near = mic(&[0, 24_000, 72_000]);
    let far = mic(&[7, 48_000, 72_007]);
    for files in [[near.clone(), far.clone()], [far, near]] {
        let guide = Periods::find(&files, || false).unwrap();
        assert_eq!(
            guide.forward,
            [[0, 624], [24_000, 624], [48_000, 624], [72_000, 624]]
        );
        assert_eq!(
            guide.reverse,
            [
                [0, 624],
                [23_992, 624],
                [47_999, 624],
                [71_999, 624],
                [95_992, 3]
            ]
        );
    }
}

#[test]
fn opening_pages_during_the_search_gives_the_same_decisions() {
    let frames: Vec<_> = (0..96_000).map(tone).collect();
    let file = write(RATE, &frames);
    let size = file.len() as u64;
    let pages = Pages::new(1 << 20);
    let long = Sound::long(Box::new(Cursor::new(file)), size, RATE, &pages).unwrap();
    let guide = Periods::find(&[long], || false).unwrap();
    assert_eq!(guide.forward, [[0, 640]]);
    assert_eq!(guide.reverse, [[0, 640]]);
}

#[test]
fn only_the_smallest_possible_interval_has_no_overlap() {
    for (length, lag) in [(1, 0), (2, 1), (3, 1), (4, 1), (5, 2), (6, 2)] {
        let sound = Sound::new(RATE, vec![[0.0; 2]; length]);
        let guide = Periods::find(&[sound], || false).unwrap();
        assert_eq!(guide.forward, [[0, lag]]);
        assert_eq!(guide.reverse, [[0, lag]]);
    }
}

#[test]
fn cancellation_and_mismatched_or_excessive_groups_leave_no_guide() {
    let silent = |rate, size| Sound::new(rate, vec![[0.0; 2]; size]);
    let normal = silent(RATE, 96_000);
    for files in [
        vec![],
        vec![normal.clone(), silent(44_100, 96_000)],
        vec![normal.clone(), silent(RATE, 96_001)],
        vec![normal.playback_only()],
        vec![normal.clone(); 33],
    ] {
        Periods::find(&files, || false).unwrap_err();
    }
    let polls = Cell::new(0);
    let result = Periods::find(&[normal], || {
        polls.set(polls.get() + 1);
        polls.get() >= 7
    });
    assert_eq!(polls.get(), 7);
    assert!(result.unwrap_err().contains("Cancelled"));
}
