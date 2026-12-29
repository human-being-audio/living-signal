//! A copy of a song costs next to nothing, because every part is shared until it
//! is changed. Undo keeps two hundred copies.

use std::ptr;

use model::ClipId;
use project::{Clip, Edit, History, List, Note, Project, Row, Track, What};
use timing::Quarters;

fn note(key: u8) -> Note {
    Note {
        at: Quarters::ZERO,
        length: Quarters::whole(1),
        key,
        ..Note::default()
    }
}

fn song() -> Project {
    let clip = |key| Clip {
        length: Quarters::whole(4),
        notes: vec![note(key)],
        ..Clip::default()
    };
    let mut song = Project {
        clips: (0..5).map(clip).collect(),
        tracks: (0..5).map(|_| Track::default()).collect(),
        scenes: (0..5).map(|_| Row::default()).collect(),
        ..Project::default()
    };
    for (track, clip) in [(0, 0), (1, 1)] {
        let at = Quarters::ZERO;
        song.apply(&Edit::NewClipAt { track, at });
        song.tracks[track].placements[0].clip = clip;
    }
    song
}

/// Which parts of two lists are the very same ones in memory.
fn shared<T: project::Part>(a: &List<T>, b: &List<T>) -> String {
    let same = |(a, b): (&T, &T)| if ptr::eq(a, b) { 'x' } else { '.' };
    a.iter().zip(b).map(same).collect()
}

#[test]
fn an_edit_copies_what_it_changes_and_nothing_else() {
    let mut history = History::new(song());
    let third = history.now().tracks[2].id;
    let volume = Edit::set(third, What::VOLUME, -3.0);
    let notes = Edit::Notes {
        clip: 3,
        remove: vec![1],
        add: vec![note(60)],
    };
    let name = Edit::Name {
        what: project::Named::Scene(1),
        name: "Drop".into(),
    };
    for (edit, tracks, clips, scenes) in [
        (volume, "xx.xx", "xxxxxxx", "xxxxx"),
        (notes, "xxxxx", "xxx.xxx", "xxxxx"),
        (name, "xxxxx", "xxxxxxx", "x.xxx"),
    ] {
        let before = history.now().clone();
        history.edit(edit.name(), |project| project.apply(&edit));
        let after = history.now();
        assert_ne!(after, &before, "{edit:?}");
        assert_eq!(shared(&before.tracks, &after.tracks), tracks, "{edit:?}");
        assert_eq!(shared(&before.clips, &after.clips), clips, "{edit:?}");
        assert_eq!(shared(&before.scenes, &after.scenes), scenes, "{edit:?}");
    }
}

#[test]
fn what_a_clip_plays_is_worked_out_once() {
    let mut song = song();
    let played = |song: &Project| -> Vec<*const model::Note> {
        let song = song.song(48_000).expect("it plays");
        let clips = (0..5).map(|clip| song.clip(ClipId::new(clip)).expect("it is there"));
        clips.map(|clip| clip.notes().as_ptr()).collect()
    };
    let before = played(&song);
    assert_eq!(played(&song), before);
    let copy = song.clone();
    song.clips[3].notes[0].key = 60;
    let after = played(&song);
    let same: Vec<_> = before.iter().zip(&after).map(|(a, b)| a == b).collect();
    assert_eq!(same, [true, true, true, false, true]);
    // It is never what the clip was before.
    let key = |song: &Project| {
        let song = song.song(44_100).expect("it plays");
        song.clip(ClipId::new(3)).expect("it is there").notes()[0].key
    };
    assert_eq!((key(&song), key(&copy)), (60, 3));
    song.clips.iter_mut().for_each(|clip| clip.notes.clear());
    assert_eq!(song.song(48_000).unwrap().clips()[0].notes(), []);
}

#[test]
fn a_list_is_like_any_other() {
    let row = |name: &str| Row {
        name: name.into(),
        ..Row::default()
    };
    let mut list: List<Row> = vec![row("a"), row("c")].into();
    let copy = list.clone();
    list.insert(1, row("b"));
    list.push(row("d"));
    let names = |list: &List<Row>| -> String { list.iter().map(|row| &*row.name).collect() };
    assert_eq!((names(&list), list.len()), ("abcd".into(), 4));
    assert_eq!(list.remove(0).name, "a");
    assert_eq!(list.pop().unwrap().name, "d");
    assert_eq!((names(&list), names(&copy)), ("bc".into(), "ac".into()));
    assert_eq!(list.last().unwrap().name, "c");
    assert!(list.get(2).is_none() && list.get_mut(2).is_none());
    list.get_mut(1).unwrap().name = "x".into();
    assert_eq!((names(&list), names(&copy)), ("bx".into(), "ac".into()));
    assert_ne!(list, copy);
    assert_eq!(copy, copy.clone());
    assert!(!list.is_empty() && List::<Row>::default().is_empty());
}

#[test]
fn holding_one_clip_for_a_later_drawing_keeps_only_that_version() {
    let mut song = song();
    let other = ptr::from_ref(&song.clips[1]);
    let old = song.clips.hold(3).unwrap();
    assert!(song.clips.hold(usize::MAX).is_none());
    assert_eq!(ptr::from_ref(&*old), ptr::from_ref(&song.clips[3]));
    song.clips[1].notes[0].key = 60;
    assert_eq!(other, ptr::from_ref(&song.clips[1]));
    song.clips[3].notes[0].key = 71;
    assert_ne!(ptr::from_ref(&*old), ptr::from_ref(&song.clips[3]));
    drop(song);
    assert_eq!(old.notes[0].key, 3);
}
