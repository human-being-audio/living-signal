use model::{Clip, ClipError, ClipId, Note, Performance, Placement, Song, SongError};
use timing::{Occurrence, Quarters, Tempo, TempoMap};

/// One tempo, at so many frames a second.
fn steady(sample_rate: u32, beats_per_minute: u32) -> TempoMap {
    let tempo = Tempo::new(sample_rate, beats_per_minute, 1).expect("a real tempo");
    TempoMap::steady(tempo).expect("a playable tempo")
}

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn note(at: Quarters, length: Quarters, key: u8) -> Note {
    Note {
        at,
        length,
        key,
        ..Note::default()
    }
}

#[test]
fn a_clip_holds_its_notes_in_time_order() {
    let late = note(q(1, 1), q(1, 1), 60);
    let early = note(q(0, 1), q(1, 1), 62);
    let clip = Clip::new(q(2, 1), vec![late, early]).unwrap();
    assert_eq!(clip.notes(), [early, late]);
    assert_eq!(clip.length(), q(2, 1));
}

#[test]
fn a_clip_refuses_notes_it_could_not_play_back() {
    let clip = |notes| Clip::new(q(2, 1), notes).unwrap_err();
    assert_eq!(
        clip(vec![note(q(-1, 8), q(1, 1), 60)]),
        ClipError::NoteOutside { note: 0 }
    );
    assert_eq!(
        clip(vec![note(q(3, 2), q(1, 1), 60)]),
        ClipError::NoteOutside { note: 0 }
    );
    assert_eq!(
        clip(vec![note(q(1, 1), q(0, 1), 60)]),
        ClipError::NoteOutside { note: 0 }
    );
    let twice = vec![note(q(0, 1), q(1, 1), 60), note(q(1, 2), q(1, 1), 60)];
    assert_eq!(clip(twice), ClipError::NotesOverlap { key: 60 });
    for length in [q(-1, 1), q(0, 1), q(1, 65)] {
        assert_eq!(Clip::new(length, vec![]), Err(ClipError::TooShort));
    }
    Clip::new(q(1, 64), vec![]).unwrap();
}

/// MIDI ends there, and so do plugins and the piano.
#[test]
fn a_clip_refuses_keys_that_there_are_not() {
    let clip = |key| Clip::new(q(2, 1), vec![note(q(0, 1), q(1, 1), key)]);
    for key in [0, 1, 126, 127] {
        assert_eq!(clip(key).unwrap().notes()[0].key, key);
    }
    for key in 128..=255 {
        assert!(clip(key).is_err(), "{key}");
    }
    assert_eq!(clip(200).unwrap_err().to_string(), "there is no key 200");
}

#[test]
fn notes_that_touch_or_differ_in_key_do_not_overlap() {
    let touching = vec![note(q(0, 1), q(1, 1), 60), note(q(1, 1), q(1, 1), 60)];
    let chord = vec![note(q(0, 1), q(2, 1), 60), note(q(0, 1), q(2, 1), 64)];
    Clip::new(q(2, 1), touching).unwrap();
    Clip::new(q(2, 1), chord).unwrap();
}

#[test]
fn a_song_refuses_placements_that_make_no_sense() {
    let song = |placements| {
        let clips = vec![Clip::new(q(2, 1), vec![]).unwrap()];
        Song::new(steady(48_000, 120), clips, vec![vec![], placements]).map(|_| ())
    };
    let good = Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(0),
        at: q(1, 1),
        length: q(3, 1),
        offset: q(1, 1),
    };
    let next = Placement {
        at: q(4, 1),
        ..good
    };
    assert_eq!(song(vec![next, good]), Ok(()), "any order will do");
    let bad = |bad| song(vec![good, bad]).unwrap_err();
    let missing = Placement {
        clip: ClipId::new(1),
        ..next
    };
    assert_eq!(
        bad(missing),
        SongError::MissingClip {
            track: 1,
            placement: 1
        }
    );
    let empty = Placement {
        length: q(0, 1),
        ..next
    };
    assert_eq!(
        bad(empty),
        SongError::BadPlacement {
            track: 1,
            placement: 1
        }
    );
    let past = Placement {
        offset: q(2, 1),
        ..next
    };
    assert_eq!(
        bad(past),
        SongError::BadPlacement {
            track: 1,
            placement: 1
        }
    );
    let before = Placement {
        offset: q(-1, 1),
        ..next
    };
    assert_eq!(
        bad(before),
        SongError::BadPlacement {
            track: 1,
            placement: 1
        }
    );
    let over = Placement {
        at: q(31, 8),
        ..next
    };
    assert_eq!(bad(over), SongError::PlacementsOverlap { track: 1 });
}

/// A file can hold any number of notes, but working on them has to end.
#[test]
fn a_clip_with_more_in_a_moment_than_any_music_is_refused() {
    let short = Quarters::from_ratio(1, 1 << 40).unwrap();
    let notes = (0..70_000).map(|index| note(short.times(index).unwrap(), short, 60));
    let clips = vec![Clip::new(q(4, 1), notes.collect()).unwrap()];
    let whole = Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(0),
        at: q(0, 1),
        length: q(8, 1),
        offset: q(0, 1),
    };
    let tempo = steady(48_000, 120);
    let song = Song::new(tempo, clips, vec![vec![whole]]).unwrap();
    let mut performance = Performance::new(&song);
    let end = |frame| Occurrence::new(frame);
    performance.play(&song, 0, end(1_024)).unwrap_err();
    assert_eq!(performance.played_to(0), end(0), "nothing counts as played");
}

#[test]
fn overlap_checks_reach_past_other_keys_and_report_the_lowest_key() {
    let notes = [
        note(q(1, 7), q(2, 7), 127),
        note(q(2, 7), q(1, 7), 56),
        note(q(1, 3), q(1, 4), 127),
        note(q(1, 2), q(2, 3), 0),
        note(q(2, 3), q(1, 7), 56),
        note(q(3, 4), q(1, 8), 0),
    ];
    let play = |notes| Clip::new(q(2, 1), notes);
    let mut supplied = notes;
    for _ in 0..supplied.len() {
        assert_eq!(
            play(supplied.to_vec()),
            Err(ClipError::NotesOverlap { key: 0 })
        );
        supplied.rotate_left(1);
    }
    assert_eq!(
        play(notes[..3].to_vec()),
        Err(ClipError::NotesOverlap { key: 127 })
    );
    let mut outside = notes.to_vec();
    outside.push(note(q(-1, 7), q(1, 7), 60));
    assert_eq!(play(outside), Err(ClipError::NoteOutside { note: 6 }));
}

#[test]
fn a_key_can_start_again_at_its_exact_end_among_other_pitches() {
    let high = note(q(1, 7), q(2, 7), 127);
    let low = note(q(1, 7), q(2, 7), 0);
    let middle = note(q(2, 7), q(3, 7), 64);
    let next = note(q(3, 7), q(1, 7), 127);
    let clip = Clip::new(q(1, 1), vec![next, high, middle, low]).unwrap();
    assert_eq!(clip.notes(), [low, high, middle, next]);
    let twice = vec![low, middle, low];
    assert_eq!(
        Clip::new(q(1, 1), twice),
        Err(ClipError::NotesOverlap { key: 0 })
    );
}

#[test]
fn four_strikes_agree_with_testing_each_pair_in_sevenths() {
    // 18 choices at each of four places, including exact ties.
    for mut word in 0..18_u32.pow(4) {
        let mut strikes = [(); 4].map(|()| {
            let code = word % 18;
            word /= 18;
            let key = [0, 60, 127][(code % 3) as usize];
            (i64::from(code / 6), key, i64::from(1 + code / 3 % 2))
        });
        let mut conflicts = vec![];
        for (i, &(at, key, length)) in strikes.iter().enumerate() {
            for &(next, other, span) in &strikes[i + 1..] {
                if key == other && at < next + span && next < at + length {
                    conflicts.push(key);
                }
            }
        }
        let written = |(at, key, length)| note(q(at, 7), q(length, 7), key);
        let result = Clip::new(q(1, 1), strikes.map(written).to_vec());
        if let Some(key) = conflicts.into_iter().min() {
            assert_eq!(result, Err(ClipError::NotesOverlap { key }));
        } else {
            strikes.sort_unstable();
            assert_eq!(result.expect("no overlaps").notes(), strikes.map(written));
        }
    }
}
