//! Files that are read, and what becomes of the sound in them.

use sound::{Frame, Recording, Sound, SoundError, hash, write};

/// A WAV file put together by hand.
fn wav(tag: u16, bits: u16, channels: u16, rate: u32, data: &[u8]) -> Vec<u8> {
    let each = bits / 8 * channels;
    let length = |bytes: usize| u32::try_from(bytes).expect("it is short").to_le_bytes();
    let mut file = b"RIFF\0\0\0\0WAVE".to_vec();
    // Something that nobody has to know, and that has an odd length.
    file.extend(b"odd ");
    file.extend(length(3));
    file.extend(b"abc\0fmt ");
    file.extend(length(16));
    file.extend([tag, channels].map(u16::to_le_bytes).concat());
    file.extend(
        [rate, rate * u32::from(each)]
            .map(u32::to_le_bytes)
            .concat(),
    );
    file.extend([each, bits].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(length(data.len()));
    file.extend(data);
    file
}

fn frames(file: &[u8]) -> Vec<Frame> {
    Recording::read(file).expect("it can be read").frames
}

#[test]
fn every_way_to_write_a_sample_reads_as_the_same() {
    let half = 0.5_f32;
    assert_eq!(
        frames(&wav(1, 8, 1, 8_000, &[192, 64])),
        [[half; 2], [-half; 2]]
    );
    let short = [0x4000_i16, -0x4000].map(i16::to_le_bytes).concat();
    assert_eq!(frames(&wav(1, 16, 2, 44_100, &short)), [[half, -half]]);
    assert_eq!(
        frames(&wav(1, 24, 2, 44_100, &[0, 0, 0x40, 0, 0, 0xC0])),
        [[half, -half]]
    );
    let long = [1_i32 << 30, -(1 << 30)].map(i32::to_le_bytes).concat();
    assert_eq!(frames(&wav(1, 32, 2, 44_100, &long)), [[half, -half]]);
    let float = [half, f32::NAN].map(f32::to_le_bytes).concat();
    assert_eq!(frames(&wav(3, 32, 2, 44_100, &float)), [[half, 0.0]]);
    let double = [0.5_f64, -0.5].map(f64::to_le_bytes).concat();
    assert_eq!(frames(&wav(3, 64, 2, 44_100, &double)), [[half, -half]]);
    // The smallest step of 24 bits is still there.
    assert_eq!(
        frames(&wav(1, 24, 1, 48_000, &[1, 0, 0])),
        [[1.0 / 8_388_608.0; 2]]
    );
}

#[test]
fn what_we_write_reads_back_to_the_bit() {
    let sound: Vec<Frame> = vec![[0.1, -0.2], [1.5, f32::MIN_POSITIVE], [-0.0, 0.3]];
    let read = Recording::read(&write(96_000, &sound)).unwrap();
    assert_eq!((read.rate, read.channels), (96_000, 2));
    assert_eq!(read.frames, sound);
}

#[test]
fn a_file_that_is_not_for_us_says_why() {
    let refused = |file: &[u8]| Recording::read(file).unwrap_err();
    assert_eq!(refused(b"a shopping list"), SoundError::NotASound);
    assert_eq!(
        refused(&wav(1, 16, 6, 48_000, &[0; 24])),
        SoundError::Channels(6)
    );
    assert_eq!(
        refused(&wav(85, 16, 2, 48_000, &[0; 8])),
        SoundError::Packed
    );
    assert_eq!(refused(&wav(1, 16, 2, 0, &[0; 8])), SoundError::Broken);
    assert_eq!(refused(&wav(1, 16, 2, 48_000, &[])), SoundError::Empty);
    let long = vec![0; 2 * 8_000 * 60 * 21];
    assert_eq!(refused(&wav(1, 16, 1, 8_000, &long)), SoundError::TooLong);
    let whole = wav(1, 16, 2, 48_000, &[1; 400]);
    // One that was cut off has what there is of it.
    assert_eq!(frames(&whole[..whole.len() - 100]).len(), 75);
}

#[test]
fn no_file_makes_it_crash() {
    let whole = wav(1, 24, 2, 48_000, &[7; 60]);
    for cut in 0..whole.len() {
        drop(Recording::read(&whole[..cut]));
        for value in [0, 1, 0x7F, 0xFF] {
            let mut damaged = whole.clone();
            damaged[cut] = value;
            drop(Recording::read(&damaged));
        }
    }
}

#[test]
fn a_file_is_known_by_what_is_in_it() {
    // From the standard, FIPS 180-4.
    let known = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(hash(b"abc"), known);
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "it is as exact as sound can be"
)]
fn tone(rate: u32, pitch: f64, count: usize) -> Vec<Frame> {
    let wave = |at: usize| libm::sin(std::f64::consts::TAU * pitch * at as f64 / f64::from(rate));
    let frame = |at| [(wave(at) * 0.5) as f32, (wave(at) * -0.25) as f32];
    (0..count).map(frame).collect()
}

fn convert(frames: Vec<Frame>, from: u32, to: u32) -> Vec<Frame> {
    let recording = Recording {
        rate: from,
        channels: 2,
        frames,
    };
    recording
        .at(to)
        .expect("they are in use")
        .whole()
        .expect("it is in memory")
        .to_vec()
}

/// How far two sounds are apart at most, away from where they begin and end.
fn apart(one: &[Frame], other: &[Frame]) -> f32 {
    let inside = 400..one.len().min(other.len()) - 400;
    let both = one[inside.clone()]
        .iter()
        .flatten()
        .zip(other[inside].iter().flatten());
    both.map(|(one, other)| (one - other).abs())
        .fold(0.0, f32::max)
}

/// A tone is the same tone at any rate, up to where nobody can hear it.
#[test]
fn a_tone_keeps_its_pitch_its_place_and_its_loudness() {
    for (from, to) in [
        (44_100, 48_000),
        (48_000, 44_100),
        (96_000, 48_000),
        (22_050, 48_000),
        (48_000, 192_000),
    ] {
        let highest = f64::from(from.min(to)) * 0.45;
        for pitch in [40.0, 1_000.0, 9_000.0, highest] {
            let count = from as usize / 4;
            let converted = convert(tone(from, pitch, count), from, to);
            assert_eq!(
                converted.len(),
                (count * to as usize).div_ceil(from as usize)
            );
            let off = apart(&converted, &tone(to, pitch, converted.len()));
            assert!(off < 2e-6, "{pitch} Hz from {from} to {to} is off by {off}");
        }
    }
}

/// What a rate has no room for is taken away, instead of coming out as something else.
#[test]
fn nothing_folds_back() {
    for (pitch, from, to) in [
        (24_200.0, 96_000, 48_000),
        (30_000.0, 96_000, 48_000),
        (23_000.0, 48_000, 44_100),
    ] {
        let converted = convert(tone(from, pitch, from as usize / 4), from, to);
        let silence = vec![[0.0; 2]; converted.len()];
        let left = apart(&converted, &silence);
        assert!(left < 1e-6, "{pitch} Hz left {left}");
    }
}

#[test]
fn neither_end_of_a_conversion_can_have_a_zero_rate() {
    for (from, to) in [(48_000, 0), (0, 48_000), (0, 0)] {
        let recording = Recording {
            rate: from,
            channels: 1,
            frames: vec![[0.0; 2]],
        };
        assert_eq!(recording.at(to).unwrap_err(), SoundError::Rate(from, to));
    }
}

#[test]
fn a_sound_at_its_own_rate_is_left_alone() {
    let sound = tone(48_000, 997.0, 5_000);
    assert_eq!(convert(sound.clone(), 48_000, 48_000), sound);
    // What stands still stays where it is at any rate.
    let still = convert(vec![[0.25, -0.5]; 4_000], 44_100, 48_000);
    assert!(apart(&still, &vec![[0.25, -0.5]; still.len()]) < 1e-7);
    let odd = Recording {
        rate: 44_101,
        channels: 1,
        frames: vec![[0.0; 2]; 10],
    };
    assert_eq!(
        odd.at(48_000).unwrap_err(),
        SoundError::Rate(44_101, 48_000)
    );
}

/// It is the same on every computer, and stays so. This was worked out on Apple silicon.
#[test]
fn it_sounds_the_same_everywhere_and_for_ever() {
    let converted = convert(tone(44_100, 1_234.5, 3_000), 44_100, 48_000);
    let known = "4e6b3deb66f41a15c697c2aca3321b35fa37a5fb721c79cb872b90c715237c39";
    assert_eq!(hash(&write(48_000, &converted)), known);
}

#[test]
fn the_overview_has_the_highest_and_the_lowest() {
    let mut frames = vec![[0.0; 2]; 1_000];
    frames[300] = [0.5, -0.75];
    frames[900] = [0.0, 0.25];
    let sound = Sound::new(48_000, frames);
    assert_eq!(sound.peak(0, 200), [0.0, 0.0]);
    assert_eq!(sound.peak(256, 512), [-0.75, 0.5]);
    // Close up every frame counts.
    assert_eq!(sound.peak(300, 301), [-0.75, 0.5]);
    assert_eq!(sound.peak(301, 400), [0.0, 0.0]);
    assert_eq!(sound.peak(0, 1_000), [-0.75, 0.5]);
    assert_eq!(sound.peak(700, 9_000), [0.0, 0.25]);
    assert_eq!(sound.peak(5_000, 9_000), [0.0, 0.0]);
}

/// It would be a thousand times as large as its file.
#[test]
fn a_sound_with_next_to_no_rate_is_refused() {
    for (rate, is_good) in [(48, false), (3_999, false), (8_000, true)] {
        let file = write(rate, &[[0.5; 2]; 100]);
        let sound = Recording::read(&file).and_then(|recording| recording.at(48_000));
        assert_eq!(sound.is_ok(), is_good, "{rate}");
    }
}

/// A file can come from anyone. Whatever is in it, it is a sound or it is refused, and it
/// never takes more room than the file itself would.
#[test]
fn a_damaged_file_is_refused_or_read_and_nothing_else() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = |sides: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state >> 33).expect("31 bits") % sides
    };
    let frames: Vec<_> = (0..50_u8).map(|at| [f32::from(at) / 64.0, 0.5]).collect();
    let good = write(48_000, &frames);
    let (mut read, mut refused) = (0, 0);
    for _ in 0..40_000 {
        let mut file = good.clone();
        for _ in 0..=below(3) {
            // Most of what can go wrong is in front.
            let room = if below(3) > 0 { 64 } else { file.len() };
            let at = below(room);
            let odd = [0, 1, 2, 16, 127, 128, 254, 255];
            match below(4) {
                0 => file.truncate(at),
                1 => file.insert(at.min(file.len()), odd[below(8)]),
                2 => drop((at < file.len()).then(|| file.remove(at))),
                _ => {
                    for byte in file.iter_mut().skip(at).take(1 + below(4)) {
                        *byte = odd[below(8)];
                    }
                }
            }
            if file.is_empty() {
                break;
            }
        }
        match Recording::read(&file) {
            Ok(recording) => {
                read += 1;
                assert!(recording.frames.len() <= file.len());
                assert!(
                    recording
                        .frames
                        .iter()
                        .flatten()
                        .all(|side| side.is_finite())
                );
            }
            Err(_) => refused += 1,
        }
    }
    assert!(read > 5_000 && refused > 5_000, "{read} and {refused}");
}
