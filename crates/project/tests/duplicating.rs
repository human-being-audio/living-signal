//! Notes that are put in again right after themselves.

use model::{NoteEvent, Performance};
use project::{
    Clip, Cut, Edit, History, Id, MeterChange, Note, Placement, Project, Reading, Track,
};
use timing::{Occurrence, Quarters};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// In sixteenths.
fn note(at: i64, length: i64, key: u8) -> Note {
    Note {
        at: q(at, 4),
        length: q(length, 4),
        key,
        ..Note::default()
    }
}

/// One clip of so many beats.
fn project(beats: i64, notes: &[Note]) -> Project {
    Project {
        clips: vec![Clip {
            length: q(beats, 1),
            notes: notes.to_vec(),
            ..Clip::default()
        }]
        .into(),
        tracks: vec![Track::default()].into(),
        ..Project::default()
    }
}

/// Duplicate some notes with a grid of sixteenths. What is selected then?
fn again(project: &mut Project, notes: &[Note]) -> Vec<Note> {
    let edit = project.again(0, notes, q(1, 4)).expect("there are some");
    project.apply(&edit);
    project.song(48_000).expect("it can be played");
    let add = match edit {
        Edit::Repeat { add, .. } => Some(add),
        _ => None,
    };
    add.expect("it is that one")
}

/// How many beats the clip has, and its notes in time order.
fn clip(project: &Project) -> (Quarters, Vec<Note>) {
    let mut notes = project.clips[0].notes.clone();
    notes.sort_by_key(|note| (note.at, note.key));
    (project.clips[0].length, notes)
}

/// A kick on each beat of some bars.
fn kicks(bars: std::ops::Range<i64>) -> Vec<Note> {
    let beats = bars.start * 4..bars.end * 4;
    beats.map(|beat| note(beat * 4, 1, 36)).collect()
}

#[test]
fn a_bar_is_filled_with_one_note_and_then_the_next_one_begins() {
    let hat = |at| note(at, 1, 42);
    let mut project = project(4, &[hat(0)]);
    let mut selected = vec![hat(0)];
    for at in 1..16 {
        selected = again(&mut project, &selected);
        assert_eq!(selected, [hat(at)], "it goes on from the newest");
        assert_eq!(clip(&project).0, q(4, 1));
    }
    assert_eq!(again(&mut project, &selected), [hat(16)]);
    assert_eq!(clip(&project), (q(8, 1), (0..17).map(hat).collect()));
}

#[test]
fn how_long_the_notes_are_is_rounded_up_to_the_grid() {
    let short = Note {
        length: q(1, 3),
        ..note(1, 1, 60)
    };
    for (step, at) in [(q(1, 4), q(3, 4)), (q(1, 3), q(7, 12)), (q(1, 2), q(3, 4))] {
        let mut project = project(4, &[short.clone(), note(15, 1, 40)]);
        let edit = project.again(0, std::slice::from_ref(&short), step);
        project.apply(&edit.expect("there is one"));
        let copy = Note {
            at,
            ..short.clone()
        };
        assert_eq!(
            clip(&project).1,
            [short.clone(), copy, note(15, 1, 40)],
            "in steps of {step:?}"
        );
    }
}

/// The last kick is over long before the bar is, and still the next one is on the bar.
#[test]
fn whole_bars_stay_in_time() {
    let mut one = project(4, &kicks(0..1));
    let next = again(&mut one, &kicks(0..1));
    assert_eq!(next, kicks(1..2));
    assert_eq!(clip(&one), (q(8, 1), kicks(0..2)));
    assert_eq!(again(&mut one, &next), kicks(2..3));
    assert_eq!(clip(&one), (q(12, 1), kicks(0..3)));

    // The first bar of a longer clip is no different, but there is room already.
    let mut long = project(16, &kicks(0..1));
    assert_eq!(again(&mut long, &kicks(0..1)), kicks(1..2));
    assert_eq!(clip(&long), (q(16, 1), kicks(0..2)));

    // It begins late, and ends with the bar.
    let bass = |bar: i64| [2, 6, 10, 14].map(|at| note(bar * 16 + at, 2, 40)).to_vec();
    let mut late = project(4, &bass(0));
    assert_eq!(again(&mut late, &bass(0)), bass(1));

    // Two bars with a rest at the end.
    let phrase = |from: i64| vec![note(from, 6, 40), note(from + 20, 3, 43)];
    let mut two = project(8, &phrase(0));
    assert_eq!(again(&mut two, &phrase(0)), phrase(32));
    assert_eq!(clip(&two).0, q(16, 1));
}

#[test]
fn a_part_of_a_bar_goes_right_after_itself() {
    let whole = [note(0, 2, 36), note(8, 2, 38), note(12, 3, 38)];
    let mut project = project(4, &whole);
    let copies = again(&mut project, &whole[1..]);
    assert_eq!(copies, [note(15, 2, 38), note(19, 3, 38)]);
    assert_eq!(clip(&project), (q(8, 1), [&whole[..], &copies].concat()));
}

#[test]
fn a_clip_gets_as_many_bars_as_it_takes() {
    let chord = [note(8, 40, 60), note(8, 40, 64)];
    let mut four = project(12, &[&chord[..], &[note(0, 1, 36)]].concat());
    assert_eq!(
        again(&mut four, &chord),
        [note(48, 40, 60), note(48, 40, 64)]
    );
    assert_eq!(clip(&four).0, q(24, 1));
    // They are bars of the song's first time signature.
    let mut three = project(3, &[note(0, 1, 36), note(8, 4, 38)]);
    three.meters = vec![MeterChange {
        bar: 0,
        beats: 3,
        unit: 4,
    }];
    assert_eq!(again(&mut three, &[note(8, 4, 38)]), [note(12, 4, 38)]);
    assert_eq!(clip(&three).0, q(6, 1));
    // A clip that is shorter than a bar comes round sooner.
    let mut short = project(3, &[note(0, 1, 36), note(8, 1, 38)]);
    let all = clip(&short).1;
    assert_eq!(again(&mut short, &all), [note(12, 1, 36), note(20, 1, 38)]);
    assert_eq!(clip(&short).0, q(6, 1));
}

#[test]
fn a_copy_wins_over_what_it_lands_on() {
    let hard = Note {
        velocity: touch::Velocity::new(60_000),
        ..note(0, 4, 60)
    };
    let before = [hard.clone(), note(4, 4, 60), note(6, 1, 62), note(9, 4, 60)];
    let mut project = project(4, &before);
    assert_eq!(again(&mut project, &before[..1]).len(), 1);
    let copy = Note {
        at: q(1, 1),
        ..hard.clone()
    };
    assert_eq!(
        clip(&project).1,
        [hard, copy, note(6, 1, 62), note(9, 4, 60)],
        "there is only one of them"
    );
}

#[test]
fn nothing_comes_of_nothing_and_undo_takes_all_of_it_back() {
    let before = project(4, &kicks(0..1));
    assert_eq!(before.again(0, &[], q(1, 4)), None);
    assert_eq!(before.again(7, &kicks(0..1), q(1, 4)), None);
    let mut history = History::new(before.clone());
    let edit = before
        .again(0, &kicks(0..1), q(1, 4))
        .expect("there are some");
    assert_eq!(edit.name(), "Duplicate notes");
    history.edit(edit.name(), |project| project.apply(&edit));
    assert_eq!(history.now().clips[0].length, q(8, 1));
    assert!(history.undo());
    assert_eq!(history.now(), &before);
    assert!(!history.undo(), "it was one step");
}

/// Every note that a track plays in 64 beats, and on which frame.
fn played(project: &Project) -> Vec<(Occurrence, NoteEvent)> {
    let song = project.song(48_000).expect("it can be played");
    let mut performance = Performance::new(&song);
    let end = Occurrence::new(64 * 24_000);
    let played = performance.play(&song, 0, end).expect("it fits");
    played.notes
}

#[test]
fn the_arrangement_sounds_the_same_when_all_of_a_clip_comes_twice() {
    let notes = [note(1, 3, 40), note(6, 1, 43), note(9, 5, 45)];
    let mut before = project(4, &notes);
    let placed = |at, length, offset| Placement {
        rolls: None,
        id: Id::new(),
        clip: 0,
        at: q(at, 1),
        length: q(length, 1),
        offset: q(offset, 1),
        continues: false,
    };
    // As long as the clip, much longer, begun part way, and cut off by the next.
    before.tracks[0].placements = vec![
        placed(0, 4, 0),
        placed(4, 18, 0),
        placed(22, 13, 3),
        placed(40, 3, 2),
    ];
    let mut after = before.clone();
    let twice = again(&mut after, &notes);
    assert_eq!(after.clips[0].length, q(8, 1));
    assert_eq!(after.tracks, before.tracks, "nothing is moved or covered");
    assert_eq!(played(&after), played(&before));
    assert!(played(&before).len() > 40);
    // And again, from the copies on.
    again(&mut after, &twice);
    assert_eq!(after.clips[0].length, q(12, 1));
    assert_eq!(played(&after), played(&before));
}

/// What is as long as the clip was still ends where it did.
#[test]
fn a_clip_that_is_played_once_is_played_as_before() {
    let mut before = project(4, &[note(0, 1, 36), note(12, 4, 38)]);
    before.tracks[0].placements = vec![Placement {
        length: q(4, 1),
        ..Placement::default()
    }];
    let mut after = before.clone();
    assert_eq!(again(&mut after, &[note(12, 4, 38)]), [note(16, 4, 38)]);
    assert_eq!(played(&after), played(&before));
}

#[test]
fn sounds_come_back_as_often_as_they_did() {
    let cut = |sound: &Id, at: i64, length: Option<i64>| Cut {
        reading: Reading::new(*sound, 0),
        at: q(at, 1),
        length: length.map(|beats| q(beats, 1)),
        ..Cut::default()
    };
    let sounds = |cuts: &[Cut]| {
        let mut project = project(4, &kicks(0..1));
        project.clips[0].sounds = cuts.to_vec();
        again(&mut project, &kicks(0..1));
        project.clips[0].sounds.clone()
    };
    let (one, two) = (Id::new(), Id::new());
    // The next one ends it, as the end of the clip did. One that is past that was never
    // heard.
    let before = [
        cut(&one, 0, None),
        cut(&two, 3, Some(9)),
        cut(&two, 4, None),
    ];
    let expected = [
        before[0].clone(),
        before[1].clone(),
        cut(&one, 4, None),
        cut(&two, 7, Some(9)),
    ];
    assert_eq!(sounds(&before), expected);
    // Here it was silent for a beat each time.
    let expected = [cut(&one, 1, Some(3)), cut(&one, 5, Some(3))];
    assert_eq!(sounds(&[cut(&one, 1, None)]), expected);

    // If there is room for the notes, nothing happens to them.
    let mut roomy = project(8, &kicks(0..1));
    roomy.clips[0].sounds = before.to_vec();
    again(&mut roomy, &kicks(0..1));
    assert_eq!(roomy.clips[0].sounds, before);
}
