//! The source clock counts original samples. A reverse window uses
//! the same age in a reading that already goes the other way.

use model::{OriginalFrames, SoundWindow, Speed};

#[test]
fn speeds_are_positive_reduced_ratios_ordered_by_value() {
    for (p, q) in [
        (0, 0),
        (1, 0),
        (0, 1),
        (1, 3),
        (3, 1),
        (u32::MAX, 1),
        (1, u32::MAX),
    ] {
        assert_eq!(Speed::new(p, q), None);
    }
    assert_eq!(Speed::new(24, 16).unwrap().ratio(), (3, 2));
    assert_eq!(Speed::new(u32::MAX, u32::MAX), Some(Speed::NORMAL));
    assert!(Speed::new(u32::MAX - 1, u32::MAX).unwrap() < Speed::NORMAL);
    assert!(Speed::new(2, 1).unwrap() > Speed::new(3, 2).unwrap());
}

fn source(p: u32, q: u32) -> OriginalFrames {
    OriginalFrames {
        first: 11,
        end: 2013,
        rate: 96_000,
        output: 48_000,
        speed: Speed::new(p, q).expect("a test speed"),
    }
}

#[test]
fn the_reverse_sample_clock_can_end_just_before_the_first_selected_frame() {
    // 48k at half speed. Six positions 0, 1/2, 1, 3/2, 2 and 5/2.
    let file = OriginalFrames {
        rate: 48_000,
        end: 14,
        ..source(1, 2)
    };
    assert_eq!(file.duration(), Some(6));
    for reverse in [true, false] {
        for age in -1..=6 {
            let want = match (age, reverse) {
                (0 | 1, true) | (4 | 5, false) => Some(13),
                (0 | 1, false) | (4 | 5, true) => Some(11),
                (2 | 3, _) => Some(12),
                _ => None,
            };
            assert_eq!(file.whole_at(age, reverse), want);
        }
    }
}

#[test]
fn the_advance_is_in_listening_order_even_when_the_file_runs_backwards() {
    let original = source(1, 2);
    let selection = SoundWindow {
        gain: model::ClipGain::UNITY,
        first: 51,
        end: 2002,
        fade_in: 0,
        fade_out: 0,
        reverse: true,
        map_rate: None,
        original: Some(original),
    };
    assert_eq!(selection.frame_at(0), Some(51));
    assert_eq!(selection.frame_at(1950), Some(2001));
    assert_eq!(selection.frame_at(1951), None);
    assert_eq!(original.whole_at(51, true), Some(1961));
    assert_eq!(original.whole_at(2001, true), Some(11));
    assert_eq!(original.whole_at(2002, true), None);
}

#[test]
fn original_transients_choose_the_nearest_output_frame_in_the_same_reading() {
    // Three original frames per output. 2002 frames give 668 positions.
    let file = source(3, 2);
    assert_eq!(file.duration(), Some(668));
    for (i, want) in [
        (10, None),
        (11, Some(0)),
        (12, Some(0)),
        (13, Some(1)),
        (14, Some(1)),
        (2012, Some(667)),
        (2013, None),
    ] {
        assert_eq!(file.nearest_age(i, false), want);
        assert_eq!(file.nearest_age(2023 - i, true), want);
    }
    let twice = source(2, 1);
    assert_eq!(twice.nearest_age(13, false), Some(1)); // half rounds up
    assert_eq!(twice.nearest_age(2012, false), Some(500));
    for file in [
        OriginalFrames { rate: 0, ..file },
        OriginalFrames { output: 0, ..file },
        OriginalFrames { end: 10, ..file },
    ] {
        assert_eq!(file.duration(), None);
        assert_eq!(file.nearest_age(12, false), None);
        assert_eq!(file.whole_at(0, true), None);
    }
}

#[test]
fn every_original_sample_belongs_to_the_side_of_the_cut_with_the_closest_output() {
    // Find the nearest timestamp by trying them all. Prefer the later
    // sample on a tie. Check where a crop or overview may split them.
    for width in 1_i64..=9 {
        for input in 1_i64..=7 {
            for output in 1_i64..=7 {
                for (p, q) in [(1_i64, 2_i64), (5, 4), (2, 1)] {
                    let count = (width * output * q + input * p - 1) / (input * p);
                    let near: Vec<_> = (0..width)
                        .map(|k| {
                            (0..count)
                                .min_by_key(|&i| ((i * input * p - k * output * q).abs(), -i))
                                .unwrap()
                        })
                        .collect();
                    let file = OriginalFrames {
                        first: 9,
                        end: 9 + width.unsigned_abs(),
                        rate: input.try_into().unwrap(),
                        output: output.try_into().unwrap(),
                        speed: Speed::new(p.try_into().unwrap(), q.try_into().unwrap()).unwrap(),
                    };
                    for age in 0..count {
                        let left = near.iter().filter(|&&i| i < age).count() as u64;
                        let right = near.iter().filter(|&&i| i <= age).count() as u64;
                        let e = file.end;
                        assert_eq!(
                            file.samples_at(age..age + 1, false),
                            Some(9 + left..9 + right)
                        );
                        assert_eq!(
                            file.samples_at(age..age + 1, true),
                            Some(e - right..e - left)
                        );
                    }
                    assert_eq!(file.samples_at(-1..2, false), None);
                    assert_eq!(file.samples_at(0..count + 1, true), None);
                    assert_eq!(
                        file.samples_at(count..count, false),
                        Some(file.end..file.end)
                    );
                }
            }
        }
    }
}
