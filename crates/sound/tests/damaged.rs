//! Files from recorders that never finished, and those that say in the longer way what is in
//! them.

use sound::{Recording, SoundError};

/// The end of the name of every kind of sample that has a short number too. It is the same
/// for all of them.
const REST: [u8; 14] = [0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71];

fn long(value: usize) -> [u8; 4] {
    u32::try_from(value).expect("it is short").to_le_bytes()
}

/// A file with the lengths that somebody claims, the first of which is that of all of it.
fn claimed(format: &[u8], data: &[u8], whole: usize, length: usize) -> Vec<u8> {
    let mut file = b"RIFF".to_vec();
    file.extend(long(whole));
    file.extend(b"WAVEfmt ");
    file.extend(long(format.len()));
    file.extend(format);
    file.extend(b"data");
    file.extend(long(length));
    file.extend(data);
    file
}

fn right(format: &[u8], data: &[u8]) -> Vec<u8> {
    claimed(format, data, 28 + format.len() + data.len(), data.len())
}

/// 16 bits on one channel, or 32 if it is `float`, said in the short way.
fn short(tag: u16, bits: u16) -> Vec<u8> {
    let each = bits / 8;
    let mut format = [tag, 1].map(u16::to_le_bytes).concat();
    let rates = [48_000, 48_000 * u32::from(each)];
    format.extend(rates.map(u32::to_le_bytes).concat());
    format.extend([each, bits].map(u16::to_le_bytes).concat());
    format
}

/// The same said in the longer way.
fn longer(tag: u16, bits: u16, rest: &[u8; 14]) -> Vec<u8> {
    let mut format = short(0xFFFE, bits);
    format.extend([22, bits].map(u16::to_le_bytes).concat());
    format.extend(4_u32.to_le_bytes());
    format.extend(tag.to_le_bytes());
    format.extend(rest);
    format
}

fn left(file: &[u8]) -> Result<Vec<f32>, SoundError> {
    let frames = Recording::read(file)?.frames;
    Ok(frames.into_iter().map(|[left, _]| left).collect())
}

#[test]
fn the_longer_way_to_say_it_means_the_same() {
    let whole = [0x4000_i16, -0x2000].map(i16::to_le_bytes).concat();
    assert_eq!(
        left(&right(&longer(1, 16, &REST), &whole)),
        Ok(vec![0.5, -0.25])
    );
    let float = [0.5_f32, -0.25].map(f32::to_le_bytes).concat();
    assert_eq!(
        left(&right(&longer(3, 32, &REST), &float)),
        Ok(vec![0.5, -0.25])
    );
}

#[test]
fn another_kind_with_the_same_number_is_not_taken_for_ours() {
    // Sound for four speakers around a point has a name that begins with 1 too.
    let around = [
        0, 0, 0x21, 0x07, 0xD3, 0x11, 0x86, 0x44, 0xC8, 0xC1, 0xCA, 0, 0, 0,
    ];
    let file = right(&longer(1, 16, &around), &[0; 8]);
    assert_eq!(left(&file), Err(SoundError::Packed));
    for at in 0..REST.len() {
        let mut other = REST;
        other[at] ^= 1;
        let file = right(&longer(1, 16, &other), &[0; 8]);
        assert_eq!(left(&file), Err(SoundError::Packed), "byte {at}");
    }
}

#[test]
fn a_name_that_was_cut_off_is_damage() {
    let format = longer(1, 16, &REST);
    for length in 16..format.len() {
        let file = right(&format[..length], &[0; 8]);
        assert_eq!(left(&file), Err(SoundError::Broken), "{length} bytes");
    }
}

#[test]
fn a_recorder_that_never_finished_leaves_what_it_wrote() {
    let data = [0x4000_i16, -0x2000, 0x1000].map(i16::to_le_bytes).concat();
    let heard = Ok(vec![0.5, -0.25, 0.125]);
    let format = short(1, 16);
    let most = 0xFFFF_FFFF;
    for (whole, length) in [(0, 0), (36, 0), (0, most), (most, most), (0, 4_000)] {
        let file = claimed(&format, &data, whole, length);
        assert_eq!(left(&file), heard, "said {whole} and {length}");
    }
}

#[test]
fn a_partial_frame_does_not_take_in_the_padding_or_the_next_chunk() {
    // One 16-bit frame, one more byte and an even-byte pad. A LIST follows.
    let mut file = claimed(&short(1, 16), &[0, 0x40, 0xFF, 0], 52, 3);
    file.extend(b"LIST");
    file.extend(long(4));
    file.extend(b"INFO");
    assert_eq!(left(&file), Ok(vec![0.5]));
}

#[test]
fn a_file_that_says_rightly_that_it_is_empty_is_empty() {
    // What comes after it isn't sound.
    let mut file = claimed(&short(1, 16), &[], 48, 0);
    file.extend(b"LIST");
    file.extend(long(4));
    file.extend(b"INFO");
    assert_eq!(left(&file), Err(SoundError::Empty));
}
