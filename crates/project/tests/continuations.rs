//! An Arrangement can show two pieces of one performance. A second start
//! at the same place still sounds twice.

use std::path::Path;

use model::{Cue, NoteEvent, Performance, Played};
use project::{Clip, Cut, Edit, Note, Placement, Project, Reading, Sound, Track};
use serde_json::{Value, json};
use timing::{Occurrence, Quarters};

const fn beat(count: u32) -> Quarters {
    Quarters::whole(count)
}

fn placed(at: u32, length: u32, offset: u32) -> Placement {
    Placement {
        at: beat(at),
        length: beat(length),
        offset: beat(offset),
        ..Placement::default()
    }
}

/// At 120 beats a minute, each quarter lasts 24,000 frames.
fn pair() -> Project {
    let note = Note {
        number: 1,
        at: beat(1),
        length: beat(2),
        key: 60,
        ..Note::default()
    };
    let clip = Clip {
        length: beat(4),
        notes: vec![note],
        ..Clip::default()
    };
    let track = Track {
        placements: vec![placed(0, 2, 0), placed(2, 2, 2)],
        ..Track::default()
    };
    Project {
        tracks: vec![track].into(),
        clips: vec![clip].into(),
        ..Project::default()
    }
}

fn on(project: &Project, track: usize) -> Played {
    let song = project.song(48_000).expect("the pieces fit");
    Performance::new(&song)
        .play(&song, track, Occurrence::new(250_000))
        .expect("the notes fit")
}

fn played(project: &Project) -> Played {
    on(project, 0)
}

fn written(project: &Project) -> Value {
    serde_json::from_str(&project.to_text()).expect("a song file")
}

fn split() -> Project {
    let mut project = pair();
    project.tracks[0].placements[1].continues = true;
    project
}

fn down(frame: i64) -> (Occurrence, NoteEvent) {
    (Occurrence::new(frame), NoteEvent::on(60))
}

fn up(frame: i64) -> (Occurrence, NoteEvent) {
    (Occurrence::new(frame), NoteEvent::off(60))
}

#[test]
fn a_held_note_keeps_sounding_through_a_split_and_through_a_save() {
    let project = split();
    let expected = [down(24_000), up(72_000)];
    assert_eq!(played(&project).notes, expected);
    let text = written(&project);
    assert_eq!(text["version"], 4);
    assert_eq!(text.get("needs"), None);
    let pieces = &text["tracks"][0]["placements"];
    assert_eq!(pieces[0].get("continues"), None);
    assert_eq!(pieces[1]["continues"], true);
    let again = Project::from_text(&text.to_string()).unwrap();
    assert_eq!(played(&again).notes, expected);
    let placements = &again.tracks[0].placements;
    assert_eq!(placements.len(), 2);
    assert_ne!(placements[0].id, placements[1].id);
    assert_ne!(placements[1], pair().tracks[0].placements[1]);
    let before = &project.tracks[0].placements;
    assert_eq!(placements[0].id, before[0].id);
    assert_eq!(placements[1].id, before[1].id);
}

#[test]
fn two_starts_at_one_place_are_still_two_starts() {
    let text = written(&pair());
    assert_eq!(text.get("needs"), None);
    assert_eq!(text["tracks"][0]["placements"][1].get("continues"), None);
    let old = Project::from_text(&text.to_string()).unwrap();
    assert_eq!(
        played(&old).notes,
        [down(24_000), up(48_000), down(48_000), up(72_000)]
    );
    assert_eq!(written(&old), text);
}

#[test]
fn a_continuation_follows_the_phase_after_a_repeat_even_if_listed_first() {
    let mut project = split();
    let pieces = &mut project.tracks[0].placements;
    // Starting three beats into the clip leaves one before it comes back.
    // The key sounds from beat 2 to beat 4, across the cut at beat 3.
    pieces[0].offset = beat(3);
    pieces[0].length = beat(3);
    pieces[1].at = beat(3);
    pieces.swap(0, 1);
    assert_eq!(played(&project).notes, [down(48_000), up(96_000)]);
    assert_eq!(project.tracks[0].placements[0].at, beat(3));
}

#[test]
fn a_different_offset_time_or_clip_begins_again() {
    let mut moved = split();
    moved.tracks[0].placements[1].offset = beat(1);
    assert_eq!(
        played(&moved).notes,
        [down(24_000), up(48_000), down(48_000), up(96_000)]
    );
    let mut later = split();
    later.tracks[0].placements[1].at = beat(3);
    assert_eq!(
        played(&later).notes,
        [down(24_000), up(48_000), down(72_000), up(96_000)]
    );
    let mut other = split();
    let mut copy = other.clips[0].clone();
    copy.id = project::Id::new();
    other.clips.push(copy);
    other.tracks[0].placements[1].clip = 1;
    assert_eq!(
        played(&other).notes,
        [down(24_000), up(48_000), down(48_000), up(72_000)]
    );
}

#[test]
fn one_sound_begins_once_whether_the_key_is_held_or_played_again() {
    for mut project in [pair(), split()] {
        let sound = Sound::new(Path::new("Room.wav"), "ab".repeat(32), (48_000, 120_000, 2));
        let id = sound.id;
        project.sounds.push(sound);
        project.clips[0].sounds.push(Cut {
            reading: Reading::new(id, 0),
            ..Cut::default()
        });
        let first = Cue::Sound {
            sound: id.get(),
            at: 0,
            begins: true,
        };
        let again = Project::from_text(&project.to_text()).unwrap();
        assert_eq!(
            played(&again).sounds,
            [
                (Occurrence::new(0), first),
                (Occurrence::new(96_000), Cue::Silence)
            ]
        );
    }
}

#[test]
fn joining_cannot_make_a_bad_piece_playable_or_a_good_one_invalid() {
    let mut project = split();
    project.tracks[0].placements[1].length = beat(0);
    project
        .song(48_000)
        .expect_err("a placement with no length");
    let mut project = split();
    project.tracks[0].placements[1].offset = beat(6);
    project
        .song(48_000)
        .expect_err("the offset exceeds the clip length");

    // Each piece ends on a representable beat. Adding the lengths would
    // multiply denominators of 2^60 and 2^80.
    let mut project = split();
    let d = 1_i128 << 60;
    let pieces = &mut project.tracks[0].placements;
    pieces[0].at = Quarters::from_ratio(1, d).unwrap();
    pieces[0].length = Quarters::from_ratio(d - 1, d).unwrap();
    pieces[1].at = beat(1);
    pieces[1].offset = pieces[0].length;
    pieces[1].length = Quarters::from_ratio(1, 1_i128 << 80).unwrap();
    let song = project.song(48_000).unwrap();
    assert_eq!(song.track(0).len(), 2);
}

#[test]
fn capturing_an_unchanged_track_keeps_its_editable_pieces() {
    let project = split();
    let song = project.song(48_000).unwrap();
    assert_eq!(song.track(0).len(), 1);
    let captured = Performance::new(&song).capture(&song, beat(4)).unwrap();
    let taken = project.with_take(&captured);
    let before = &project.tracks[0].placements;
    let after = &taken.tracks[0].placements;
    assert_eq!(after, before);
    assert_eq!(after[0].id, before[0].id);
    assert_eq!(after[1].id, before[1].id);
    assert_eq!(played(&taken).notes, [down(24_000), up(72_000)]);
}

#[test]
fn the_key_stays_down_through_several_fractional_cuts_and_block_boundaries() {
    let third = |n| Quarters::new(n, 3).unwrap();
    let mut project = split();
    let pieces = &mut project.tracks[0].placements;
    pieces[0].length = third(4);
    pieces[1].at = third(4);
    pieces[1].length = third(4);
    pieces[1].offset = third(4);
    pieces.push(Placement {
        at: third(8),
        offset: third(8),
        length: third(4),
        continues: true,
        ..Placement::default()
    });
    let song = project.song(48_000).unwrap();
    let mut performance = Performance::new(&song);
    let mut block = |until| {
        performance
            .play(&song, 0, Occurrence::new(until))
            .unwrap()
            .notes
    };
    assert_eq!(block(32_000), [down(24_000)]);
    assert_eq!(block(64_000), []);
    assert_eq!(block(96_000), [up(72_000)]);
}

#[test]
fn a_captured_restart_replaces_the_continuation() {
    let project = split();
    let mut restarted = project.clone();
    restarted.tracks[0].placements[1].continues = false;
    let taken = project.with_take(&restarted.song(48_000).unwrap());
    assert_eq!(
        played(&taken).notes,
        [down(24_000), up(48_000), down(48_000), up(72_000)]
    );
    assert_eq!(written(&taken).get("needs"), None);
}

#[test]
fn either_half_can_move_to_another_track_or_be_deleted_on_its_own() {
    let left = [down(24_000), up(48_000)];
    let right = [down(48_000), up(72_000)];
    for (piece, kept, moved) in [(0, right, left), (1, left, right)] {
        let mut project = split();
        project.tracks.push(Track::default());
        let half = project.tracks[0].placements[piece];
        let mut deleted = project.clone();
        deleted.apply(&Edit::Place {
            remove: vec![(0, half)],
            add: vec![],
        });
        assert_eq!(played(&deleted).notes, kept);

        project.apply(&Edit::Place {
            remove: vec![(0, half)],
            add: vec![(1, half)],
        });
        let again = Project::from_text(&project.to_text()).unwrap();
        assert_eq!(on(&again, 0).notes, kept);
        assert_eq!(on(&again, 1).notes, moved);
    }
}

/// Compare literal file parts as Placement equality leaves out identity.
#[test]
fn capturing_a_later_launch_keeps_the_earlier_split_and_both_pieces_of_file_data() {
    use model::{Action, ClipId, Scene};
    let mut original = written(&split());
    original["tracks"][0]["placements"][0]["extra"] = json!("first");
    original["tracks"][0]["placements"][1]["extra"] = json!("second");
    let project = Project::from_text(&original.to_string()).unwrap();
    let song = project.song(48_000).unwrap();
    let mut performance = Performance::new(&song);
    let play = Scene(vec![Action::Launch(ClipId::new(0))]);
    performance.commit(&song, &play, beat(8)).unwrap();
    let take = performance.capture(&song, beat(12)).unwrap();
    let captured = project.with_take(&take);
    let saved = written(&captured);
    let before = &original["tracks"][0]["placements"];
    let after = &saved["tracks"][0]["placements"];
    assert_eq!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
    assert_eq!(captured.tracks[0].placements.len(), 3);
    assert_eq!(captured.tracks[0].placements[2].at, beat(8));
}

#[test]
fn capture_keeps_an_unchanged_run_even_if_an_earlier_one_restarts() {
    let mut project = split();
    let mut later = project.tracks[0].placements.clone();
    for p in &mut later {
        p.at = p.at.plus(beat(8)).unwrap();
        p.id = project::Id::new();
    }
    project.tracks[0].placements.extend_from_slice(&later);
    project.tracks[0].placements.reverse();
    let mut heard = project.clone();
    heard.tracks[0].placements[2].continues = false;
    let captured = project.with_take(&heard.song(48_000).unwrap());
    let pieces = &captured.tracks[0].placements;
    assert_eq!(pieces.len(), 4);
    assert!(!pieces[1].continues);
    assert_eq!(pieces[2].id, later[0].id);
    assert_eq!(pieces[3].id, later[1].id);
    assert!(pieces[3].continues);
    assert_eq!(
        captured.song(48_000).unwrap().track(0),
        heard.song(48_000).unwrap().track(0)
    );
}

#[test]
fn a_take_can_fill_a_gap_before_a_formerly_detached_right_half() {
    let mut song = split();
    let left = song.tracks[0].placements.remove(0);
    let right = song.tracks[0].placements[0];
    let mut intended = song.clone();
    intended.tracks[0].placements.insert(0, left);
    intended.tracks[0].placements[1].continues = false;
    let take = intended.song(48_000).unwrap();
    let kept = song.with_take(&take);
    assert_eq!(kept.tracks[0].placements[1].id, right.id);
    assert!(!kept.tracks[0].placements[1].continues);
    assert_eq!(
        played(&kept).notes,
        [down(24_000), up(48_000), down(48_000), up(72_000)]
    );
}

#[test]
fn ending_inside_a_run_keeps_the_first_split_and_trims_only_the_last_piece() {
    let original = split();
    let mut shorter = original.clone();
    shorter.tracks[0].placements[1].length = beat(1);
    let take = shorter.song(48_000).unwrap();
    let kept = original.with_take(&take);
    assert_eq!(kept.tracks[0].placements, shorter.tracks[0].placements);
    for (p, old) in kept.tracks[0]
        .placements
        .iter()
        .zip(&original.tracks[0].placements)
    {
        assert_eq!(p.id, old.id);
    }
    assert_eq!(kept.song(48_000).unwrap().track(0), take.track(0));
}

/// At 120 BPM a twelfth of a quarter is 2,000 frames. The two note
/// attacks are independent of the cut unless it asks for a restart.
#[test]
fn a_later_launch_keeps_every_split_at_twelfths_over_two_turns() {
    use model::{Action, ClipId, Scene};
    use project::Phrase;
    let mut source = pair();
    let full = placed(0, 8, 0);
    source.tracks[0].placements = vec![full];
    let sound = Sound::new(Path::new("Room.wav"), "33".repeat(32), (48_000, 480_000, 1));
    let id = sound.id;
    source.sounds.push(sound);
    source.clips[0].sounds.push(Cut {
        reading: Reading::new(id, 0),
        ..Cut::default()
    });
    for n in 1..96 {
        let edit = source
            .phrase(
                &[(0, full)],
                Phrase::Split {
                    at: Quarters::new(n, 12).unwrap(),
                },
            )
            .unwrap();
        let mut p = source.clone();
        p.apply(&edit);
        for continues in [true, false] {
            if !continues {
                p.tracks[0].placements[1].continues = false;
            }
            let read = Project::from_text(&p.to_text()).unwrap();
            let song = read.song(48_000).unwrap();
            let mut performance = Performance::new(&song);
            let play = Scene(vec![Action::Launch(ClipId::new(0))]);
            performance.commit(&song, &play, beat(12)).unwrap();
            let take = performance.capture(&song, beat(16)).unwrap();
            let written = read.with_take(&take);
            assert_eq!(written.tracks[0].placements.len(), 3);
            for (piece, old) in written.tracks[0]
                .placements
                .iter()
                .zip(&read.tracks[0].placements)
            {
                assert_eq!(piece.id, old.id);
                assert_eq!(piece, old);
            }
            let result = played(&written);
            let cue = Cue::Sound {
                sound: id.get(),
                at: 0,
                begins: true,
            };
            assert_eq!(
                result.sounds,
                [
                    (Occurrence::new(0), cue),
                    (Occurrence::new(96_000), cue),
                    (Occurrence::new(192_000), Cue::Silence)
                ],
                "n={n} continues={continues}"
            );
            let mut expected = vec![];
            for start in [24_000, 120_000] {
                let cut = 2_000 * n;
                expected.push(down(start));
                if !continues && start < cut && cut < start + 48_000 {
                    expected.push(up(cut));
                    expected.push(down(cut));
                }
                expected.push(up(start + 48_000));
            }
            assert_eq!(result.notes, expected, "n={n} continues={continues}");
        }
    }
}
