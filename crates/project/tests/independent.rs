//! One Arrangement occurrence can leave its source without losing the performance.
use std::path::Path;

use model::{Cue, NoteEvent, Performance};
use project::{Clip, Cut, Exact, Id, Note, Placement, Project, Reading, Row, Slot, Sound, Track};
use serde_json::json;
use timing::{Occurrence, Quarters};

const fn beat(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn piece(at: u32, length: u32, offset: u32) -> Placement {
    Placement {
        at: beat(at),
        length: beat(length),
        offset: beat(offset),
        continues: offset != 0,
        ..Placement::default()
    }
}

fn linked() -> Project {
    let sound = Sound::new(Path::new("Lead.wav"), "ab".repeat(32), (48_000, 240_000, 2));
    let mut cut = Cut {
        reading: Reading::new(sound.id, 7),
        ..Cut::default()
    };
    cut.unknown.insert("session".into(), json!([42]));
    let note = Note {
        key: 60,
        at: beat(1),
        length: beat(2),
        extra: project::NoteExtra::with_fields(
            [("touch".into(), json!([2, 4]))].into_iter().collect(),
        ),
        ..Note::default()
    };
    let mut clip = Clip {
        name: "Lead".into(),
        length: beat(4),
        notes: vec![note],
        sounds: vec![cut],
        ..Clip::default()
    };
    clip.unknown.insert("maker".into(), json!("Alice"));
    let track = |placements| Track {
        placements,
        ..Track::default()
    };
    let row = Row {
        slots: vec![Slot::Clip(0), Slot::Empty],
        ..Row::default()
    };
    Project {
        tracks: vec![
            track(vec![piece(2, 2, 2), piece(0, 2, 0), piece(4, 4, 0)]),
            track(vec![piece(0, 8, 0)]),
        ]
        .into(),
        clips: vec![clip].into(),
        sounds: vec![sound].into(),
        scenes: vec![row].into(),
        ..Project::default()
    }
}

fn selection(p: &Project) -> Vec<(usize, Placement)> {
    let places = &p.tracks[0].placements;
    vec![
        (1, p.tracks[1].placements[0]),
        (0, places[0]),
        (0, places[1]),
    ]
}

#[test]
fn one_copy_per_occurrence_keeps_the_file_and_joins_a_split_in_either_order() {
    let mut song = linked();
    let before = song.clone();
    let edit = song.make_independent(&selection(&song)).unwrap();
    song.apply(&edit);
    assert_eq!(song.scenes, before.scenes);
    assert_eq!(song.clips.len(), 3);
    assert_eq!(song.clips[0], before.clips[0]);
    assert_eq!(song.sounds, before.sounds);
    let placed = &song.tracks[0].placements;
    let a = placed[0].clip;
    let b = song.tracks[1].placements[0].clip;
    assert_eq!(placed[1].clip, a);
    assert_eq!(placed[2].clip, 0);
    assert_ne!(a, b);
    assert_ne!(song.clips[a as usize].id, song.clips[b as usize].id);
    for (track, old) in selection(&before) {
        let index = if track == 0 { a } else { b };
        let current = song.tracks[track]
            .placements
            .iter()
            .find(|p| p.id == old.id)
            .unwrap();
        assert_eq!(*current, Placement { clip: index, ..old });
        let copy = &song.clips[index as usize];
        assert_ne!(copy.id, before.clips[0].id);
        assert_eq!(
            *copy,
            Clip {
                id: copy.id,
                ..before.clips[0].clone()
            }
        );
    }
    song.make_independent(&selection(&song))
        .expect_err("each run is already separate");
    let again = Project::from_text(&song.to_text()).unwrap();
    let music = again.song(48_000).unwrap();
    let take = Performance::new(&music)
        .play(&music, 0, Occurrence::new(210_000))
        .unwrap();
    let on = NoteEvent::on(60);
    let off = NoteEvent::off(60);
    assert_eq!(
        take.notes,
        [
            (Occurrence::new(24_000), on),
            (Occurrence::new(72_000), off),
            (Occurrence::new(120_000), on),
            (Occurrence::new(168_000), off)
        ]
    );
    let start = Cue::Sound {
        sound: before.sounds[0].id.get(),
        at: 7,
        begins: true,
    };
    assert_eq!(
        take.sounds,
        [
            (Occurrence::new(0), start),
            (Occurrence::new(96_000), start),
            (Occurrence::new(192_000), Cue::Silence)
        ]
    );
    song.clips[a as usize].notes.clear();
    song.clips[a as usize].sounds[0].reading.from = Exact::whole(17);
    for index in [0, b as usize] {
        assert_eq!(song.clips[index].notes.len(), 1);
        assert_eq!(song.clips[index].sounds[0].reading.from, Exact::whole(7));
    }
}

#[test]
fn do_not_restrike_a_held_note_or_disallow_a_split_between_notes() {
    let mut song = linked();
    for &p in &song.tracks[0].placements[..2] {
        let reason = song.make_independent(&[(0, p)]).unwrap_err();
        assert!(reason.contains("held note"), "{reason}");
    }
    song.clips[0].notes[0].length = beat(1);
    let p = song.tracks[0].placements[0];
    let edit = song.make_independent(&[(0, p)]).unwrap();
    song.apply(&edit);
    assert_eq!(song.tracks[0].placements[1].clip, 0);
    assert_eq!(song.tracks[0].placements[0].clip, 1);
    let played = song.song(48_000).unwrap();
    let take = Performance::new(&played)
        .play(&played, 0, Occurrence::new(95_000))
        .unwrap();
    assert_eq!(
        take.notes,
        [
            (Occurrence::new(24_000), NoteEvent::on(60)),
            (Occurrence::new(48_000), NoteEvent::off(60))
        ]
    );
    assert_eq!(take.sounds.len(), 1);
}

#[test]
fn launcher_links_count_and_a_change_between_planning_and_commit_cannot_overwrite_music() {
    let mut song = linked();
    song.tracks[0].placements.clear();
    let selected = [(1, song.tracks[1].placements[0])];
    let edit = song.make_independent(&selected).unwrap();
    for change in 0..3 {
        let mut changed = song.clone();
        match change {
            0 => changed.clips[0].notes[0].key = 70,
            1 => changed.tracks[1].placements[0].id = Id::new(),
            _ => changed.tracks[1].id = Id::new(),
        }
        let before = changed.clone();
        changed.apply(&edit);
        assert_eq!(changed, before);
    }
    song.apply(&edit);
    assert_eq!(song.tracks[1].placements[0].clip, 1);
    assert_eq!(song.scenes[0].slots[0], Slot::Clip(0));
    song.make_independent(&selected)
        .expect_err("the selection is stale");
}

#[test]
fn extra_fields_count_toward_one_limit_across_all_the_copies() {
    let mut song = linked();
    song.clips[0]
        .unknown
        .insert("huge".into(), json!(vec![0; 2048]));
    song.tracks[0].placements = (0..130).map(|i| piece(4 * i, 4, 0)).collect();
    let selected = song.tracks[0]
        .placements
        .iter()
        .map(|p| (0, *p))
        .collect::<Vec<_>>();
    song.make_independent(&selected)
        .expect_err("all the copies together exceed the limit");
    song.make_independent(&selected[..2])
        .expect("two copies fit");
}

#[test]
fn every_selection_of_eight_joined_halves_keeps_the_two_events_and_one_cue_or_is_refused() {
    let mut original = linked();
    original.tracks[0].placements = (0..8)
        .map(|i| {
            let at = Quarters::new(i, 2).unwrap();
            Placement {
                at,
                length: Quarters::new(1, 2).unwrap(),
                offset: at,
                continues: i > 0,
                ..Placement::default()
            }
        })
        .collect();
    let start = Cue::Sound {
        sound: original.sounds[0].id.get(),
        at: 7,
        begins: true,
    };
    for mask in 1..=255_u32 {
        let mut song = original.clone();
        let all = &song.tracks[0].placements;
        let selected: Vec<_> = all
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, &p)| (0, p))
            .collect();
        let plan = song.make_independent(&selected);
        // Halves two through five sound middle C. Include all four, or none.
        let held = mask & 0b0011_1100;
        if !matches!(held, 0 | 0b0011_1100) {
            assert!(plan.unwrap_err().contains("held note"));
            continue;
        }
        song.apply(&plan.unwrap());
        let model = song.song(48_000).unwrap();
        let take = Performance::new(&model)
            .play(&model, 0, Occurrence::new(116_000))
            .unwrap();
        assert_eq!(
            take.notes,
            [
                (Occurrence::new(24_000), NoteEvent::on(60)),
                (Occurrence::new(72_000), NoteEvent::off(60))
            ]
        );
        assert_eq!(
            take.sounds,
            [
                (Occurrence::new(0), start),
                (Occurrence::new(96_000), Cue::Silence)
            ]
        );
    }
}
