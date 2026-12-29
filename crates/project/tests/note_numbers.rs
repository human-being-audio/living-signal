//! Every note and every cut has a number that stays with it. All of them are written down
//! by hand here.

use std::path::Path;

use model::{NoteEvent, Performance};
use project::{
    Chord, Clip, Cut, Edit, Groove, History, Hit, Id, Note, Onto, Opened, Placement, Project,
    Sound, Swing, Track,
};
use serde_json::{Value, json};
use timing::{Latency, Occurrence, Quarters};
use touch::{Tuning, Velocity};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// A beat long.
fn note(at: i64, key: u8) -> Note {
    Note {
        at: q(at, 1),
        length: q(1, 1),
        key,
        ..Note::default()
    }
}

const PHRASE: Id = Id::numbered(0x10);
const ANSWER: Id = Id::numbered(0x20);

fn clip(id: Id, notes: Vec<Note>) -> Clip {
    Clip {
        id,
        name: "Riff".into(),
        length: q(8, 1),
        notes,
        ..Clip::default()
    }
}

fn placed(id: u64, at: i64) -> Placement {
    Placement {
        id: Id::numbered(id),
        at: q(at, 1),
        length: q(8, 1),
        ..Placement::default()
    }
}

/// Two sounds in the clip that has three notes.
fn cut_up() -> History {
    let sound = rain();
    let cut = |at, from| Cut {
        at: q(at, 1),
        reading: project::Reading::new(sound.id, from),
        ..Cut::default()
    };
    let phrase = Clip {
        sounds: vec![cut(0, 0), cut(6, 9)],
        ..clip(PHRASE, vec![note(0, 60), note(2, 64), note(4, 67)])
    };
    History::new(Project {
        clips: vec![phrase].into(),
        sounds: vec![sound].into(),
        ..Project::default()
    })
}

/// Three notes: 1 on key 60, 2 on key 64 and 3 on key 67. Two places play them. Another
/// clip has a 1 and a 2 of its own.
fn song() -> History {
    let phrase = vec![note(0, 60), note(2, 64), note(4, 67)];
    let answer = vec![note(1, 40), note(5, 43)];
    let track = Track {
        placements: vec![placed(0x31, 0), placed(0x32, 8)],
        ..Track::default()
    };
    History::new(Project {
        clips: vec![clip(PHRASE, phrase), clip(ANSWER, answer)].into(),
        tracks: vec![track].into(),
        ..Project::default()
    })
}

/// Number, key and beat of each note, in the order of the numbers.
fn notes(clip: &Clip) -> Vec<(u32, u8, Quarters)> {
    let all = clip.notes.iter().map(|on| (on.number, on.key, on.at));
    let mut all: Vec<_> = all.collect();
    all.sort_unstable();
    all
}

fn cuts(clip: &Clip) -> Vec<(u32, Quarters)> {
    let all = clip.sounds.iter().map(|cut| (cut.number, cut.at));
    let mut all: Vec<_> = all.collect();
    all.sort_unstable();
    all
}

/// The notes of a clip with these numbers.
fn hits(song: &History, clip: usize, numbers: &[u32]) -> Vec<Hit> {
    let clip = &song.now().clips[clip];
    let hit = |number: &u32| {
        let found = clip.notes.iter().find(|on| on.number == *number);
        let note = found.expect("a note with this number").clone();
        Hit {
            clip: clip.id,
            note,
        }
    };
    numbers.iter().map(hit).collect()
}

fn apply(song: &mut History, edit: &Edit) {
    let name = edit.name();
    song.edit(name, |project| project.apply(edit));
}

/// Change these notes together. Which numbers are selected afterwards?
fn chord(song: &mut History, chosen: &[Hit], change: Chord) -> Vec<u32> {
    let edit = song.now().chord(chosen, change).expect("it can be done");
    apply(song, &edit);
    selected(&edit)
}

fn selected(edit: &Edit) -> Vec<u32> {
    let Edit::Chord(plan) = edit else {
        return vec![];
    };
    plan.after().iter().map(|hit| hit.note.number).collect()
}

fn add(clip: usize, note: Note) -> Edit {
    Edit::Notes {
        clip,
        remove: vec![],
        add: vec![note],
    }
}

#[test]
fn a_file_without_numbers_counts_from_one_in_its_own_order() {
    let written = |at: &str, key: u8| json!({"at": at, "length": "1", "key": key});
    let file = |notes: Vec<Value>| {
        let sound = "00000000000000aa";
        let reading = json!({"sound": sound, "from": "0"});
        json!({
            "format": "song", "version": 4,
            "sounds": [{"id": sound, "name": "Rain", "file": "Rain.wav", "hash": "ab",
                "rate": 48_000, "frames": 96_000, "channels": 2}],
            "clips": [
                {"id": "00000000000000c1", "length": "8", "notes": notes,
                    "sounds": [{"at": "4", "reading": reading}, {"at": "0", "reading": reading}]},
                {"id": "00000000000000c2", "length": "8", "notes": [written("3", 50)]},
            ],
        })
    };
    let open = |file: &Value| Project::from_text(&file.to_string()).expect("a song");
    // Neither the beats nor the keys are in order here.
    let first = file(vec![written("4", 60), written("0", 67), written("2", 64)]);
    let song = open(&first);
    let expected = [(1, 60, q(4, 1)), (2, 67, q(0, 1)), (3, 64, q(2, 1))];
    assert_eq!(notes(&song.clips[0]), expected);
    assert_eq!(cuts(&song.clips[0]), [(1, q(4, 1)), (2, q(0, 1))]);
    assert_eq!(notes(&song.clips[1]), [(1, 50, q(3, 1))]);
    assert_eq!(notes(&open(&first).clips[0]), expected, "for everybody");

    // Another order gives other numbers. It is still the same music.
    let other = open(&file(vec![
        written("0", 67),
        written("2", 64),
        written("4", 60),
    ]));
    let expected = [(1, 67, q(0, 1)), (2, 64, q(2, 1)), (3, 60, q(4, 1))];
    assert_eq!(notes(&other.clips[0]), expected);
    let plays = |song: &Project| song.song(48_000).expect("it plays").clips().to_vec();
    assert_eq!(plays(&song), plays(&other));

    // A note that can't be played has had its place in the file. One that can't even be
    // read has not.
    let mend = |bad: Value| {
        let text = file(vec![written("0", 67), bad, written("4", 60)]).to_string();
        let opened = Project::read(&text).expect("a damaged song");
        assert_eq!(opened.mended.len(), 1, "{:?}", opened.mended);
        notes(&opened.project.clips[0])
    };
    let early = [(1, 67, q(0, 1)), (3, 60, q(4, 1))];
    assert_eq!(mend(written("-3", 64)), early);
    let strange = [(1, 67, q(0, 1)), (2, 60, q(4, 1))];
    assert_eq!(mend(json!({"at": "2", "key": "high"})), strange);
}

#[test]
fn moving_transposing_and_resizing_keep_the_number() {
    let still = [(1, 60, q(0, 1)), (3, 67, q(4, 1))];
    let by = |by, keys| Chord::Move { by, keys };
    let stretch = Chord::Stretch {
        by: q(1, 2),
        minimum: q(1, 4),
    };
    let quantize = Chord::Quantize {
        step: q(3, 1),
        strength: 100,
        swing: Swing::Percent(50),
    };
    for (change, key, at) in [
        (by(q(1, 2), 0), 64, q(5, 2)),
        (by(q(0, 1), 12), 76, q(2, 1)),
        // In front of the first and onto the key of the last.
        (by(q(-2, 1), 3), 67, q(0, 1)),
        (stretch, 64, q(2, 1)),
        (Chord::Harder(5), 64, q(2, 1)),
        (Chord::Tuning(Tuning::new(9)), 64, q(2, 1)),
        (Chord::Release(Velocity::FULL), 64, q(2, 1)),
        (quantize, 64, q(3, 1)),
    ] {
        let mut song = song();
        let chosen = hits(&song, 0, &[2]);
        assert_eq!(chord(&mut song, &chosen, change), [2], "{change:?}");
        let expected = [still[0], (2, key, at), still[1]];
        assert_eq!(notes(&song.now().clips[0]), expected, "{change:?}");
        let other = [(1, 40, q(1, 1)), (2, 43, q(5, 1))];
        assert_eq!(notes(&song.now().clips[1]), other);
    }
}

#[test]
fn a_groove_keeps_the_numbers() {
    let mut song = song();
    let from = hits(&song, 1, &[1, 2]);
    let groove: Groove = song
        .now()
        .copy_groove(&from, q(1, 1), q(4, 1))
        .expect("a bar");
    let chosen = hits(&song, 0, &[3, 1]);
    let edit = song.now().groove(&chosen, &groove, 100, 100);
    let edit = edit.expect("it fits");
    apply(&mut song, &edit);
    assert_eq!(selected(&edit), [3, 1]);
    let now: Vec<_> = notes(&song.now().clips[0]);
    assert_eq!(
        now.iter().map(|on| (on.0, on.1)).collect::<Vec<_>>(),
        [(1, 60), (2, 64), (3, 67)]
    );
}

/// Notes in two clips can have one number. A selection says which clip it means.
#[test]
fn the_same_number_in_two_clips_is_two_notes() {
    let mut song = song();
    let mut chosen = hits(&song, 1, &[2]);
    chosen.extend(hits(&song, 0, &[2]));
    let up = Chord::Move {
        by: q(0, 1),
        keys: 1,
    };
    assert_eq!(chord(&mut song, &chosen, up), [2, 2]);
    let phrase = [(1, 60, q(0, 1)), (2, 65, q(2, 1)), (3, 67, q(4, 1))];
    assert_eq!(notes(&song.now().clips[0]), phrase);
    let answer = [(1, 40, q(1, 1)), (2, 44, q(5, 1))];
    assert_eq!(notes(&song.now().clips[1]), answer);
}

/// No command splits a note yet. This is how one would say it.
#[test]
fn the_left_half_of_a_split_keeps_the_number_and_the_right_one_is_new() {
    let mut song = song();
    let whole = hits(&song, 0, &[2]).remove(0).note;
    let left = Note {
        length: q(1, 4),
        ..whole.clone()
    };
    let right = Note {
        at: q(9, 4),
        length: q(3, 4),
        ..whole
    };
    let split = Edit::Notes {
        clip: 0,
        remove: vec![2],
        add: vec![left, right],
    };
    apply(&mut song, &split);
    let expected = [
        (1, 60, q(0, 1)),
        (2, 64, q(2, 1)),
        (3, 67, q(4, 1)),
        (4, 64, q(9, 4)),
    ];
    assert_eq!(notes(&song.now().clips[0]), expected);
}

/// The clip is in two places afterwards, and still one clip.
#[test]
fn splitting_a_placed_clip_leaves_its_notes_alone() {
    let mut song = song();
    let first = song.now().tracks[0].placements[0];
    let split = song
        .now()
        .phrase(&[(0, first)], project::Phrase::Split { at: q(3, 1) });
    apply(&mut song, &split.expect("it can be split"));
    assert_eq!(song.now().tracks[0].placements.len(), 3);
    let same = [(1, 60, q(0, 1)), (2, 64, q(2, 1)), (3, 67, q(4, 1))];
    assert_eq!(notes(&song.now().clips[0]), same);
}

#[test]
fn a_note_that_is_cut_short_by_another_keeps_its_number() {
    let mut song = song();
    let middle = Note {
        at: q(5, 2),
        ..note(0, 64)
    };
    apply(&mut song, &add(0, middle));
    let same = [
        (1, 60, q(0, 1)),
        (2, 64, q(2, 1)),
        (3, 67, q(4, 1)),
        (4, 64, q(5, 2)),
    ];
    assert_eq!(notes(&song.now().clips[0]), same);
    assert_eq!(hits(&song, 0, &[2])[0].note.length, q(1, 2));
    // So does one that a shorter clip ends early, and the ones after it are gone.
    let shorter = Edit::Length {
        clip: 0,
        length: q(9, 4),
    };
    apply(&mut song, &shorter);
    assert_eq!(notes(&song.now().clips[0]), same[..2]);
    assert_eq!(hits(&song, 0, &[2])[0].note.length, q(1, 4));
}

#[test]
fn a_duplicate_gets_a_number_of_its_own() {
    let mut song = song();
    let chosen = hits(&song, 0, &[3, 2]);
    // The selection stays in its order, and is the copy from now on.
    let copy = chord(&mut song, &chosen, Chord::Duplicate { step: q(1, 1) });
    assert_eq!(copy, [4, 5]);
    let once = [(1, 60, q(0, 1)), (2, 64, q(2, 1)), (3, 67, q(4, 1))];
    let copies = [(4, 67, q(7, 1)), (5, 64, q(5, 1))];
    assert_eq!(notes(&song.now().clips[0]), [&once[..], &copies].concat());
    // A copy of a copy too.
    let chosen = hits(&song, 0, &[5]);
    let copy = chord(&mut song, &chosen, Chord::Duplicate { step: q(1, 1) });
    assert_eq!(copy, [6]);

    let mut song = self::song();
    let chosen = [hits(&song, 0, &[1]).remove(0).note];
    let again = song.now().again(0, &chosen, q(1, 1)).expect("a note");
    apply(&mut song, &again);
    let copy = [(4, 60, q(1, 1))];
    assert_eq!(notes(&song.now().clips[0]), [&once[..], &copy].concat());
}

#[test]
fn a_pasted_note_gets_a_number_of_its_own() {
    let mut song = song();
    let chosen = hits(&song, 0, &[2, 3]);
    let copied = song.now().copy_notes(&chosen).expect("two notes");
    let paste = |song: &mut History, clip, at| {
        let edit = song.now().paste_notes(&copied, clip, at);
        let edit = edit.expect("there is room");
        apply(song, &edit);
        selected(&edit)
    };
    assert_eq!(paste(&mut song, PHRASE, q(5, 1)), [4, 5]);
    assert_eq!(paste(&mut song, ANSWER, q(0, 1)), [3, 4]);
    let answer = [
        (1, 40, q(1, 1)),
        (2, 43, q(5, 1)),
        (3, 64, q(0, 1)),
        (4, 67, q(2, 1)),
    ];
    assert_eq!(notes(&song.now().clips[1]), answer);
    // Pasting where the same notes are already changes nothing, not even who they are.
    let before = song.now().clone();
    assert_eq!(paste(&mut song, ANSWER, q(0, 1)), [3, 4]);
    assert_eq!(notes(&song.now().clips[1]), answer);
    assert_eq!(song.now(), &before);

    // What was cut comes back as a new one. Nobody has to ask whether it still is the same.
    let chosen = hits(&song, 1, &[1]);
    let (cut, edit) = song.now().cut_notes(&chosen).expect("a note");
    apply(&mut song, &edit);
    let edit = song.now().paste_notes(&cut, ANSWER, q(1, 1));
    apply(&mut song, &edit.expect("there is room"));
    let back = [answer[1], answer[2], answer[3], (5, 40, q(1, 1))];
    assert_eq!(notes(&song.now().clips[1]), back);
}

#[test]
fn an_independent_clip_keeps_all_the_numbers() {
    let mut song = song();
    let gone = hits(&song, 0, &[2]);
    chord(&mut song, &gone, Chord::Delete);
    let second = song.now().tracks[0].placements[1];
    let edit = song.now().make_independent(&[(0, second)]);
    apply(&mut song, &edit.expect("it is linked"));
    let left = [(1, 60, q(0, 1)), (3, 67, q(4, 1))];
    assert_eq!(notes(&song.now().clips[0]), left);
    assert_eq!(notes(&song.now().clips[2]), left);
    assert_ne!(song.now().clips[2].id, PHRASE);
    // Each of them counts on by itself, and 2 stays the one that is gone.
    apply(&mut song, &add(2, note(6, 72)));
    apply(&mut song, &add(2, note(7, 72)));
    apply(&mut song, &add(0, note(6, 30)));
    let there = [left[0], left[1], (4, 72, q(6, 1)), (5, 72, q(7, 1))];
    assert_eq!(notes(&song.now().clips[2]), there);
    let here = [left[0], left[1], (4, 30, q(6, 1))];
    assert_eq!(notes(&song.now().clips[0]), here);
}

/// Two turns are written into one clip. The first one is what was there.
#[test]
fn a_cropped_clip_keeps_the_number_of_each_note_that_comes_first() {
    let mut song = song();
    let twice = Placement {
        length: q(12, 1),
        offset: q(3, 1),
        ..placed(0x33, 16)
    };
    song.edit("Place", |project| {
        project.tracks[0].placements.push(twice);
    });
    let edit = song.now().crop(&[(0, twice)]).expect("it is longer");
    apply(&mut song, &edit);
    // From beat 3 of the first turn to beat 7 of the second.
    let cropped = [
        (1, 60, q(5, 1)),
        (2, 64, q(7, 1)),
        (3, 67, q(1, 1)),
        (4, 67, q(9, 1)),
    ];
    assert_eq!(notes(&song.now().clips[2]), cropped);
}

/// Numbers from two clips mean nothing in a third.
#[test]
fn a_scene_made_from_several_clips_counts_from_one() {
    let mut song = cut_up();
    song.edit("Place", |project| {
        let cut = project.clips[0].sounds[0].clone();
        let answer = Clip {
            sounds: vec![cut],
            ..clip(ANSWER, vec![note(1, 40), note(5, 43)])
        };
        project.clips.push(answer.numbered());
        let track = Track {
            placements: vec![
                Placement {
                    clip: 1,
                    ..placed(0x31, 0)
                },
                placed(0x32, 8),
            ],
            ..Track::default()
        };
        project.tracks.push(track);
    });
    let both = song.now().tracks[0].placements.clone();
    let scene = song.now().make_scene(&[(0, both[0]), (0, both[1])]);
    apply(&mut song, &scene.expect("they fit"));
    let made = &song.now().clips[2];
    let expected = [
        (1, 40, q(1, 1)),
        (2, 43, q(5, 1)),
        (3, 60, q(8, 1)),
        (4, 64, q(10, 1)),
        (5, 67, q(12, 1)),
    ];
    assert_eq!(notes(made), expected);
    assert_eq!(cuts(made), [(1, q(0, 1)), (2, q(8, 1)), (3, q(14, 1))]);
}

#[test]
fn undo_and_redo_bring_back_the_same_numbers() {
    let mut song = song();
    let start = notes(&song.now().clips[0]);
    let chosen = hits(&song, 0, &[1, 3]);
    chord(&mut song, &chosen, Chord::Duplicate { step: q(1, 1) });
    let doubled = notes(&song.now().clips[0]);
    let numbers: Vec<_> = doubled.iter().map(|on| on.0).collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5]);
    let chosen = hits(&song, 0, &[4, 2]);
    chord(&mut song, &chosen, Chord::Delete);
    let deleted = notes(&song.now().clips[0]);
    let numbers: Vec<_> = deleted.iter().map(|on| on.0).collect();
    assert_eq!(numbers, [1, 3, 5]);
    for _ in 0..2 {
        assert!(song.undo());
        assert_eq!(notes(&song.now().clips[0]), doubled);
        assert!(song.undo());
        assert_eq!(notes(&song.now().clips[0]), start);
        assert!(song.redo());
        assert_eq!(notes(&song.now().clips[0]), doubled);
        assert!(song.redo());
        assert_eq!(notes(&song.now().clips[0]), deleted);
    }
}

/// No two versions that Undo and Redo can reach say one number of two notes.
#[test]
fn a_number_that_was_used_is_not_given_away() {
    let mut song = song();
    let last = hits(&song, 0, &[3]);
    chord(&mut song, &last, Chord::Delete);
    apply(&mut song, &add(0, note(4, 72)));
    let expected = [(1, 60, q(0, 1)), (2, 64, q(2, 1)), (4, 72, q(4, 1))];
    assert_eq!(notes(&song.now().clips[0]), expected);
    // Even if nothing is left of any of them.
    let all = hits(&song, 0, &[1, 2, 4]);
    chord(&mut song, &all, Chord::Delete);
    apply(&mut song, &add(0, note(0, 50)));
    assert_eq!(notes(&song.now().clips[0]), [(5, 50, q(0, 1))]);
    // Once 5 is undone and something else is done, no way leads back to it.
    assert!(song.undo());
    apply(&mut song, &add(0, note(1, 51)));
    assert_eq!(notes(&song.now().clips[0]), [(5, 51, q(1, 1))]);
    assert!(!song.redo());
}

#[test]
fn a_captured_clip_counts_from_one_and_the_clip_it_was_played_over_stays() {
    let mut song = song();
    let gone = hits(&song, 0, &[1]);
    chord(&mut song, &gone, Chord::Delete);
    let before = song.now().song(48_000).expect("it plays");
    let mut played = Performance::new(&before);
    // The second key goes down before the first one is let go.
    for (frame, event) in [
        (0, NoteEvent::on(80)),
        (12_000, NoteEvent::on(70)),
        (24_000, NoteEvent::off(80)),
        (36_000, NoteEvent::off(70)),
    ] {
        played.press(0, Occurrence::new(frame), Latency::ZERO, event);
    }
    let take = played.capture(&before, q(4, 1)).expect("a take");
    let captured = song.now().with_take(&take);
    assert_eq!(captured.clips.len(), 3);
    let left = [(2, 64, q(2, 1)), (3, 67, q(4, 1))];
    assert_eq!(notes(&captured.clips[0]), left);
    // The take is one clip with all that was heard in these four beats, so a copy of 2 too.
    let new = [(1, 80, q(0, 1)), (2, 70, q(1, 2)), (3, 64, q(2, 1))];
    assert_eq!(notes(&captured.clips[2]), new);
}

fn rain() -> Sound {
    Sound::new(Path::new("Rain.wav"), "ab".repeat(32), (48_000, 48_000, 2))
}

#[test]
fn a_cut_has_a_number_like_a_note() {
    let mut song = cut_up();
    let two = [(1, q(0, 1)), (2, q(6, 1))];
    assert_eq!(cuts(&song.now().clips[0]), two);
    // A copy that needs a longer clip brings the sound along once more.
    let chosen = hits(&song, 0, &[1, 2, 3]);
    let copies = chord(&mut song, &chosen, Chord::Duplicate { step: q(1, 1) });
    assert_eq!(copies, [4, 5, 6]);
    let clip = &song.now().clips[0];
    assert_eq!(clip.length, q(16, 1));
    let again = [(4, q(8, 1)), (5, q(14, 1))];
    assert_eq!(cuts(clip), [&two[..], &again].concat());
    // The longer clip is one edit, and takes back all of it.
    assert!(song.undo());
    assert_eq!(cuts(&song.now().clips[0]), two);
    // Another sound in its place is another cut.
    let sound = Edit::AddSound {
        sound: Box::new(rain()),
        onto: Onto::Clip(0),
    };
    apply(&mut song, &sound);
    assert_eq!(cuts(&song.now().clips[0]), [(4, q(0, 1))]);
    assert_eq!(song.now().clips[0].numbers, 4);
}

/// Nobody gets there by hand. Better no new note than two with one number.
#[test]
fn nothing_comes_in_once_there_are_no_numbers_left() {
    let mut song = cut_up();
    song.edit("Many", |project| {
        project.clips[0].numbers = u32::MAX;
        project.clips[0].name = "Full".into();
    });
    let before = song.now().clone();
    let chosen = hits(&song, 0, &[1]);
    let step = q(1, 1);
    let copy = song.now().chord(&chosen, Chord::Duplicate { step });
    copy.expect_err("there is no number for it");
    let copied = song.now().copy_notes(&chosen).expect("a note");
    let paste = song.now().paste_notes(&copied, PHRASE, q(6, 1));
    paste.expect_err("there is no number for it");
    let again = song.now().again(0, &[note(0, 60)], step).expect("a note");
    let sound = Edit::AddSound {
        sound: Box::new(rain()),
        onto: Onto::Clip(0),
    };
    for edit in [add(0, note(6, 72)), again, sound] {
        apply(&mut song, &edit);
        assert_eq!(song.now(), &before, "{}", edit.name());
    }
    // What is there can still be changed.
    let up = Chord::Move {
        by: q(0, 1),
        keys: 1,
    };
    assert_eq!(chord(&mut song, &chosen, up), [1]);
}

/// A clip that is numbered as a whole can begin again. Nothing in it is left without one.
#[test]
fn a_clip_that_has_used_all_its_numbers_counts_from_one_again() {
    let two = vec![note(0, 60), note(2, 64)];
    let full = Clip {
        numbers: u32::MAX,
        sounds: vec![Cut::default()],
        ..clip(PHRASE, two)
    };
    let again = full.numbered();
    assert_eq!(notes(&again), [(1, 60, q(0, 1)), (2, 64, q(2, 1))]);
    assert_eq!(cuts(&again), [(1, q(0, 1))]);
    assert_eq!(again.numbers, 2);
}

/// Two are equal if they play the same, as two placements are.
#[test]
fn a_number_is_no_difference_between_two_songs() {
    let song = song();
    let mut other = song.now().clone();
    let clip = &mut other.clips[0];
    (clip.notes[0].number, clip.numbers) = (9, 9);
    assert_eq!(&other, song.now());
    let mut other = History::new(song.now().clone());
    other.edit("Nothing", |project| project.clips[0].numbers = 77);
    assert_eq!(other.undo_name(), None);
    assert!(!other.is_unsaved());
}

#[path = "note_numbers/files.rs"]
mod files;
#[path = "note_numbers/often.rs"]
mod often;
#[path = "note_numbers/waiting.rs"]
mod waiting;
