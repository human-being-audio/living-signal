//! Sounds that stay in their files. What is heard of them has to be the same as if all of
//! it were in memory, or silent.

use std::{
    io::{self, Cursor, Read, Seek, SeekFrom},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
};

use sound::{
    About, Frame, PAGE, Pages, Patience, Recording, Sound, SoundError, varispeed::Plan, write,
};

#[path = "long/room.rs"]
mod room;
#[cfg(not(target_family = "wasm"))]
#[path = "long/threads.rs"]
mod threads;

const RATE: u32 = 48_000;
const MB: usize = 1 << 20;

/// Each frame says which one it is.
fn numbered(count: usize) -> Vec<Frame> {
    let frame = |index: usize| {
        assert!(index < 1 << 24, "a float has room for it");
        #[expect(clippy::cast_precision_loss, reason = "it was checked")]
        let index = index as f32;
        [index, -index]
    };
    (0..count).map(frame).collect()
}

/// Hits with nearly nothing in between, and all the frequencies.
fn noise(count: usize) -> Vec<Frame> {
    let mut state = 7_u32;
    let mut side = |loud: f32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [.., low, high] = state.to_le_bytes();
        f32::from(u16::from_le_bytes([low, high])) / 65_536.0 * loud - loud / 2.0
    };
    let frame = |index: usize| {
        let since = index % 6_007;
        // Both ends are sudden, so that there is one backwards too.
        let loud = if since < 1_500 { 0.9 } else { 0.000_1 };
        [side(loud), side(loud / 2.0)]
    };
    (0..count).map(frame).collect()
}

fn opened(file: Vec<u8>, rate: u32, pages: &Pages) -> Result<Sound, SoundError> {
    let length = file.len() as u64;
    Sound::long(Box::new(Cursor::new(file)), length, rate, pages)
}

fn bits(frames: &[Frame]) -> Vec<[u32; 2]> {
    frames.iter().map(|frame| frame.map(f32::to_bits)).collect()
}

/// What is heard is the frame that belongs there, or nothing.
fn is_right(read: Frame, right: Frame) -> bool {
    read.map(f32::to_bits) == right.map(f32::to_bits) || read.map(f32::to_bits) == [0; 2]
}

fn some(sound: &Sound, from: usize, count: usize, who: Patience) -> Vec<Frame> {
    // Whatever was there before must not be heard.
    let mut out = vec![[9.0; 2]; count];
    sound.read(from, &mut out, who);
    out
}

/// So many bits for each side of each frame, as a file.
fn whole_numbers(rate: u32, channels: u16, bits: u16, frames: &[Frame]) -> Vec<u8> {
    let bytes = usize::from(bits / 8);
    let full = f64::from(1_u32 << (bits - 1));
    let samples = frames.iter().flat_map(|frame| {
        frame[..usize::from(channels)].iter().flat_map(move |side| {
            #[expect(clippy::cast_possible_truncation, reason = "it is within the range")]
            let sample = (f64::from(*side) * (full - 1.0)) as i32;
            sample.to_le_bytes().into_iter().take(bytes)
        })
    });
    let samples: Vec<u8> = samples.collect();
    let each = channels * bits / 8;
    let size = u32::try_from(samples.len()).expect("it is small");
    let mut file = b"RIFF".to_vec();
    file.extend((size + 36).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(channels.to_le_bytes());
    file.extend(rate.to_le_bytes());
    file.extend((rate * u32::from(each)).to_le_bytes());
    file.extend(each.to_le_bytes());
    file.extend(bits.to_le_bytes());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.extend(samples);
    file
}

/// Around the edges of pages and at the ends, and across several.
fn places(length: usize) -> Vec<Range<usize>> {
    let mut places = vec![
        0..0,
        0..1,
        0..length,
        length - 1..length,
        length - 200..length,
    ];
    for edge in (PAGE..length).step_by(PAGE) {
        places.push(edge - 1..edge);
        places.push(edge..edge + 1);
        places.push(edge - 77..(edge + 51).min(length));
    }
    places.push(PAGE / 2..(2 * PAGE + 5).min(length));
    places
}

#[test]
fn each_part_is_the_same_to_the_bit_as_in_the_whole() {
    let frames = noise(3 * PAGE + 1_234);
    let files = [
        (48_000, write(48_000, &frames)),
        (44_100, write(44_100, &frames)),
        (96_000, whole_numbers(96_000, 2, 24, &frames)),
        (22_050, whole_numbers(22_050, 1, 16, &frames[..PAGE + 9])),
    ];
    for (own, file) in files {
        let whole = Recording::read(&file).unwrap().at(RATE).unwrap();
        let whole = whole.whole().unwrap();
        let pages = Pages::new(MB);
        let sound = opened(file, RATE, &pages).unwrap();
        assert_eq!(sound.rate(), RATE);
        assert_eq!(sound.length(), whole.len(), "{own}");
        assert!(sound.whole().is_none());
        for place in places(whole.len()) {
            let read = some(&sound, place.start, place.len(), Patience::Endless);
            assert_eq!(bits(&read), bits(&whole[place.clone()]), "{own} {place:?}");
        }
        // After the end there is silence, whoever asks.
        for who in [Patience::None, Patience::Brief, Patience::Endless] {
            assert_eq!(some(&sound, whole.len(), 3, who), [[0.0; 2]; 3]);
            assert_eq!(some(&sound, usize::MAX, 3, who), [[0.0; 2]; 3]);
        }
        let end = some(&sound, whole.len() - 1, 3, Patience::Endless);
        assert_eq!(end, [whole[whole.len() - 1], [0.0; 2], [0.0; 2]]);
        assert_eq!(sound.missed(), 0);
    }
}

#[test]
fn the_overview_and_the_attacks_are_the_same_as_in_the_whole() {
    let frames = noise(5 * PAGE + 77);
    let whole = Sound::new(44_100, frames.clone());
    let pages = Pages::new(MB);
    let sound = opened(write(44_100, &frames), 44_100, &pages).unwrap();
    for reverse in [false, true] {
        let attacks = whole.attacks(reverse);
        assert!(attacks.len() > 4, "there is something to find");
        assert_eq!(sound.attacks(reverse), attacks);
    }
    assert!(sound.can_resample());
    let length = frames.len();
    for place in [0..length, 0..256, 1..700, 300..40_000, length - 300..length] {
        let peak = whole.peak(place.start, place.end);
        assert_eq!(sound.peak(place.start, place.end), peak, "{place:?}");
    }
    // A few frames are drawn as they are once they are there. Until then the overview does.
    let near = whole.peak(9_000, 9_010);
    let step = whole.peak(9_000 / 256 * 256, 9_010_usize.next_multiple_of(256));
    assert_ne!(near, step);
    assert!(!sound.has(9_000..9_010));
    assert_eq!(sound.peak(9_000, 9_010), step);
    assert!(pages.work(), "somebody has asked for it");
    assert!(sound.has(9_000..9_010));
    assert_eq!(sound.peak(9_000, 9_010), near);
    assert_eq!(sound.missed(), 0, "nobody has heard it");

    // At another rate they are at the same times.
    let converted = opened(write(44_100, &frames), RATE, &pages).unwrap();
    for reverse in [false, true] {
        let (own, other) = (whole.attacks(reverse), converted.attacks(reverse));
        assert_eq!(own.len(), other.len());
        for (&own, &other) in own.iter().zip(other) {
            let exact = own as u64 * 480;
            let found = other as u64 * 441;
            let off = if reverse {
                exact - found
            } else {
                found - exact
            };
            assert!(off < 441, "{own} is at {other}");
        }
    }
    let original = converted.original(44_100).expect("it is in the same file");
    assert_eq!(original.attacks(false), whole.attacks(false));
    assert!(converted.playback_only().original(44_100).is_none());

    // Something that is too loud can't be played at another speed, wherever it is.
    let mut loud = frames;
    loud[4 * PAGE + 3][1] = f32::MAX;
    let loud = opened(write(44_100, &loud), 44_100, &pages).unwrap();
    assert!(!loud.can_resample());
}

#[test]
fn what_is_not_there_is_silent_and_counted() {
    let frames = numbered(40 * PAGE);
    let pages = Pages::new(4 * MB);
    let sound = opened(write(RATE, &frames), RATE, &pages).unwrap();
    let from = 3 * PAGE - 10;
    assert_eq!(some(&sound, from, 30, Patience::None), [[0.0; 2]; 30]);
    assert_eq!(sound.missed(), 30);

    // That alone doesn't bring it. Whoever plays says where it goes on.
    assert!(!pages.work());
    sound.want(from, false);
    assert!(pages.work());
    assert!(!pages.work(), "there is nothing more to do");
    assert_eq!(some(&sound, from, 30, Patience::None), frames[from..][..30]);
    assert_eq!(sound.missed(), 30, "as before");

    // About a second and a half is there after that, and nothing before it.
    assert!(sound.has(from..from + 72_000));
    assert!(!sound.has(from - PAGE..from));
    assert!(!sound.has(from + 90_000..from + 90_001));

    // Backwards it is the other way round. A part that is there is heard.
    let from = 30 * PAGE + 5;
    sound.want(from, true);
    pages.work();
    assert!(sound.has(from - 72_000..from + 1));
    let edge = 31 * PAGE;
    let mut half = frames[edge - 4..edge].to_vec();
    half.extend([[0.0; 2]; 6]);
    assert_eq!(some(&sound, edge - 4, 10, Patience::None), half);
    assert_eq!(sound.missed(), 36);
}

#[test]
fn a_short_room_is_never_wrong() {
    // This one has two pages. Three sounds want more.
    let pages = Pages::new(2 * PAGE * size_of::<Frame>());
    assert_eq!(pages.room(), 2);
    let sounds: Vec<_> = (1..4)
        .map(|n| {
            let frames = numbered((n + 2) * PAGE + n);
            let sound = opened(write(RATE, &frames), RATE, &pages).unwrap();
            (sound, frames)
        })
        .collect();
    for _ in 0..3 {
        for (sound, frames) in &sounds {
            for from in (0..frames.len() - 100).step_by(1_021) {
                let read = some(sound, from, 100, Patience::Endless);
                assert_eq!(read, frames[from..from + 100]);
                sound.want(from, from % 2 == 0);
                pages.work();
                for (read, right) in some(sound, from, 100, Patience::None)
                    .into_iter()
                    .zip(&frames[from..])
                {
                    assert!(is_right(read, *right), "{read:?} at {right:?}");
                }
            }
        }
    }
}

/// A disk that somebody can stop.
struct Disk {
    file: Cursor<Vec<u8>>,
    is_broken: Arc<AtomicBool>,
    reads: Arc<AtomicUsize>,
}

impl Read for Disk {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.reads.fetch_add(1, Relaxed);
        if self.is_broken.load(Relaxed) {
            return Err(io::Error::from(io::ErrorKind::ConnectionReset));
        }
        // Never as much as somebody asked for, which is allowed.
        let some = into.len().div_ceil(3);
        self.file.read(&mut into[..some])
    }
}

impl Seek for Disk {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

#[test]
fn a_file_that_fails_is_silent_for_good_and_says_so() {
    let (is_broken, reads) = (Arc::default(), Arc::default());
    let frames = numbered(9 * PAGE);
    let file = write(RATE, &frames);
    let length = file.len() as u64;
    let disk = Disk {
        file: Cursor::new(file),
        is_broken: Arc::clone(&is_broken),
        reads: Arc::clone(&reads),
    };
    let pages = Pages::new(MB);
    let sound = Sound::long(Box::new(disk), length, RATE, &pages).unwrap();
    assert_eq!(some(&sound, 5, 9, Patience::Endless), frames[5..14]);
    assert_eq!(sound.trouble(), None);

    is_broken.store(true, Relaxed);
    assert_eq!(some(&sound, 2 * PAGE, 9, Patience::Endless), [[0.0; 2]; 9]);
    let why = SoundError::Unreadable(io::ErrorKind::ConnectionReset);
    assert_eq!(sound.trouble(), Some(why));
    // What was there already is heard. The disk isn't asked again, even if it is back.
    is_broken.store(false, Relaxed);
    let before = reads.load(Relaxed);
    for who in [Patience::None, Patience::Brief, Patience::Endless] {
        assert_eq!(some(&sound, 5, 9, who), frames[5..14]);
        assert_eq!(some(&sound, 3 * PAGE, 9, who), [[0.0; 2]; 9]);
    }
    sound.want(4 * PAGE, false);
    pages.work();
    assert_eq!(reads.load(Relaxed), before);

    // One that fails while it is looked through isn't a sound at all.
    is_broken.store(true, Relaxed);
    let disk = Disk {
        file: Cursor::new(write(RATE, &frames)),
        is_broken,
        reads,
    };
    let refused = Sound::long(Box::new(disk), length, RATE, &pages).unwrap_err();
    assert_eq!(refused, why);
}

#[test]
fn another_speed_is_the_same_as_from_the_whole() {
    let frames = noise(4 * PAGE + 501);
    let pages = Pages::new(MB);
    let cases = [
        (48_000, (5, 4)),
        (48_000, (1, 2)),
        (44_100, (174, 170)),
        (96_000, (2, 1)),
        // No filter: each frame is one of the file.
        (96_000, (1, 2)),
        // Many frames of the file for each that is heard.
        (384_000, (3, 2)),
    ];
    for (own, speed) in cases {
        let whole = Sound::new(own, frames.clone());
        let long = opened(write(own, &frames), RATE, &pages).unwrap();
        let long = long.original(own).expect("it is in the same file");
        let plan = Plan::new(own, RATE, speed).unwrap();
        for range in [0..frames.len(), 100..2 * PAGE + 3, PAGE - 1..PAGE + 1] {
            for reverse in [false, true] {
                let mut one = plan.prepare(&whole, range.clone(), reverse).unwrap();
                let mut other = plan.prepare(long, range.clone(), reverse).unwrap();
                let end = one.duration();
                assert_eq!(other.duration(), end);
                let count = usize::try_from(end).unwrap() + 20;
                let mut right = vec![[0.0; 2]; count];
                one.render(-10, &mut right, Patience::None);
                // In pieces of all sizes, as buffers are.
                let mut read = vec![[9.0; 2]; count];
                let (mut at, mut rest) = (-10, &mut read[..]);
                for size in [1, 63, 64, 65, 7, 512, 1_000].into_iter().cycle() {
                    let (part, more) = rest.split_at_mut(rest.len().min(size));
                    if part.is_empty() {
                        break;
                    }
                    other.render(at, part, Patience::Endless);
                    at += i64::try_from(part.len()).unwrap();
                    rest = more;
                }
                let about = format!("{own} {speed:?} {range:?} {reverse}");
                assert_eq!(bits(&read), bits(&right), "{about}");
                // It says where it reads, so that somebody can bring that in time.
                assert!(range.contains(&other.place(-5)));
                assert!(range.contains(&other.place(end + 5)));
                let near = |age: i64, end: usize| other.place(age).abs_diff(end) < 17;
                let (first, last) = (range.start, range.end - 1);
                let (first, last) = if reverse {
                    (last, first)
                } else {
                    (first, last)
                };
                assert!(near(0, first) && near(end - 1, last), "{about}");
            }
        }
    }
    assert!(pages.room() > 1);
}

/// Everything outside of what it says it needs is changed, and nobody hears that.
#[test]
fn another_speed_says_which_frames_it_needs() {
    let frames = noise(200_000);
    for (own, speed) in [
        (96_000, (1, 2)),
        (44_100, (3, 2)),
        (RATE, (2, 3)),
        (384_000, (3, 2)),
    ] {
        let plan = Plan::new(own, RATE, speed).unwrap();
        for (range, reverse) in [(0..200_000, false), (1_003..150_001, true)] {
            let of = |frames: Vec<Frame>| {
                let sound = Sound::new(own, frames);
                plan.prepare(&sound, range.clone(), reverse).unwrap()
            };
            let mut reading = of(frames.clone());
            let end = reading.duration();
            for (from, count) in [(-5, 20), (0, 1), (7_001, 8), (end - 8, 20), (end / 2, 64)] {
                let about = format!("{own} {speed:?} {range:?} {reverse} {from} {count}");
                let ages = from..from + i64::try_from(count).unwrap();
                let needs = reading.needs(ages);
                assert!(
                    range.start <= needs.start && needs.end <= range.end,
                    "{about}"
                );
                let mut others = vec![[0.75, -0.75]; frames.len()];
                others[needs.clone()].copy_from_slice(&frames[needs.clone()]);
                let [mut right, mut heard] = [(); 2].map(|()| vec![[9.0; 2]; count]);
                reading.render(from, &mut right, Patience::Endless);
                of(others).render(from, &mut heard, Patience::Endless);
                assert_eq!(bits(&heard), bits(&right), "{about}");
                // It doesn't ask for the whole file either. The filter is about as long as
                // 70 frames that are heard, on either side.
                let pace = (own * speed.0).div_ceil(RATE * speed.1) as usize;
                assert!(needs.len() < (count + 140) * pace, "{about}: {needs:?}");
            }
            assert!(reading.needs(end..end + 10).is_empty());
            assert!(reading.needs(-10..0).is_empty());
        }
    }
}

#[test]
fn a_damaged_file_is_refused_or_read_as_before() {
    let frames = noise(300);
    let good = whole_numbers(44_100, 2, 16, &frames);
    let pages = Pages::new(MB);
    let compare = |file: Vec<u8>, about: &str| {
        let whole = Recording::read(&file);
        let said = About::of(&mut Cursor::new(&file), file.len() as u64);
        match (whole, opened(file, 44_100, &pages)) {
            (Ok(whole), Ok(sound)) if whole.rate == 44_100 => {
                let read = some(&sound, 0, sound.length(), Patience::Endless);
                assert_eq!(bits(&read), bits(&whole.frames), "{about}");
                let channels = whole.channels;
                let (rate, frames) = (whole.rate, whole.frames.len() as u64);
                let about = About {
                    rate,
                    channels,
                    frames,
                };
                assert_eq!(said, Ok(about));
            }
            // It says that it has another rate, which may not be one.
            (Ok(whole), _) => assert_ne!(whole.rate, 44_100, "{about}"),
            (Err(why), Err(other)) => assert_eq!(why, other, "{about}"),
            (whole, _) => panic!("{about}: {:?} is not the same", whole.map(|_| ())),
        }
    };
    for cut in 0..good.len() {
        compare(good[..cut].to_vec(), &format!("{cut} bytes"));
    }
    for place in 0..64 {
        for value in [0, 1, 2, 3, 127, 128, 254, 255] {
            let mut file = good.clone();
            file[place] = value;
            compare(file, &format!("{value} at {place}"));
        }
    }
}

#[test]
fn a_file_that_says_too_much_costs_nothing() {
    // It says that it has four gigabytes, and has none of them.
    let mut file = whole_numbers(RATE, 2, 16, &noise(4));
    file[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    let about = About::of(&mut Cursor::new(&file), file.len() as u64).unwrap();
    assert_eq!(about.frames, 4);
    // Parts without anything in them could take for ever.
    let mut empty = b"RIFF\0\0\0\0WAVE".to_vec();
    empty.resize(16 * MB, 0);
    let about = About::of(&mut Cursor::new(&empty), empty.len() as u64);
    assert_eq!(about, Err(SoundError::Broken));
}

#[test]
fn about_twenty_seconds_are_kept_as_a_whole() {
    let about = |rate, frames| About {
        rate,
        channels: 2,
        frames,
    };
    assert!(about(48_000, 1 << 20).is_short(48_000));
    assert!(!about(48_000, (1 << 20) + 1).is_short(48_000));
    // It counts at the rate of the song as well as at its own.
    assert!(about(96_000, 1 << 20).is_short(48_000));
    assert!(!about(96_000, (1 << 20) + 1).is_short(48_000));
    assert!(about(24_000, 1 << 19).is_short(48_000));
    assert!(!about(24_000, (1 << 19) + 1).is_short(48_000));
    assert!(!about(48_000, u64::MAX).is_short(48_000));
}

#[test]
fn frames_that_the_original_misses_are_told_too() {
    let pages = Pages::new(16 * MB);
    let sound = opened(write(44_100, &noise(30_000)), RATE, &pages).unwrap();
    let original = sound.original(44_100).unwrap();
    some(original, 100, 30, Patience::None);
    assert_eq!(sound.missed(), 30);
    some(&sound, 100, 7, Patience::None);
    assert_eq!(sound.missed(), 37);
    // Without its original there is nobody to hear that.
    assert_eq!(sound.playback_only().missed(), 7);
}

#[test]
fn others_can_still_open_files_when_there_are_many_long_sounds() {
    let pages = Pages::new(MB);
    let file = write(44_100, &noise(300));
    let another = || opened(file.clone(), RATE, &pages);
    let mut sounds: Vec<_> = (0..Pages::FILES).map(|_| another().unwrap()).collect();
    assert_eq!(another().unwrap_err(), SoundError::TooMany);
    assert_eq!(another().unwrap_err(), SoundError::TooMany);
    // The original of one is in the same file, and keeps that open.
    let original = sounds.pop().unwrap().original(44_100).unwrap().clone();
    assert_eq!(another().unwrap_err(), SoundError::TooMany);
    drop(original);
    sounds.push(another().unwrap());
    assert_eq!(another().unwrap_err(), SoundError::TooMany);
}

#[test]
fn a_sampler_owns_its_whole_attack_or_refuses_the_strike() {
    use sound::varispeed::{Keyboard, Refused};

    let frames = numbered(9 * PAGE);
    let file = write(RATE, &frames);
    let size = file.len() as u64;
    let (is_broken, reads) = (Arc::default(), Arc::default());
    let disk = Disk {
        file: Cursor::new(file),
        is_broken: Arc::clone(&is_broken),
        reads: Arc::clone(&reads),
    };
    let pages = Pages::new(MB);
    let sound = Sound::long(Box::new(disk), size, RATE, &pages).unwrap();
    let start = 4 * PAGE - 1;
    let width = 257;
    let keys = Keyboard::prepare(&sound, start..start + width, true).unwrap();
    is_broken.store(true, Relaxed);
    let before = reads.load(Relaxed);
    let note = keys.strike(RATE, (1, 1), 0.).unwrap();
    for i in 0..width {
        let frame = keys.frame(note, i as u64).unwrap();
        assert_eq!(frame, frames[start + width - 1 - i]);
    }
    assert_eq!(reads.load(Relaxed), before);
    // The first page is resident but a later one is missing.
    let result = Keyboard::prepare(&sound, start..6 * PAGE, false);
    assert_eq!(result.unwrap_err(), Refused::Pcm);
    assert!(reads.load(Relaxed) > before);
    assert_eq!(keys.frame(note, 0), Some(frames[start + width - 1]));
}
