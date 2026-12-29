//! Two physical rates and different speeds each advance one original
//! sample per output. The expected values need no sampler or player.

use super::{Arc, Frame, Payload, Previous, Reel, Sound, SoundWindow, Voice, bits};
use model::{OriginalFrames, Speed};

fn sample(id: u64, frame: u16) -> Frame {
    let n = f32::from(frame);
    let right = if frame % 5 == 1 {
        -0.0
    } else {
        (n - 113.0) / 337.0
    };
    [if id == 1 { n / 731.0 } else { -n / 571.0 }, right]
}

fn window(incoming: bool) -> SoundWindow {
    let (rate, speed) = if incoming {
        (24_000, Speed::new(2, 1).unwrap())
    } else {
        (96_000, Speed::new(1, 2).unwrap())
    };
    let range = OriginalFrames {
        first: 11,
        end: 411,
        rate,
        output: 48_000,
        speed,
    };
    let (fade_in, fade_out) = if incoming { (129, 32) } else { (0, 87) };
    SoundWindow {
        gain: model::ClipGain::UNITY,
        map_rate: None,
        original: Some(range),
        first: 93,
        end: 317,
        reverse: incoming,
        fade_in,
        fade_out,
    }
}

fn pair(absent: u64) -> Reel {
    let file = |id| {
        if id & absent != 0 {
            return None;
        }
        let rate = if id == 1 { 96_000 } else { 24_000 };
        let pcm = (0..512).map(|i| sample(id, i)).collect();
        Some(Sound::new(48_000, vec![[0.0; 2]; 512]).with_original(Sound::new(rate, pcm)))
    };
    let mut reel = Reel::new(&[(1, Some(window(false))), (2, Some(window(true)))], &file)
        .unwrap()
        .0;
    reel.pairs = Arc::from([(1, 0)]);
    reel
}

fn ramp(distance: u16, last: u16) -> f32 {
    f32::from(distance.min(last)) / f32::from(last)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "round the weighted sum once to stereo PCM"
)]
fn expected(age: u16, before: u16, absent: u64) -> Frame {
    if age >= 224 {
        return [0.0; 2];
    }
    let new = if absent & 2 == 0 {
        sample(2, 410 - 93 - age)
    } else {
        [0.0; 2]
    };
    if age >= 129 {
        return new.map(|v| v * ramp(223 - age, 31));
    }
    let other = before + age;
    let old = if absent & 1 == 0 && other < 224 {
        sample(1, 11 + 93 + other).map(|v| v * ramp(223 - other, 86))
    } else {
        [0.0; 2]
    };
    match age {
        0 => old,
        128 => new,
        _ => {
            let g = f64::from(age) / 128.0;
            std::array::from_fn(|s| (f64::from(old[s]) * (1.0 - g) + f64::from(new[s]) * g) as f32)
        }
    }
}

#[test]
fn written_joins_keep_endpoints_fades_offsets_and_missing_sides() {
    for absent in 0..4 {
        for before in [0, 123, 224] {
            let wanted = (0..267)
                .map(|age| expected(age, before, absent))
                .collect::<Vec<_>>();
            for block in [1, 2, 13, 63, 64, 65, 127, 128, 129, 256, 267] {
                let mut reel = pair(absent);
                reel.hear(Payload::Crossfade {
                    pair: 0,
                    at: 0,
                    other: i64::from(before),
                });
                let mut heard = [[0.0; 2]; 267];
                for part in heard.chunks_mut(block) {
                    reel.play(part);
                }
                assert_eq!(
                    bits(&heard),
                    bits(&wanted),
                    "missing {absent}, other {before}, block {block}"
                );
            }
        }
    }
}

fn joined(age: u8, level: u8) -> Voice {
    Voice {
        curves: Default::default(),
        place: 1,
        previous: Some(Previous {
            place: 0,
            ahead: 123,
        }),
        next: i64::from(age),
        level,
    }
}

#[test]
fn a_seek_and_four_retiring_voices_keep_their_ages_and_sum_order() {
    let before = [(219_u8, 62_u8), (7, 22), (32, 26), (93, 64)];
    let mut wanted = [[0.0; 2]; 264];
    for (i, frame) in (0_u16..).zip(&mut wanted) {
        let active = expected(17 + i, 123, 0);
        if i >= 64 {
            *frame = active;
            continue;
        }
        let t = u8::try_from(i).unwrap();
        let level = f32::from((4 + t).min(64)) / 64.0;
        for side in 0..2 {
            frame[side] += active[side] * level;
        }
        for (age, level) in before {
            let old = u16::from(age) + i;
            if old < 224 && t < level {
                let retiring = expected(old, 123, 0);
                let gain = f32::from(level - t - 1) / 64.0;
                for side in 0..2 {
                    frame[side] += retiring[side] * gain;
                }
            }
        }
    }
    for block in [1, 3, 7, 37, 63, 64, 65, 256, 264] {
        let mut reel = pair(0);
        reel.now = Some(joined(17, 3));
        reel.before = before.map(|(age, level)| Some(joined(age, level)));
        let mut heard = [[0.0; 2]; 264];
        for part in heard.chunks_mut(block) {
            reel.play(part);
        }
        assert_eq!(bits(&heard), bits(&wanted), "block {block}");
        assert!(reel.before.iter().all(Option::is_none));
        assert_eq!(reel.now.unwrap().next, 281);
    }
}

#[test]
fn every_selection_keeps_its_own_start_even_when_only_a_few_are_primed() {
    // All keys share one physical file. Seek each way across both ends
    // of a short selection, and into the middle of a longer one.
    let pcm = Sound::new(96_000, (0..512).map(|i| sample(1, i)).collect());
    let view = Sound::new(48_000, vec![[0.0; 2]; 256]).with_original(pcm);
    let lengths = [1, 2, 63, 64, 65, 127, 256];
    for reverse in [false, true] {
        let keys: Vec<_> = (0_u16..41)
            .map(|i| {
                let mut range = window(false);
                range.reverse = reverse;
                range.first = i64::from(i);
                range.end = range.first + lengths[usize::from(i) % lengths.len()];
                range.fade_out = 0;
                (1, Some(range))
            })
            .collect();
        let mut reel = Reel::new(&keys, &|_| Some(view.clone())).unwrap().0;
        for (i, (_, range)) in (0_u16..).zip(keys) {
            let length = range.unwrap().end - i64::from(i);
            for start in [0_i64, 1, 61, 64, 83] {
                reel.hear(Payload::Sound {
                    sound: u64::from(i),
                    at: start,
                    begins: true,
                });
                let mut heard = [[0.0; 2]; 267];
                for block in heard.chunks_mut(37) {
                    reel.play(block);
                }
                for (age, frame) in (start..).zip(heard) {
                    let distance = i + u16::try_from(age).unwrap();
                    let expected = if age >= length {
                        [0.0; 2]
                    } else {
                        sample(
                            1,
                            if reverse {
                                410 - distance
                            } else {
                                11 + distance
                            },
                        )
                    };
                    assert_eq!(
                        frame.map(f32::to_bits),
                        expected.map(f32::to_bits),
                        "reverse {reverse}, window {i}, start {start}, age {age}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_loop_return_partway_into_one_reading_keeps_both_voices_and_their_gains() {
    let mut reel = pair(0);
    let at = |age: u16| (age < 224).then(|| sample(1, 104 + age).map(|v| v * ramp(223 - age, 86)));
    let mut previous = None;
    for start in [67_u16, 67, 0, 191, 191, 112, 112, 19, 19] {
        reel.hear(Payload::Sound {
            sound: 0,
            at: i64::from(start),
            begins: false,
        });
        let mut heard = [[0.0; 2]; 96];
        for block in heard.chunks_mut(13) {
            reel.play(block);
        }
        for (n, got) in (0_u16..).zip(heard) {
            let mut want = [0.0; 2];
            if n >= 64 {
                want = at(start + n).unwrap_or_default();
            } else {
                if let Some(current) = at(start + n) {
                    let gain = f32::from(n + 1) / 64.0;
                    for i in 0..2 {
                        want[i] += current[i] * gain;
                    }
                }
                if let Some(old) = previous.and_then(|age| at(age + 96 + n)) {
                    let gain = f32::from(63 - n) / 64.0;
                    for i in 0..2 {
                        want[i] += old[i] * gain;
                    }
                }
            }
            assert_eq!(
                got.map(f32::to_bits),
                want.map(f32::to_bits),
                "start {start}, frame {n}"
            );
        }
        previous = Some(start);
    }
}
