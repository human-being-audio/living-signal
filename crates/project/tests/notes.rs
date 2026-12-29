//! How a note is played, in a file and in edits.

use model::{NoteEvent, Performance};
use project::{Clip, Edit, History, Note, OpenError, Placement, Project, Track};
use serde::Deserialize;
use serde_json::{Value, json};
use timing::{Latency, Occurrence, Quarters};
use touch::{Tuning, Velocity};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn plain(at: i64, key: u8) -> Note {
    Note {
        at: q(at, 4),
        length: q(1, 3),
        key,
        ..Note::default()
    }
}

/// Played hard, let go gently and a semitone flat.
fn touched() -> Note {
    Note {
        velocity: Velocity::FULL,
        release: Velocity::new(1),
        tuning: Tuning::new(-(1 << 25)),
        ..plain(4, 40)
    }
}

fn song(notes: Vec<Note>) -> Project {
    let clip = Clip {
        name: "Riff".into(),
        length: q(4, 1),
        notes,
        ..Clip::default()
    };
    let placement = Placement {
        clip: 0,
        at: q(0, 1),
        length: q(4, 1),
        offset: q(0, 1),
        ..Placement::default()
    };
    let track = Track {
        placements: vec![placement],
        ..Track::default()
    };
    Project {
        clips: vec![clip].into(),
        tracks: vec![track].into(),
        ..Project::default()
    }
}

/// The notes as they are in the file.
fn written(project: &Project) -> Vec<Value> {
    let text: Value = serde_json::from_str(&project.to_text()).expect("it is JSON");
    text["clips"][0]["notes"]
        .as_array()
        .expect("a list")
        .clone()
}

/// The same song with a note that a file has.
fn with(note: &Value) -> Result<Project, OpenError> {
    let text = song(vec![]).to_text();
    let notes = format!("\"notes\": [{note}]");
    Project::from_text(&text.replacen("\"notes\": []", &notes, 1))
}

/// Nothing is written that goes without saying, so songs from before are written the
/// way they were, and mean what they did.
#[test]
fn a_note_that_is_played_as_usual_does_not_say_so() {
    let project = song(vec![plain(1, 36)]);
    let as_before = r#"
        {
          "at": "1/4",
          "length": "1/3",
          "key": 36
        }
"#;
    assert!(project.to_text().contains(as_before));
    let read = with(&json!({"at": "1/4", "length": "1/3", "key": 36})).unwrap();
    assert_eq!(read.clips[0].notes, project.clips[0].notes);
    let note = &read.clips[0].notes[0];
    assert_eq!((note.velocity.get(), note.release.get()), (52_428, 0));
    assert_eq!((note.tuning.get(), note.unknown()), (0, None));
}

#[test]
fn how_a_note_is_played_is_written_in_whole_numbers() {
    let project = song(vec![touched()]);
    let as_written = json!({
        "at": "1",
        "length": "1/3",
        "key": 40,
        "velocity": 65_535,
        "release": 1,
        "tuning": -33_554_432,
    });
    let read = with(&as_written).unwrap();
    assert_eq!(read.clips[0].notes, project.clips[0].notes);
    assert_eq!(written(&project), [as_written]);
    // Every number comes back, also those that say the same as nothing.
    for (velocity, release, tuning) in [(0, 65_535, i32::MAX), (52_428, 0, 0), (1, 2, i32::MIN)] {
        let note = json!({"at": "0", "length": "1", "key": 1,
            "velocity": velocity, "release": release, "tuning": tuning});
        let read = with(&note).unwrap();
        let note = &read.clips[0].notes[0];
        let numbers = (note.velocity.get(), note.release.get(), note.tuning.get());
        assert_eq!(numbers, (velocity, release, tuning));
        assert_eq!(Project::from_text(&read.to_text()), Ok(read));
    }
}

/// This is what the program read before notes had any of it.
#[test]
fn a_program_that_knows_nothing_of_it_can_still_read_the_note() {
    #[derive(Debug, PartialEq, Deserialize)]
    struct Before {
        at: String,
        length: String,
        key: u8,
    }
    let note = written(&song(vec![touched()])).remove(0);
    let expected = Before {
        at: "1".into(),
        length: "1/3".into(),
        key: 40,
    };
    assert_eq!(serde_json::from_value::<Before>(note).unwrap(), expected);
}

#[test]
fn nonsense_about_how_a_note_is_played_is_refused() {
    for (what, value) in [
        ("velocity", json!(65_536)),
        ("velocity", json!(-1)),
        ("velocity", json!(0.8)),
        ("velocity", json!("loud")),
        ("velocity", json!(null)),
        ("release", json!(65_536)),
        ("release", json!([])),
        ("tuning", json!(2_147_483_648_u32)),
        ("tuning", json!(0.5)),
        ("press_order", json!(0)),
        ("press_order", json!(-1)),
        ("release_order", json!(65_536)),
        ("release_order", json!(0.5)),
    ] {
        let mut note = json!({"at": "0", "length": "1", "key": 1});
        note[what] = value.clone();
        let refused = with(&note);
        let is_broken = matches!(refused, Err(OpenError::Broken(_)));
        assert!(is_broken, "{what}: {value}");
    }
}

/// Somebody else's note stays theirs, whatever we do to it.
#[test]
fn what_we_do_not_recognize_on_a_note_is_kept() {
    let theirs = json!({"number": 1, "at": "1", "length": "1", "key": 60, "velocity": 9,
        "breath": 0.5, "pressure": [["0", 7], ["1/2", 9]]});
    let project = with(&theirs).unwrap();
    assert_eq!(written(&project), [theirs]);

    let before = project.clips[0].notes[0].clone();
    let mut history = History::new(project);
    let after = Note {
        key: 61,
        velocity: Velocity::new(10),
        ..before.clone()
    };
    let change = Edit::Notes {
        clip: 0,
        remove: vec![1],
        add: vec![after],
    };
    history.edit(change.name(), |project| project.apply(&change));
    // It is cut short by the next one, and still theirs.
    let cover = Edit::Notes {
        clip: 0,
        remove: vec![],
        add: vec![plain(6, 61)],
    };
    history.edit(cover.name(), |project| project.apply(&cover));
    let expected = json!({"number": 1, "at": "1", "length": "1/2", "key": 61, "velocity": 10,
        "breath": 0.5, "pressure": [["0", 7], ["1/2", 9]]});
    assert_eq!(written(history.now())[0], expected);
}

#[test]
fn a_song_plays_its_notes_as_they_are_written_and_a_take_has_them_too() {
    let project = song(vec![touched()]);
    let song = project.song(48_000).unwrap();
    let mut performance = Performance::new(&song);
    let on = NoteEvent::On {
        key: 72,
        velocity: Velocity::new(1_234),
        tuning: Tuning::new(5),
    };
    let off = NoteEvent::Off {
        key: 72,
        velocity: Velocity::new(4_321),
    };
    for (frame, event) in [(0, on), (12_000, off)] {
        performance.press(0, Occurrence::new(frame), Latency::ZERO, event);
    }
    let take = performance.capture(&song, q(4, 1)).unwrap();
    let written = project.with_take(&take);
    let played = Note {
        velocity: Velocity::new(1_234),
        release: Velocity::new(4_321),
        tuning: Tuning::new(5),
        length: q(1, 2),
        ..plain(0, 72)
    };
    assert_eq!(written.clips[1].notes, [played, touched()]);
    assert_eq!(written.song(48_000).unwrap(), take);
}

/// A long song has hundreds of thousands of them, many times over in the history.
#[test]
fn a_note_takes_little_room() {
    // Two beats, which are exact, take 64 bytes.
    assert!(size_of::<Note>() <= 96, "{}", size_of::<Note>());
    assert!(size_of::<model::Note>() <= 80);
}

#[test]
fn a_song_only_has_the_order_of_notes_when_it_changes_what_it_plays() {
    let project = song(vec![]);
    let empty = project.song(48_000).unwrap();
    let capture = |down: [u8; 2], up: [u8; 2]| {
        let mut live = Performance::new(&empty);
        for key in down {
            live.press(0, Occurrence::new(20), Latency::ZERO, NoteEvent::on(key));
        }
        for key in up {
            live.press(0, Occurrence::new(120), Latency::ZERO, NoteEvent::off(key));
        }
        let take = live.capture(&empty, q(4, 1)).unwrap();
        let text = project.with_take(&take).to_text();
        let reopened = Project::from_text(&text).unwrap();
        assert_eq!(reopened.song(48_000).unwrap(), take);
        serde_json::from_str::<Value>(&text).unwrap()
    };
    let plain = capture([40, 80], [40, 80]);
    assert!(plain.get("needs").is_none());
    let press = capture([80, 40], [40, 80]);
    assert!(press.get("needs").is_none());
    let notes = press["clips"][1]["notes"].as_array().unwrap();
    assert_eq!(notes[0]["key"], 40);
    assert_eq!(notes[0]["press_order"], 2);
    assert_eq!(notes[1]["press_order"], 1);
    assert!(notes[0].get("release_order").is_none());
    let release = capture([40, 80], [80, 40]);
    let notes = release["clips"][1]["notes"].as_array().unwrap();
    assert_eq!(notes[0]["release_order"], 2);
    assert_eq!(notes[1]["release_order"], 1);
    assert!(notes[0].get("press_order").is_none());
}

#[test]
fn the_file_can_order_same_frame_events_without_ordering_the_note_list() {
    let legacy = song(vec![plain(0, 80), plain(0, 40)]);
    let mut text: Value = serde_json::from_str(&legacy.to_text()).unwrap();
    let played = |value: &Value| {
        let p = Project::from_text(&value.to_string()).unwrap();
        let song = p.song(48_000).unwrap();
        Performance::new(&song)
            .play(&song, 0, Occurrence::new(10_000))
            .unwrap()
            .notes
            .into_iter()
            .map(|(_, event)| event)
            .collect::<Vec<_>>()
    };
    let low_first = [
        NoteEvent::on(40),
        NoteEvent::on(80),
        NoteEvent::off(40),
        NoteEvent::off(80),
    ];
    assert_eq!(played(&text), low_first);
    let notes = text["clips"][0]["notes"].as_array_mut().unwrap();
    for note in notes {
        note["press_order"] = if note["key"] == 80 {
            json!(1)
        } else {
            json!(2)
        };
        note["release_order"] = json!(65_535);
    }
    let expected = [
        NoteEvent::on(80),
        NoteEvent::on(40),
        NoteEvent::off(40),
        NoteEvent::off(80),
    ];
    assert_eq!(played(&text), expected);
    text["clips"][0]["notes"].as_array_mut().unwrap().reverse();
    assert_eq!(played(&text), expected);
}
