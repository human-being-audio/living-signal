//! What follows a Launcher action through an edit, even if this reader
//! can only carry the action through to the next save.
use project::{Edit, History, Onto, Project, Slot};
use serde_json::{Value, json};

const SONG: &str = include_str!("songs/4-all.json");

fn written(song: &Project) -> Value {
    serde_json::from_str(&song.to_text()).expect("song document")
}

fn action(doc: &Value, track: usize, scene: usize) -> &Value {
    let id = doc["tracks"][track]["id"].as_str().expect("track id");
    &doc["scenes"][scene]["slots"][id]
}

#[test]
fn the_whole_action_moves_and_the_next_occupant_keeps_its_own_fields() {
    let file: Value = serde_json::from_str(SONG).unwrap();
    assert_eq!(action(&file, 0, 0)["later"], 193);
    assert_eq!(action(&file, 0, 1)["later"], 201);
    for to in [(0, 2), (5, 0), (7, 2)] {
        let mut history = History::new(Project::read(SONG).unwrap().project);
        let before = history.now().clone();
        history.edit("Move", |p| p.apply(&Edit::MoveSlot { from: (0, 0), to }));
        let moved = written(history.now());
        assert_eq!(action(&moved, to.0, to.1), action(&file, 0, 0));
        assert_eq!(action(&moved, 7, 0), action(&file, 7, 0));
        assert!(action(&moved, 0, 0).is_null());
        history.edit("Fill", |p| {
            p.apply(&Edit::MoveSlot {
                from: (0, 1),
                to: (0, 0),
            });
        });
        let saved = history.now().to_text();
        let reopened = Project::read(&saved).unwrap().project;
        let both = written(&reopened);
        assert_eq!(action(&both, 0, 0), action(&file, 0, 1));
        assert_eq!(action(&both, to.0, to.1), action(&file, 0, 0));
        assert!(action(&both, 0, 1).is_null());
        assert!(history.undo());
        assert_eq!(written(history.now()), moved);
        assert!(history.undo());
        assert_eq!(history.now(), &before);
        assert!(history.redo());
        assert!(history.redo());
        assert_eq!(history.now().to_text(), saved);
    }
}

#[test]
fn an_unreadable_action_cannot_be_filled_as_an_empty_slot() {
    let original = Project::read(SONG).unwrap().project;
    let kept = json!({ "does": "breathe", "later": 198 });
    assert_eq!(*action(&written(&original), 7, 0), kept);
    for edit in [
        Edit::MoveSlot {
            from: (0, 0),
            to: (7, 0),
        },
        Edit::Slot {
            track: 7,
            row: 0,
            slot: Slot::Clip(0),
        },
        Edit::NewClip { track: 7, row: 0 },
        Edit::AddSound {
            sound: Box::new(original.sounds[0].clone()),
            onto: Onto::Slot { track: 7, row: 0 },
        },
    ] {
        let mut song = original.clone();
        assert!(song.try_apply(&edit).is_err(), "{edit:?}");
        assert_eq!(song, original);
        let mut history = History::new(original.clone());
        history.edit("Fill", |p| p.apply(&edit));
        assert!(!history.undo());
        let reopened = Project::read(&history.now().to_text()).unwrap().project;
        assert_eq!(*action(&written(&reopened), 7, 0), kept);
    }
}

#[test]
fn replacing_an_action_leaves_no_old_fields_when_its_slot_is_used_again() {
    let mut song = Project::read(SONG).unwrap().project;
    for track in [7, 3, 0] {
        for slot in [Slot::BackToArrangement, Slot::Empty] {
            song.try_apply(&Edit::Slot {
                track,
                row: 0,
                slot,
            })
            .unwrap();
        }
        assert!(action(&written(&song), track, 0).is_null());
        let clip = Edit::MoveSlot {
            from: (0, 1),
            to: (track, 0),
        };
        song.try_apply(&clip).unwrap();
        assert_eq!(action(&written(&song), track, 0)["later"], 201);
        song.try_apply(&Edit::MoveSlot {
            from: (track, 0),
            to: (0, 1),
        })
        .unwrap();
        let reopened = Project::read(&song.to_text()).unwrap().project;
        assert!(action(&written(&reopened), track, 0).is_null());
        assert_eq!(action(&written(&reopened), 0, 1)["later"], 201);
    }
}

#[test]
fn undo_of_explicit_stop_brings_back_the_unavailable_action() {
    let mut h = History::new(Project::read(SONG).unwrap().project);
    let before = h.now().to_text();
    h.edit("Stop", |p| {
        p.apply(&Edit::Slot {
            track: 7,
            row: 0,
            slot: Slot::Stop,
        });
    });
    assert_eq!(action(&written(h.now()), 7, 0), &json!({"does":"stop"}));
    assert!(h.undo());
    assert!(h.now().kept_slot(7, 0));
    assert_eq!(h.now().to_text(), before);
    assert!(h.redo());
    assert_eq!(action(&written(h.now()), 7, 0), &json!({"does":"stop"}));
}
