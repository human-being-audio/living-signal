//! A sound is described once, whoever reads it. Both sides of a crossfade mean the same
//! by the same words, and so they do in a file.

#[path = "readings/places.rs"]
mod places;

use std::path::Path;

use model::{ClipGain, Speed};
use project::{Clip, Crossfade, Cut, Exact, Project, Reading, Sound};
use serde_json::{Value, json};
use timing::Quarters;

const RATES: [u32; 5] = [8_000, 24_000, 44_100, 48_000, 96_000];

fn song(file: (u32, u64)) -> Project {
    let sound = Sound::new(Path::new("Break.wav"), "ab".repeat(32), (file.0, file.1, 2));
    Project {
        clips: vec![Clip {
            length: Quarters::whole(8),
            sounds: vec![Cut {
                reading: Reading::new(sound.id, 0),
                ..Cut::default()
            }],
            ..Clip::default()
        }]
        .into(),
        sounds: vec![sound].into(),
        ..Project::default()
    }
}

fn part(n: u32, d: u32) -> Exact {
    Exact::new(n.into(), d.into()).expect("a fraction")
}

/// A cut that only comes in over what fades out.
fn joined(song: &Project, outgoing: Reading) -> Cut {
    Cut {
        reading: Reading {
            to: Some(Exact::whole(370)),
            fade_in: part(1, 480),
            ..Reading::new(song.sounds[0].id, 3)
        },
        crossfade: Some(Box::new(Crossfade {
            reading: outgoing,
            before: Quarters::whole(1),
            unknown: serde_json::Map::new(),
        })),
        ..Cut::default()
    }
}

/// Every kind of reading that there is.
fn readings(song: &Project) -> Vec<Reading> {
    let plain = Reading::new(song.sounds[0].id, 3);
    let gain = ClipGain::from_tenths(-60).expect("not too loud");
    let mut all = vec![
        Reading {
            gain,
            ..plain.clone()
        },
        plain.clone(),
    ];
    for (n, d) in [(1, 1), (1, 2), (3, 2), (8_751, 10_000)] {
        for advance in [Exact::ZERO, part(17, 48_000), part(17, 96_000)] {
            for backwards in [false, true] {
                for to in [None, Some(part(59_187, 80))] {
                    all.push(Reading {
                        gain,
                        from: part(627, 160),
                        to,
                        backwards,
                        speed: Speed::new(n, d).expect("not too fast"),
                        fade_in: part(35, 48_000),
                        fade_out: part(88, 44_100),
                        advance,
                        ..plain.clone()
                    });
                }
            }
        }
    }
    all
}

#[test]
fn a_reading_is_the_same_on_either_side_of_a_crossfade() {
    let song = song((44_100, 1_000));
    for reading in readings(&song) {
        let alone = Cut {
            reading: reading.clone(),
            ..Cut::default()
        };
        let under = joined(&song, reading);
        for rate in RATES {
            let alone = song.cut(&alone, rate).expect("a cut by itself");
            let under = song.cut(&under, rate).expect("a cut with a crossfade");
            let other = under.crossfade.as_deref().expect("its other side");
            assert_eq!(
                (alone.sound, alone.from, alone.window()),
                (other.sound, other.from, other.window),
                "{under:?} at {rate}"
            );
        }
    }
}

#[test]
fn a_reading_comes_back_from_the_file_on_either_side() {
    let mut song = song((44_100, 1_000));
    let mut cuts = vec![];
    for reading in readings(&song) {
        cuts.push(joined(&song, reading.clone()));
        cuts.push(Cut {
            reading,
            ..Cut::default()
        });
    }
    for (number, cut) in (1..).zip(&mut cuts) {
        cut.number = number;
    }
    song.clips[0].sounds = cuts;
    let text = song.to_text();
    let again = Project::from_text(&text).unwrap();
    assert_eq!(again, song);
    assert_eq!(again.to_text(), text);
}

/// The words for one cut, written down here and not taken from the code.
#[test]
fn both_sides_are_said_in_the_same_words() {
    let mut song = song((44_100, 1_000));
    let mut reading = readings(&song).pop().unwrap();
    reading.unknown.insert("hers".into(), json!(1));
    let mut cut = joined(&song, reading.clone());
    cut.reading = reading;
    cut.at = Quarters::whole(1);
    cut.length = Some(Quarters::whole(2));
    cut.offset = Quarters::new(8, 3).unwrap();
    cut.unknown.insert("mine".into(), json!(2));
    let other = cut.crossfade.as_mut().unwrap();
    other.unknown.insert("theirs".into(), json!(3));
    let id = song.sounds[0].id;
    song.clips[0].sounds = vec![cut];
    let reading = json!({
        "sound": id, "from": "627/160", "to": "59187/80", "backwards": true,
        "speed": "8751/10000", "gain_tenths": -60, "fade_in": "7/9600", "fade_out": "22/11025",
        "advance": "17/96000", "hers": 1,
    });
    let cut = json!({
        "at": "1", "length": "2", "offset": "8/3", "reading": reading, "mine": 2,
        "join": { "before": "1", "reading": reading, "theirs": 3 },
    });
    let file: Value = serde_json::from_str(&song.to_text()).unwrap();
    assert_eq!(file["clips"][0]["sounds"], json!([cut]));
    assert_eq!(Project::from_text(&file.to_string()), Ok(song));
}

/// What a file of so many frames plays of a reading: where it begins and ends, and the two
/// fades.
fn heard(file: (u32, u64), reading: &Value, rate: u32) -> [i64; 4] {
    let song = song(file);
    let mut text: Value = serde_json::from_str(&song.to_text()).expect("a file");
    let whole = &mut text["clips"][0]["sounds"][0]["reading"];
    for (name, value) in reading.as_object().expect("names and values") {
        whole[name] = value.clone();
    }
    let song = Project::from_text(&text.to_string()).expect("a song");
    let cut = song
        .cut(&song.clips[0].sounds[0], rate)
        .expect("it can be played");
    let window = cut.window().expect("a window");
    [window.first, window.end, window.fade_in, window.fade_out]
}

/// A fade is as long as it says at every sample rate, to the nearest frame. Nothing else has
/// a say in it: not where the window begins, not its speed, and not where the file ends.
#[test]
fn a_fade_is_as_long_as_it_says() {
    // 1,001 frames of 48 kHz are 919.67 of 44.1 kHz and 2,002 of 96 kHz. The window begins at
    // frame 18 of the file, which is 16.54.
    let sand = json!({"from": "18", "to": "90025", "fade_in": "1001/48000"});
    let file = (48_000, 120_000);
    assert_eq!(heard(file, &sand, 44_100), [17, 82_710, 920, 0]);
    assert_eq!(heard(file, &sand, 48_000), [18, 90_025, 1_001, 0]);
    assert_eq!(heard(file, &sand, 96_000), [36, 180_050, 2_002, 0]);
    // 37/2100 seconds are 777 frames of 44.1 kHz, 845.7 of 48 kHz and 1,691.4 of 96 kHz.
    let tape = json!({"from": "3", "to": "88203", "backwards": true, "fade_out": "37/2100"});
    let file = (44_100, 110_250);
    assert_eq!(heard(file, &tape, 44_100), [3, 88_203, 0, 777]);
    assert_eq!(heard(file, &tape, 48_000), [3, 96_003, 0, 846]);
    assert_eq!(heard(file, &tape, 96_000), [7, 192_007, 0, 1_691]);
    // Five frames of 96 kHz are two and a half of 48 kHz. Two of those last four frames of
    // the file, whichever way it runs.
    for backwards in [false, true] {
        let short = json!({"backwards": backwards, "fade_out": "2/48000"});
        assert_eq!(heard((96_000, 5), &short, 96_000), [0, 5, 0, 4]);
        assert_eq!(heard((96_000, 5), &short, 48_000), [0, 3, 0, 2]);
    }
    // At half the speed the same sound lasts twice as long, and its fades don't.
    let slow = json!({"to": "20", "speed": "1/2", "fade_in": "7/48000", "fade_out": "9/48000"});
    assert_eq!(heard((48_000, 100), &slow, 48_000), [0, 40, 7, 9]);
    assert_eq!(heard((48_000, 100), &slow, 96_000), [0, 80, 14, 18]);
}

/// Frames 1 to 9 of 48 kHz are half a frame to four and a half of 24 kHz, which round to 1
/// and 5. Of the 4 that are left each fade would like 1.5, so both have 2. If they were a
/// little longer, the fade in would have what it wants, and the other the rest.
#[test]
fn two_fades_never_overlap() {
    let file = (48_000, 100);
    for backwards in [false, true] {
        let fades = |fade_in: &str, fade_out: &str| {
            let reading = json!({"from": "1", "to": "9", "backwards": backwards,
                "fade_in": fade_in, "fade_out": fade_out});
            heard(file, &reading, 24_000)
        };
        assert_eq!(fades("3/48000", "3/48000"), [1, 5, 2, 2]);
        assert_eq!(fades("5/48000", "3/48000"), [1, 5, 3, 1]);
        assert_eq!(fades("1", "1"), [1, 5, 4, 0]);
        assert_eq!(fades("0", "1"), [1, 5, 0, 4]);
    }
}
