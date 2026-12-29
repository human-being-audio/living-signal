//! The songs in `songs/` include the files of 26 December 2026
//! and examples of later additions. They catch unintended changes.
//!
//! Until somebody else has a release the format may still change. Then the files are written
//! again, in a commit that says what is different and why. What they sound like is in the
//! tests of the package `headless`, and doesn't change with the format.

use std::collections::BTreeSet;

use project::{Does, Project, Trigger};
use serde_json::{Value, json};

const ALL: &str = include_str!("songs/4-all.json");
const LOST_LANE: &str = include_str!("songs/4-lost-lane.json");
const LOST_INPUT: &str = include_str!("songs/4-lost-input.json");

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).expect("a file that the program wrote")
}

/// Every path to a field, with `*` for the track in the slots of a scene.
fn paths(value: &Value, path: &str, all: &mut BTreeSet<String>) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                let name = if path == "/scenes/slots" { "*" } else { name };
                let path = format!("{path}/{name}");
                paths(value, &path, all);
                all.insert(path);
            }
        }
        Value::Array(parts) => parts.iter().for_each(|part| paths(part, path, all)),
        _ => {}
    }
}

/// Each path in the index must occur in these songs, with a later field
/// on its open parent. Two extra fields appear in another example.
/// This cannot detect a field missing from both the index and the songs.
#[test]
fn the_songs_cover_the_index_and_its_open_parts() {
    let file = json_of(ALL);
    let mut has = BTreeSet::new();
    paths(&file, "", &mut has);
    for song in [
        include_str!("songs/4-anchors.json"),
        include_str!("songs/4-chance.json"),
        include_str!("songs/4-slices.json"),
        include_str!("songs/4-stretch.json"),
        include_str!("songs/4-controls.json"),
        include_str!("songs/4-mixer.json"),
        include_str!("songs/4-line-parts.json"),
    ] {
        paths(&json_of(song), "", &mut has);
    }
    let keys: Vec<_> = include_str!("songs/4-keys.txt").lines().collect();
    let missing: Vec<_> = keys.iter().filter(|key| !has.contains(**key)).collect();
    assert_eq!(missing, [&"/mood", &"/tracks/color"]);
    // What is in a slot or on a pad says what it does and nothing else, and a device has
    // its own settings.
    let closed = ["/mappings/does", "/tracks/devices/settings"];
    for key in keys {
        let Some((part, _)) = key.rsplit_once('/') else {
            panic!("{key} is no path");
        };
        let is_missing = !has.contains(&format!("{part}/later"));
        assert!(!is_missing || closed.contains(&part), "{part}");
    }
    // One slot and one pad do something that nobody knows, `breathe` and `wave_at`.
    let opened = Project::read(ALL).expect("it opens");
    let said = [
        "a slot of Drop that can't be read, which is kept",
        "a pad that can't be read, which is kept",
    ];
    assert_eq!(opened.mended, said);
}

/// Nobody hears what a pad does until it is hit. They are in the order of the file, with
/// tracks and scenes by their places. The last one does something unknown, and is only kept.
#[test]
fn the_pads_do_what_they_did() {
    let song = Project::from_text(ALL).expect("it opens");
    let does: Vec<_> = song.mappings.iter().map(|pad| pad.does).collect();
    assert_eq!(
        does,
        [
            Does::PlayOrStop,
            Does::Capture,
            Does::LaunchScene(1),
            Does::LaunchSlot { track: 8, row: 0 },
            Does::StopTrack(3),
            Does::StopAll,
            Does::BackToArrangement(None),
            Does::BackToArrangement(Some(4)),
            Does::Turn(0),
            Does::Turn(1),
            Does::Volume(None),
            Does::Volume(Some(5)),
            Does::Pan(None),
            Does::Pan(Some(2)),
            Does::Mute(None),
            Does::Mute(Some(8)),
            Does::Solo(1),
            Does::Turn(3),
        ]
    );
    for (pad, number) in song.mappings.iter().zip(0..) {
        let trigger = if number % 2 == 0 {
            Trigger::Note {
                channel: 9,
                key: number,
            }
        } else {
            Trigger::Control { channel: 0, number }
        };
        assert_eq!(pad.trigger, trigger);
    }
}

/// The drive on "Drums" had a lane and a pad that turned it. One id in the file was changed
/// by hand, so now neither of them turns anything.
///
/// Both stay in the file as they were, and both are said. That is no reason to refuse the
/// song when it is read strictly, because saving loses nothing.
#[test]
fn a_lane_for_nothing_is_kept_with_its_pad_and_said() {
    let opened = Project::read(LOST_LANE).expect("it opens");
    let said = [
        "Drums drive, which turns nothing and is kept",
        "a pad for something that isn't there, which is kept",
    ];
    assert_eq!(opened.mended, said);
    let file = json_of(LOST_LANE);
    let nothing = json!({"part": "00000000000000aa", "what": "oversampling"});
    let is_nothing =
        |address: &Value| address["part"] == nothing["part"] && address["what"] == nothing["what"];
    assert!(is_nothing(&file["controls"][0]["turns"]));
    assert_eq!(file["controls"].as_array().map(Vec::len), Some(1));
    let pads = file["mappings"].as_array().expect("pads");
    let pad = pads.last().expect("the pad for the lane");
    assert_eq!(pad["does"], json!({"turn": nothing}));
    assert_eq!(opened.project.controls, []);
    assert_eq!(opened.project.mappings.len(), pads.len() - 1);
    assert_eq!(opened.project.to_text(), LOST_LANE);
    assert_eq!(Project::from_text(LOST_LANE), Ok(opened.project));
}

/// The ducker on "Bass" listened to "Drums". One id in the file was changed by hand, so
/// now its first input points to nothing. The second points to "Cuts", which is there.
///
/// The ducker hears nothing, and never the second instead. All of its inputs stay in the
/// file as they were, and what it lost is said. A further input that points to nothing is
/// no reason to say anything, as in the song with everything.
#[test]
fn an_input_from_nothing_is_kept_with_those_after_it_and_said() {
    let opened = Project::read(LOST_INPUT).expect("it opens");
    let said = ["what the ducker on Bass listens to, which is kept"];
    assert_eq!(opened.mended, said);
    let file = json_of(LOST_INPUT);
    let ducker = &file["tracks"][2]["devices"][1];
    let parts = [0, 1, 2].map(|input| ducker["inputs"][input]["part"].clone());
    let (nobody, cuts) = ("00000000000000aa", "7100000000000002");
    assert_eq!(parts, [nobody, cuts, "ffffffffffffff01"]);
    assert_eq!(opened.project.tracks[2].devices[1].listens_to(), None);
    assert_eq!(opened.project.to_text(), LOST_INPUT);
    assert_eq!(Project::from_text(LOST_INPUT), Ok(opened.project));
}

#[test]
fn a_cropped_chord_keeps_both_turn_counts_and_later_fields() {
    use model::{NoteEvent, Performance};
    use timing::Occurrence;
    let text = include_str!("songs/4-chance.json");
    let s = Project::from_text(text).unwrap();
    let written = s.to_text();
    let v = json_of(&written);
    assert_eq!(v["tracks"][0]["placements"][0]["rolls"]["later"], true);
    assert_eq!(v["clips"][0]["notes"][0]["from_roll"]["later"], 4);
    // Seed 42, draw 17. The placement and the cropped chord each
    // add one. At 40%, 14 and 331 hit, 773 and 493 miss.
    for p in [s, Project::from_text(&written).unwrap()] {
        let song = p.song(48_000).unwrap();
        let keys = Performance::new(&song)
            .play(&song, 0, Occurrence::new(96_000))
            .unwrap()
            .notes;
        let mut expected = vec![];
        for start in [0, 24_000] {
            for frame in [start, start + 6_000] {
                for key in [60, 64] {
                    let event = if frame == start {
                        NoteEvent::on(key)
                    } else {
                        NoteEvent::off(key)
                    };
                    expected.push((Occurrence::new(frame), event));
                }
            }
        }
        assert_eq!(keys, expected);
    }
}
