//! A recording knows where nothing arrived, and so does every clip that plays it. What is
//! expected is worked out here for one frame after the other.

use std::path::Path;

use model::{ClipGain, OriginalFrames, SoundWindow, Speed};
use project::{Gap, Opened, Project, Sound};
use serde_json::{Value, json};

/// A second and a quarter at 48 kHz, with three gaps. The last has one frame.
fn sound(rate: u32) -> Sound {
    let mut sound = Sound::new(Path::new("Vocal.wav"), "0f".repeat(32), (rate, 60_000, 2));
    let gaps = [(4_800, 480), (5_280, 96), (50_001, 1)];
    sound.lost = gaps.map(|(from, n)| Gap::new(from, Some(n))).into();
    sound
}

fn song(sound: Sound) -> Project {
    Project {
        sounds: vec![sound].into(),
        ..Project::default()
    }
}

/// Every frame on which it is heard that something is missing.
fn silent(sound: &Sound, window: Option<SoundWindow>, rate: u32) -> Vec<i64> {
    let (mut all, mut heard) = (vec![], 0);
    for (ages, gap) in sound.gaps(window, rate, 0..i64::MAX) {
        assert!(ages.start >= heard && ages.end > ages.start, "{ages:?}");
        assert!(sound.lost.contains(gap));
        heard = ages.end;
        all.extend(ages);
    }
    all
}

fn is_lost(sound: &Sound, frame: u64) -> bool {
    let is_in = |gap: &Gap| (gap.from..gap.from + gap.frames.expect("a length")).contains(&frame);
    sound.lost.iter().any(is_in)
}

fn window(first: i64, end: i64, reverse: bool) -> SoundWindow {
    SoundWindow {
        gain: ClipGain::UNITY,
        map_rate: None,
        original: None,
        first,
        end,
        reverse,
        fade_in: 0,
        fade_out: 0,
    }
}

/// The converter has made frame n out of what is around n / rate seconds. The place before
/// that decides.
#[test]
fn a_gap_is_heard_on_the_same_samples_at_every_rate_and_in_every_window() {
    for (file, rate) in [
        (48_000, 48_000),
        (48_000, 44_100),
        (44_100, 48_000),
        (96_000, 44_100),
        (44_100, 192_000),
    ] {
        let sound = sound(file);
        let place = |frame: i64| u64::try_from(frame).unwrap() * u64::from(file) / u64::from(rate);
        let end = 60_000 * i64::from(rate) / i64::from(file);
        let whole: Vec<_> = (0..end).filter(|&at| is_lost(&sound, place(at))).collect();
        assert_eq!(silent(&sound, None, rate), whole, "{file} at {rate}");
        let scaled = |frame: i64| frame * i64::from(rate) / i64::from(file);
        for (first, end) in [
            (0, end),
            (scaled(5_000), scaled(5_300)),
            (7, scaled(50_002)),
        ] {
            for reverse in [false, true] {
                let window = window(first, end, reverse);
                let is_silent = |age: &i64| is_lost(&sound, place(window.frame_at(*age).unwrap()));
                let expected: Vec<_> = (0..end - first).filter(is_silent).collect();
                assert_eq!(silent(&sound, Some(window), rate), expected, "{window:?}");
            }
        }
    }
}

/// One frame can be too short to be heard then.
#[test]
fn a_gap_follows_the_speed() {
    let speeds = [(1, 2), (3, 2), (2, 1), (73, 100)];
    for (speed, rate) in speeds.into_iter().zip([48_000, 44_100, 48_000, 96_000]) {
        let sound = sound(48_000);
        let original = OriginalFrames {
            first: 4_900,
            end: 59_000,
            rate: 48_000,
            output: rate,
            speed: Speed::new(speed.0, speed.1).unwrap(),
        };
        let duration = original.duration().unwrap();
        for (first, reverse) in [(0, false), (0, true), (31, false), (31, true)] {
            let window = SoundWindow {
                map_rate: None,
                original: Some(original),
                ..window(first, duration, reverse)
            };
            let is_silent =
                |age: &i64| is_lost(&sound, original.whole_at(first + age, reverse).unwrap());
            let expected: Vec<_> = (0..duration - first).filter(is_silent).collect();
            assert!(expected.len() > 100);
            assert_eq!(silent(&sound, Some(window), rate), expected, "{window:?}");
        }
    }
}

#[test]
fn a_gap_that_is_too_short_does_not_hide_the_next() {
    let mut sound = sound(48_000);
    // At 8 kHz every sixth place is heard. 13 is none of them, and 18 is.
    sound.lost = vec![Gap::new(13, Some(1)), Gap::new(18, Some(1))];
    assert_eq!(silent(&sound, None, 8_000), [3]);
    assert_eq!(
        silent(&sound, Some(window(0, 10_000, true)), 8_000),
        [9_996]
    );
}

#[test]
fn a_song_says_where_nothing_arrived() {
    let mut sound = sound(48_000);
    sound.lost.push(Gap::new(59_000, None));
    let song = song(sound);
    let written: Value = serde_json::from_str(&song.to_text()).unwrap();
    assert_eq!(
        written["sounds"][0]["lost"],
        json!([
            { "from": 4_800, "frames": 480 },
            { "from": 5_280, "frames": 96 },
            { "from": 50_001, "frames": 1 },
            { "from": 59_000 },
        ])
    );
    let Opened { project, mended } = Project::read(&song.to_text()).unwrap();
    assert_eq!((project.sounds, mended), (song.sounds, vec![]));
    let whole = Sound::new(Path::new("Kick.wav"), "1f".repeat(32), (48_000, 10, 1));
    let written: Value = serde_json::from_str(&self::song(whole).to_text()).unwrap();
    assert_eq!(written["sounds"][0].get("lost"), None);
}

/// Nobody knows how much is missing there, so it could be all of the rest.
#[test]
fn a_last_gap_without_a_length_goes_to_the_end() {
    let mut sound = sound(48_000);
    sound.lost = vec![Gap::new(100, Some(5)), Gap::new(59_990, None)];
    let last = Gap::new(59_990, None);
    let all: Vec<_> = sound.gaps(None, 48_000, 105..60_000).collect();
    assert_eq!(all, [(59_990..60_000, &last)]);
    let backwards = Some(window(0, 60_000, true));
    let all: Vec<_> = sound.gaps(backwards, 48_000, 0..59_000).collect();
    assert_eq!(all, [(0..10, &last)]);
}

/// Whoever draws a part of a long sound asks only about that.
#[test]
fn a_part_has_the_gaps_that_reach_into_it() {
    let mut sound = sound(48_000);
    sound.lost = [100, 200, 300, 400]
        .map(|from| Gap::new(from, Some(50)))
        .into();
    let part = |window, heard| {
        let all = sound.gaps(window, 48_000, heard);
        all.map(|(ages, _)| (ages.start, ages.end))
            .collect::<Vec<_>>()
    };
    assert_eq!(part(None, 249..301), [(200, 250), (300, 350)]);
    assert_eq!(part(None, 250..300), []);
    // The window goes from 220 to 420, so 30 frames of one gap and 20 of another are in it.
    let some = |reverse| Some(window(220, 420, reverse));
    let all = [(0, 30), (80, 130), (180, 200)];
    assert_eq!(part(some(false), 0..i64::MAX), all);
    assert_eq!(part(some(false), 30..81), all[1..2]);
    let turned = [(0, 20), (70, 120), (170, 200)];
    assert_eq!(part(some(true), i64::MIN..1_000), turned);
    assert_eq!(part(some(true), 20..171), turned[1..]);
}

/// The other places in the same recording are still true then.
#[test]
fn a_place_that_cannot_be_read_costs_only_itself() {
    let mut sound = sound(48_000);
    sound.name = "Vocal".into();
    let good = [Gap::new(10, Some(5)), Gap::new(100, Some(50))];
    sound.lost = good.to_vec();
    let mut song: Value = serde_json::from_str(&song(sound).to_text()).unwrap();
    let places = song["sounds"][0]["lost"].as_array_mut().unwrap();
    places.insert(1, json!({ "from": -1, "frames": 3 }));
    places.push("nowhere".into());
    let read = Project::read(&song.to_string()).unwrap();
    assert_eq!(*read.project.sounds[0].lost, good);
    let said = "a place where nothing arrived on Vocal that can't be read (2 times)";
    assert_eq!(read.mended, [said]);
}

#[test]
fn a_gap_that_cannot_be_there_is_left_out_and_said() {
    let good = [
        Gap::new(10, Some(5)),
        Gap::new(15, Some(1)),
        Gap::new(100, Some(59_900)),
    ];
    for bad in [
        Gap::new(20, Some(0)),
        Gap::new(14, Some(3)),
        Gap::new(99, Some(59_902)),
        Gap::new(99, Some(u64::MAX)),
        Gap::new(60_000, None),
        Gap::new(u64::MAX, Some(1)),
    ] {
        let mut damaged = sound(48_000);
        damaged.lost = good.to_vec();
        damaged.lost.insert(2, bad.clone());
        let opened = Project::read(&song(damaged).to_text()).unwrap();
        assert_eq!(opened.project.sounds[0].lost, good, "{bad:?}");
        assert_eq!(opened.mended, ["a place in Vocal where nothing arrived"]);
    }
}

/// A song that somebody has damaged can say so.
#[test]
fn a_window_that_ends_before_it_begins_hears_no_gap() {
    let sound = sound(48_000);
    let turned = OriginalFrames {
        first: 9_000,
        end: 100,
        rate: 48_000,
        output: 48_000,
        speed: Speed::new(3, 2).unwrap(),
    };
    for reverse in [false, true] {
        let window = window(9_000, 100, reverse);
        assert_eq!(silent(&sound, Some(window), 48_000), [] as [i64; 0]);
        let original = SoundWindow {
            map_rate: None,
            original: Some(turned),
            ..self::window(0, 5_000, reverse)
        };
        assert_eq!(silent(&sound, Some(original), 48_000), [] as [i64; 0]);
    }
}
