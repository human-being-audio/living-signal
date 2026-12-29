//! Length edits on accepted songs whose beats need more than 64 bits.

use std::collections::HashMap;

use model::{Performance, Played};
use project::{Clip, Edit, Note, Placement, Project, Reading, Track};
use timing::{Occurrence, Quarters};

const D: i128 = (1 << 65) + 1;

fn q(top: i128, bottom: i128) -> Quarters {
    Quarters::from_ratio(top, bottom).expect("a valid test fraction")
}

fn song(at: Quarters, offset: Quarters) -> Project {
    let note = Note {
        at,
        length: Quarters::whole(1),
        key: 60,
        ..Note::default()
    };
    let clip = Clip {
        length: Quarters::whole(4),
        notes: vec![note],
        ..Clip::default()
    };
    let track = |offset| Track {
        placements: vec![Placement {
            length: Quarters::whole(4),
            offset,
            ..Placement::default()
        }],
        ..Track::default()
    };
    let project = Project {
        tracks: vec![track(Quarters::whole(3)), track(offset)].into(),
        clips: vec![clip].into(),
        ..Project::default()
    };
    Project::from_text(&project.to_text()).expect("a playable project")
}

fn play(project: &Project, size: usize) -> Played {
    let song = project
        .song(48_000)
        .expect("it is valid at the desktop rate");
    let mut performance = Performance::new(&song);
    let mut bar = Played {
        notes: Vec::new(),
        sounds: Vec::new(),
    };
    for first in (0..96_001).step_by(size) {
        let end = first + i64::try_from(size).expect("a block");
        let block = performance
            .play(&song, 1, Occurrence::new(end.min(96_001)))
            .expect("every block can be played");
        bar.notes.extend(block.notes);
        bar.sounds.extend(block.sounds);
    }
    bar
}

const BLOCKS: [usize; 7] = [32, 64, 128, 256, 512, 1_024, 96_001];

fn check_keys(project: &Project, expected: &[i64]) {
    for size in BLOCKS {
        let frames = play(project, size)
            .notes
            .into_iter()
            .map(|(frame, _)| frame.get());
        assert_eq!(frames.collect::<Vec<_>>(), expected, "block {size}");
    }
}

#[test]
fn adding_a_bar_preserves_a_note_one_fraction_after_the_downbeat() {
    let mut project = song(q(1, D), Quarters::ZERO);
    let original = project.clips[0].notes.clone();
    check_keys(&project, &[1, 24_001]);
    project.apply(&Edit::Length {
        clip: 0,
        length: Quarters::whole(8),
    });
    let reopened = Project::from_text(&project.to_text()).unwrap();
    assert_eq!(reopened.clips[0].length, Quarters::whole(8));
    assert_eq!(reopened.clips[0].notes, original);
    check_keys(&reopened, &[1, 24_001]);
}

#[test]
fn shortening_wraps_each_placement_to_its_own_exact_start() {
    let mut project = song(q(3, 4), q(3 * D + 1, 2 * D));
    let length = q(D + 1, D);
    project.apply(&Edit::Length { clip: 0, length });
    let reopened = Project::from_text(&project.to_text()).unwrap();
    assert_eq!(reopened.clips[0].length, length);
    assert_eq!(reopened.clips[0].notes[0].length, q(D + 4, 4 * D));
    assert_eq!(reopened.tracks[0].placements[0].offset, q(D - 2, D));
    assert_eq!(reopened.tracks[1].placements[0].offset, q(D - 1, 2 * D));
    check_keys(
        &reopened,
        &[
            6_001, 12_001, 30_001, 36_001, 54_001, 60_001, 78_001, 84_001,
        ],
    );
}

#[test]
fn if_one_wrapped_offset_would_not_fit_nothing_is_cut_or_moved() {
    let mut project = song(q(3, 4), q(3 * D + 1, 2 * D));
    let before = project.clone();
    // D and D - 2 have no common factor. Their product needs 131 bits.
    project.apply(&Edit::Length {
        clip: 0,
        length: q(D - 1, D - 2),
    });
    assert_eq!(project, before);
}

#[test]
fn if_a_shorter_note_would_not_fit_no_notes_or_placements_change() {
    let mut project = song(q(1, D), Quarters::ZERO);
    let before = project.clone();
    project.apply(&Edit::Length {
        clip: 0,
        length: q(D - 3, D - 2),
    });
    assert_eq!(project, before);
}

#[test]
fn a_collision_too_precise_to_store_refuses_the_complete_note_edit() {
    let mut project = song(q(1, D), Quarters::ZERO);
    let before = project.clone();
    let add = vec![
        Note {
            at: Quarters::ZERO,
            length: Quarters::whole(1),
            key: 70,
            ..Note::default()
        },
        Note {
            at: q(1, D - 2),
            length: Quarters::whole(1),
            key: 60,
            ..Note::default()
        },
    ];
    project.apply(&Edit::Notes {
        clip: 0,
        remove: vec![],
        add: add.clone(),
    });
    assert_eq!(project, before);
    project.apply(&Edit::Repeat {
        clip: 0,
        length: Quarters::whole(8),
        add,
    });
    assert_eq!(project, before);
}

#[test]
fn a_capture_cannot_restart_a_placement_in_a_clip_shortened_since_the_take() {
    let mut project = song(q(3, 4), q(3 * D + 1, 2 * D));
    let original = project.song(48_000).unwrap();
    let take = Performance::new(&original)
        .take(&original, Quarters::whole(4))
        .unwrap();
    // Shorten while the second track has no placement. Capture would bring
    // its old offset back against a new source length.
    project.tracks[1].placements.clear();
    project.apply(&Edit::Length {
        clip: 0,
        length: q(D - 1, D - 2),
    });
    assert_eq!(project.clips[0].length, q(D - 1, D - 2));
    project
        .try_with_recorded(&take, &HashMap::new())
        .expect_err("the old offset does not fit the new cycle");
    assert_eq!(project.with_take(&take), project);
}

#[test]
fn after_shortening_a_sound_takes_its_turns_on_the_same_frames_as_the_notes() {
    use model::Cue;
    use project::{Cut, Sound};
    use std::path::Path;
    let mut project = song(q(3, 4), q(3 * D + 1, 2 * D));
    project.clips[0].notes.clear();
    let sound = Sound::new(Path::new("Room.wav"), "77".repeat(32), (48_000, 120_000, 2));
    let id = sound.id;
    project.sounds.push(sound);
    project.clips[0].sounds.push(Cut {
        reading: Reading::new(id, 0),
        ..Cut::default()
    });
    project.apply(&Edit::Length {
        clip: 0,
        length: q(D + 1, D),
    });
    let stored = Project::from_text(&project.to_text()).unwrap();
    let start = Cue::Sound {
        sound: id.get(),
        at: 0,
        begins: true,
    };
    let skipped = Cue::Sound {
        sound: id.get(),
        at: 11_999,
        begins: false,
    };
    for size in BLOCKS {
        assert_eq!(
            play(&stored, size).sounds,
            [
                (Occurrence::new(0), skipped),
                (Occurrence::new(12_001), start),
                (Occurrence::new(36_001), start),
                (Occurrence::new(60_001), start),
                (Occurrence::new(84_001), start),
                (Occurrence::new(96_000), Cue::Silence),
            ],
            "block {size}"
        );
    }
}

#[test]
fn a_shortened_note_must_still_pass_the_song_readers_end_check() {
    let mut project = song(q(1, D), Quarters::ZERO);
    let before = project.clone();
    // The difference fits, but adding it back to the start would
    // multiply two denominators of D in the song reader.
    project.apply(&Edit::Length {
        clip: 0,
        length: Quarters::whole(1),
    });
    assert_eq!(project, before);
}

#[test]
fn common_units_wrap_the_same_way_as_counting_turns() {
    use timing::OutOfRange;
    // The offset is in half units. One cycle is always a whole number of units.
    // The independent answer counts the cycles from the chosen starting turn.
    for bits in 64..=96 {
        let unit = (1_i128 << bits) + 1;
        for length in [unit - 1, unit, unit + 1] {
            for count in -10..=10 {
                for left in [0, 1, unit - 1, unit + 3, 2 * length - 1] {
                    let at = q(count * 2 * length + left, 2 * unit);
                    assert_eq!(
                        model::Clip::wrap(at, q(length, unit)),
                        Ok(q(left, 2 * unit))
                    );
                }
            }
        }
    }
    for length in [Quarters::ZERO, q(-1, 1)] {
        assert_eq!(model::Clip::wrap(Quarters::ZERO, length), Err(OutOfRange));
    }
}
