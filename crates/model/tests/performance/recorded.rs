//! Sound that came in while the song played. 48 frames are a beat, and a bar has four.

use model::{Clip, ClipId, Cut, NoteEvent, Performance, Placement, Song};
use timing::{Latency, Loop, Occurrence, Quarters};

use crate::{KICK, loops::even_song, placed, q};

const TAPE: u64 = 77;

const fn frame(frame: i64) -> Occurrence {
    Occurrence::new(frame)
}

const fn beats(beats: u32) -> Quarters {
    Quarters::whole(beats)
}

/// A clip that is all recording, with this frame of the song at its beginning.
const fn recording(from: i64) -> Cut {
    Cut {
        sound: TAPE,
        from,
        window: None,
        follow: None,
        crossfade: None,
        at: Quarters::ZERO,
        length: None,
        offset: Quarters::ZERO,
    }
}

/// What a track has where, with the pieces of sound in it.
fn sounds(song: &Song, track: usize) -> Vec<(Quarters, Quarters, Vec<Cut>)> {
    let of = |placed: &Placement| {
        let clip = song.clip(placed.clip).expect("it is there");
        assert_eq!(placed.offset, Quarters::ZERO);
        assert!(clip.length() >= placed.length, "it would begin again");
        (placed.at, placed.length, clip.cuts().to_vec())
    };
    song.track(track).iter().map(of).collect()
}

#[test]
fn what_was_recorded_becomes_a_clip_of_whole_bars() {
    let song = even_song(vec![vec![], vec![placed(KICK, 0, 8)]]);
    let mut performance = Performance::new(&song);
    // Beat 5 and a bit, and it is captured on beat 14 and a bit.
    performance.record(0, TAPE, frame(5 * 48 + 7));
    let take = performance.take(&song, q(57, 4)).unwrap();
    // The bar around it begins on beat 4, with the frame that is heard there.
    let whole = (beats(4), beats(12), vec![recording(4 * 48)]);
    assert_eq!(sounds(&take, 0), [whole]);
    assert_eq!(take.track(1), song.track(1));
    assert_eq!(take.clips().len(), song.clips().len() + 1);
    assert_eq!(performance.take(&song, q(5, 1)).unwrap(), song, "not yet");
}

#[test]
fn one_that_was_ended_goes_no_further() {
    let song = even_song(vec![vec![]]);
    let mut performance = Performance::new(&song);
    performance.record(0, TAPE, frame(0));
    performance.end_recording(0, frame(6 * 48));
    // Ending it again changes nothing.
    performance.end_recording(0, frame(9 * 48));
    performance.record(0, TAPE + 1, frame(17 * 48));
    let take = performance.take(&song, q(20, 1)).unwrap();
    let next = Cut {
        sound: TAPE + 1,
        ..recording(16 * 48)
    };
    let expected = [
        (beats(0), beats(8), vec![recording(0)]),
        (beats(16), beats(4), vec![next]),
    ];
    assert_eq!(sounds(&take, 0), expected);
}

#[test]
fn each_pass_of_a_loop_has_its_own_and_the_last_whole_one_is_taken() {
    let song = even_song(vec![vec![]]);
    let looping = Loop::new(q(4, 1), q(8, 1)).unwrap();
    let mut performance = Performance::new(&song).in_loop(looping).unwrap();
    performance.record(0, TAPE, frame(0));
    // It has been to beat 8, and then twice from 4 to 8 and a little more.
    let until = q(33, 2);
    let takes = performance.takes(&song, until).unwrap();
    let of = |take: usize| sounds(&takes[take].song, 0);
    assert_eq!(of(0), [(beats(0), beats(8), vec![recording(0)])]);
    assert_eq!(of(1), [(beats(4), beats(4), vec![recording(8 * 48)])]);
    assert_eq!(of(2), [(beats(4), beats(4), vec![recording(12 * 48)])]);
    let take = performance.take(&song, until).unwrap();
    assert_eq!(sounds(&take, 0), of(2));
}

#[test]
fn each_return_keeps_the_frame_at_its_own_beat() {
    let song = Song::new(crate::steady(48_000, 174), vec![], vec![vec![]]).unwrap();
    let region = Loop::new(beats(0), beats(4)).unwrap();
    let mut live = Performance::new(&song).in_loop(region).unwrap();
    live.record(0, TAPE, frame(0));
    // A bar lasts 1,920,000 / 29 frames. Every 29th return is exact.
    let full = live.capture(&song, beats(256)).unwrap();
    let parts = sounds(&full, 0);
    assert_eq!(parts.len(), 64);
    for (pass, part) in (0..).zip(parts) {
        let from = (i64::from(pass) * 1_920_000 + 28) / 29;
        assert_eq!(part, (beats(4 * pass), beats(4), vec![recording(from)]));
    }
    // One beat into the next pass still selects the 64th bar.
    let last = live.take(&song, beats(257)).unwrap();
    assert_eq!(
        sounds(&last, 0),
        [(beats(0), beats(4), vec![recording(4_171_035)])]
    );
}

#[test]
fn it_takes_the_place_of_the_sound_that_was_there_and_not_of_the_notes() {
    let old = Cut {
        sound: 5,
        ..recording(0)
    };
    let song = even_song(vec![vec![placed(KICK, 0, 12)]]);
    let kick = song.clip(ClipId::new(KICK)).unwrap();
    let both = Clip::new(kick.length(), kick.notes().to_vec()).unwrap();
    let mut clips = song.clips().to_vec();
    clips.push(both.with_cuts(vec![old.clone()]).unwrap());
    let loud = u32::try_from(clips.len() - 1).unwrap();
    let song = Song::new(song.tempo().clone(), clips, vec![vec![placed(loud, 0, 12)]]).unwrap();
    let mut performance = Performance::new(&song);
    performance.record(0, TAPE, frame(4 * 48));
    performance.end_recording(0, frame(8 * 48));
    // A key as well, which was meant for beat 5.
    let now = Latency::ZERO;
    performance.press(0, frame(5 * 48), now, NoteEvent::on(90));
    performance.press(0, frame(6 * 48), now, NoteEvent::off(90));
    let take = performance.take(&song, q(12, 1)).unwrap();
    let there: Vec<_> = take
        .track(0)
        .iter()
        .map(|placed| (placed.at, placed.length))
        .collect();
    assert_eq!(
        there,
        [
            (beats(0), beats(4)),
            (beats(4), beats(4)),
            (beats(8), beats(4))
        ]
    );
    let clip = |at: usize| take.clip(take.track(0)[at].clip).unwrap();
    let expected = [old];
    assert_eq!(clip(0).cuts(), expected);
    assert_eq!(clip(2).cuts(), expected);
    assert_eq!(
        clip(1)
            .cuts()
            .iter()
            .map(|cut| cut.sound)
            .collect::<Vec<_>>(),
        [TAPE]
    );
    let keys = |key: u8| {
        clip(1)
            .notes()
            .iter()
            .filter(move |note| note.key == key)
            .count()
    };
    // The kick goes on, once every beat.
    assert_eq!((keys(36), keys(90)), (4, 1));
}

#[test]
fn it_changes_nothing_of_what_is_played() {
    let song = even_song(vec![vec![placed(KICK, 0, 8)]]);
    let mut performance = Performance::new(&song);
    let plain = crate::played(&mut performance.clone(), &song, 0, 400);
    performance.record(0, TAPE, frame(0));
    assert_eq!(crate::played(&mut performance, &song, 0, 400), plain);
    assert_eq!(
        performance.without_hands().take(&song, q(8, 1)).unwrap(),
        song
    );
}

#[test]
fn a_switch_keeps_every_input_and_no_part_of_an_unplugged_gap() {
    let song = even_song(vec![vec![]]);
    let mut performance = Performance::new(&song);
    performance.record(0, TAPE, frame(0));
    performance.record(0, TAPE + 1, frame(37));
    performance.end_recording(0, frame(86));
    performance.record(0, TAPE + 2, frame(141));
    let take = performance.take(&song, beats(6)).unwrap();
    let second = Cut {
        sound: TAPE + 1,
        at: q(37, 48),
        length: Some(q(49, 48)),
        ..recording(37)
    };
    let last = Cut {
        sound: TAPE + 2,
        at: q(141, 48),
        ..recording(141)
    };
    let clip = (beats(0), beats(8), vec![recording(0), second, last]);
    assert_eq!(sounds(&take, 0), [clip]);
}

#[test]
fn changing_the_input_midway_through_a_later_pass_does_not_replace_its_first_half() {
    let song = even_song(vec![vec![]]);
    let region = Loop::new(beats(0), beats(4)).unwrap();
    let mut live = Performance::new(&song).in_loop(region).unwrap();
    live.record(0, TAPE, frame(0));
    live.record(0, TAPE + 1, frame(6 * 48));
    // An empty recording on the switch frame contributes nothing.
    live.record(0, TAPE + 2, frame(6 * 48));
    let until = beats(9);
    let passes = live.takes(&song, until).unwrap();
    assert_eq!(
        sounds(&passes[0].song, 0),
        [(beats(0), beats(4), vec![recording(0)])]
    );
    let second = Cut {
        sound: TAPE + 2,
        at: beats(2),
        ..recording(6 * 48)
    };
    let expected = [(beats(0), beats(4), vec![recording(4 * 48), second])];
    assert_eq!(sounds(&passes[1].song, 0), expected);
    assert_eq!(sounds(&live.take(&song, until).unwrap(), 0), expected);
}

#[test]
fn padding_a_late_start_to_a_bar_cannot_record_an_unheard_pass() {
    let song = even_song(vec![vec![]]);
    let region = Loop::new(beats(0), beats(1)).unwrap();
    let mut live = Performance::new(&song).in_loop(region).unwrap();
    live.record(0, TAPE, frame(108));
    let until = q(11, 4);
    let passes = live.takes(&song, until).unwrap();
    assert_eq!(passes[0].song, song);
    assert_eq!(passes[1].song, song);
    let expected = [(beats(0), q(3, 4), vec![recording(96)])];
    assert_eq!(sounds(&passes[2].song, 0), expected);
    assert_eq!(sounds(&live.take(&song, until).unwrap(), 0), expected);
}

#[test]
fn two_dry_punches_keep_the_held_chord_and_all_three_pieces_of_the_file() {
    let held = |at, length, key| model::Note {
        at: beats(at),
        length: beats(length),
        key,
        ..model::Note::default()
    };
    // Each of the three notes reaches across another boundary.
    let notes = vec![held(2, 5, 48), held(6, 8, 52), held(13, 4, 55)];
    let old = Cut {
        sound: 9,
        ..recording(0)
    };
    let clip = Clip::new(beats(20), notes.clone())
        .unwrap()
        .with_cuts(vec![old])
        .unwrap();
    let clock = even_song(vec![vec![]]);
    let song = Song::new(
        clock.tempo().clone(),
        vec![clip],
        vec![vec![placed(0, 0, 20)]],
    )
    .unwrap();
    let mut live = Performance::new(&song);
    for (file, at) in [(TAPE, 5), (TAPE + 1, 13)] {
        live.record(0, file, frame(at * 48));
        live.end_recording(0, frame((at + 1) * 48));
    }
    let part = |at, file, from, offset| Cut {
        at: beats(at),
        sound: file,
        from,
        length: Some(beats(4)),
        offset: beats(offset),
        ..Cut::default()
    };
    for take in [
        live.take(&song, beats(20)).unwrap(),
        live.capture(&song, beats(20)).unwrap(),
    ] {
        assert_eq!(take.track(0).len(), 1);
        let written = take.clip(take.track(0)[0].clip).unwrap();
        assert_eq!(written.notes(), notes);
        assert_eq!(
            written.cuts(),
            [
                part(0, 9, 0, 0),
                part(4, TAPE, 192, 0),
                part(8, 9, 0, 8),
                part(12, TAPE + 1, 576, 0),
                part(16, 9, 0, 16)
            ]
        );
    }
}

#[test]
fn a_second_punch_keeps_the_earlier_overlap_and_the_tail_of_the_old_placement() {
    let held = model::Note {
        at: beats(3),
        length: beats(10),
        key: 60,
        ..model::Note::default()
    };
    let source = model::FileSource {
        frame: 63,
        fields: Some("original".into()),
        window: None,
        crossfade: None,
    };
    let old = Cut {
        sound: 9,
        ..recording(63)
    };
    let clip = Clip::new(beats(20), vec![held])
        .unwrap()
        .with_note_fields([((held.key, held.at), "held".into())].into())
        .with_sources(vec![(old.clone(), Some(source.clone()))])
        .unwrap();
    let middle = Placement {
        offset: beats(1),
        ..placed(0, 4, 16)
    };
    let track = vec![placed(0, 0, 4), middle, placed(0, 20, 4)];
    let song = Song::new(crate::steady(96, 120), vec![clip], vec![track]).unwrap();
    let mut live = Performance::new(&song);
    // The note sounds from 6 to 16. It pulls both punches into the same
    // placement, with a piece of the old sound on either side.
    for (sound, at) in [(TAPE, 9), (TAPE + 1, 13)] {
        live.record(0, sound, frame(at * 48));
        live.end_recording(0, frame((at + 1) * 48));
    }
    let take = live.take(&song, beats(24)).unwrap();
    let track = take.track(0);
    assert_eq!(track.len(), 4);
    assert_eq!(track[0], placed(0, 0, 4));
    assert_eq!(
        (track[1].at, track[1].length, track[1].offset),
        (beats(4), beats(12), beats(0))
    );
    assert_eq!(
        track[2],
        Placement {
            offset: beats(13),
            ..placed(0, 16, 4)
        }
    );
    assert_eq!(track[3], placed(0, 20, 4));
    let both = take.clip(track[1].clip).unwrap();
    let shifted = model::Note {
        at: beats(2),
        ..held
    };
    assert_eq!(both.notes(), [shifted]);
    assert_eq!(both.note_fields(&shifted).map(AsRef::as_ref), Some("held"));
    assert_eq!(both.file_source(0), Some(&source));
    assert_eq!(
        both.cuts(),
        [
            Cut {
                offset: beats(1),
                length: Some(beats(4)),
                ..old
            },
            Cut {
                at: beats(4),
                length: Some(beats(4)),
                ..recording(384)
            },
            Cut {
                sound: TAPE + 1,
                at: beats(8),
                ..recording(576)
            },
        ]
    );
}

#[test]
fn a_recording_cannot_force_an_unbounded_number_of_note_turns_into_one_take() {
    let length = q(1, 64);
    let clip = Clip::new(
        length,
        vec![model::Note {
            length,
            key: 60,
            ..model::Note::default()
        }],
    )
    .unwrap();
    let clock = even_song(vec![vec![]]);
    let song = Song::new(
        clock.tempo().clone(),
        vec![clip],
        vec![vec![placed(0, 0, 1028)]],
    )
    .unwrap();
    let mut live = Performance::new(&song);
    live.record(0, TAPE, frame(0));
    let refusal = live.capture(&song, beats(1028)).err();
    assert!(refusal.is_some(), "more than 65,536 repetitions");
}

#[test]
fn one_key_holds_the_same_clip_across_six_recorded_passes() {
    let held = model::Note {
        key: 60,
        length: beats(32),
        ..model::Note::default()
    };
    let old = Cut {
        sound: 9,
        ..recording(63)
    };
    let source = model::FileSource {
        frame: 63,
        fields: Some("original".into()),
        window: None,
        crossfade: None,
    };
    let clip = Clip::new(beats(32), vec![held])
        .unwrap()
        .with_note_fields([((held.key, held.at), "held".into())].into())
        .with_sources(vec![(old.clone(), Some(source.clone()))])
        .unwrap();
    let song = Song::new(crate::steady(96, 120), vec![clip], vec![vec![], vec![]]).unwrap();
    let region = Loop::new(beats(0), beats(4)).unwrap();
    let mut live = Performance::new(&song).in_loop(region).unwrap();
    let scene = model::Scene(vec![crate::launch(0), model::Action::Leave]);
    live.commit(&song, &scene, beats(0)).unwrap();
    live.record(0, TAPE, frame(5 * 48));
    live.end_recording(0, frame(25 * 48));
    live.record(1, TAPE + 1, frame(0));
    // The first and last bars are still the old file. Each punch has
    // its own exact file frame and ends where the next one begins.
    let mut cuts = vec![Cut {
        length: Some(beats(4)),
        ..old.clone()
    }];
    for bar in 1..7 {
        cuts.push(Cut {
            at: beats(4 * bar),
            length: Some(beats(4)),
            ..recording(192 * i64::from(bar))
        });
    }
    cuts.push(Cut {
        at: beats(28),
        offset: beats(28),
        length: Some(beats(4)),
        ..old
    });
    let check = |take: &Song, pass: u32| {
        assert_eq!(take.clips().len(), 3);
        assert_eq!(
            take.track(0),
            [Placement {
                offset: beats(4 * pass),
                ..placed(1, 0, 4)
            }]
        );
        assert_eq!(take.track(1), [placed(2, 0, 4)]);
        let written = &take.clips()[1];
        assert_eq!(written.notes(), [held]);
        assert_eq!(written.note_fields(&held).map(AsRef::as_ref), Some("held"));
        assert_eq!(written.cuts(), cuts);
        assert_eq!(written.file_source(0), Some(&source));
        assert_eq!(written.file_source(7), Some(&source));
        assert_eq!(
            take.clips()[2].cuts(),
            [Cut {
                sound: TAPE + 1,
                ..recording(192 * i64::from(pass))
            }]
        );
    };
    let passes = live.takes(&song, beats(32)).unwrap();
    assert_eq!(passes.len(), 8);
    for (pass, version) in (0..).zip(passes) {
        check(&version.song, pass);
    }
    check(&live.take(&song, beats(32)).unwrap(), 7);
    let full = live.capture(&song, beats(32)).unwrap();
    assert_eq!(full.track(0), [placed(6, 0, 32)]);
    assert_eq!(full.track(1)[0], placed(7, 0, 4));
    assert_eq!(full.clips()[6].cuts(), cuts);
}

#[test]
fn deleting_a_recording_track_keeps_the_gap_across_a_bar_line() {
    let song = even_song(vec![vec![]]).with_track_ids(vec![19]);
    let absent = even_song(vec![]);
    let mut live = Performance::new(&song);
    live.record(0, TAPE, frame(0));
    // Heard time is earlier than the edit sent to the engine.
    live.end_recording(0, frame(160));
    live.follow(&song, &absent, frame(162)).unwrap();
    live.follow(&absent, &song, frame(314)).unwrap();
    live.record(0, TAPE + 1, frame(312));
    let take = live.take(&song, beats(9)).unwrap();

    let first = Cut {
        length: Some(q(10, 3)),
        ..recording(0)
    };
    // The new input starts 2 1/2 quarters after the second bar line.
    let resumed = Cut {
        sound: TAPE + 1,
        at: q(5, 2),
        ..recording(312)
    };
    assert_eq!(
        sounds(&take, 0),
        [
            (beats(0), beats(4), vec![first]),
            (beats(4), beats(8), vec![resumed]),
        ]
    );
}

/// Enter on beat four with the track six frames late. Keep what
/// played up to frame 186, even though it is in the same bar.
#[test]
fn a_nudged_recording_does_not_erase_an_extra_bar() {
    let old = Cut {
        sound: 5,
        ..recording(0)
    };
    let clip = Clip::new(beats(4), vec![])
        .unwrap()
        .with_cuts(vec![old.clone()])
        .unwrap();
    let song = Song::new(
        crate::steady(96, 120),
        vec![clip],
        vec![vec![placed(0, 0, 4)]],
    )
    .unwrap();
    let mut live = Performance::new(&song);
    live.record_nudged(0, TAPE, frame(192), timing::Nudge::new(6));
    let take = live.take(&song, beats(6)).unwrap();
    assert_eq!(
        sounds(&take, 0),
        [
            (beats(0), q(31, 8), vec![old]),
            (q(31, 8), q(33, 8), vec![recording(192)])
        ]
    );
}

#[test]
fn a_nudged_input_gap_follows_the_recorded_frames() {
    let song = even_song(vec![vec![]]);
    let mut live = Performance::new(&song);
    let late = timing::Nudge::new(6);
    live.record_nudged(0, TAPE, frame(0), late);
    live.end_recording(0, frame(90));
    live.record_nudged(0, TAPE + 1, frame(102), late);
    let take = live.take(&song, beats(3)).unwrap();
    let first = Cut {
        length: Some(q(7, 4)),
        ..recording(6)
    };
    let next = Cut {
        sound: TAPE + 1,
        at: beats(2),
        ..recording(102)
    };
    assert_eq!(sounds(&take, 0), [(beats(0), beats(4), vec![first, next])]);
}

#[test]
fn a_nudged_loop_counts_the_return_on_the_track_and_the_tape_continues() {
    let song = even_song(vec![vec![]]);
    let region = Loop::new(beats(0), beats(4)).unwrap();
    // A return every 192 frames, independent of the audio buffer.
    for (offset, second, third) in [(6, 198, 390), (-6, 186, 378)] {
        let mut live = Performance::new(&song).in_loop(region).unwrap();
        live.record_nudged(0, TAPE, frame(0), timing::Nudge::new(offset));
        let full = live.capture(&song, beats(13)).unwrap();
        let all = sounds(&full, 0);
        for (index, from) in [(1, second), (2, third)] {
            assert_eq!(all[index].2, [recording(from)]);
        }
        let take = live.take(&song, beats(13)).unwrap();
        assert_eq!(
            sounds(&take, 0),
            [(beats(0), beats(4), vec![recording(third)])]
        );
    }
}

/// A singer comes in on the very last frame. On a track six frames
/// early, the note belongs five frames into a pass that never began.
#[test]
fn a_nudged_input_entirely_outside_the_take_cannot_become_an_empty_take() {
    let song = even_song(vec![vec![]]);
    let region = Loop::new(beats(0), beats(2)).unwrap();
    let mut live = Performance::new(&song).in_loop(region).unwrap();
    live.record_nudged(0, TAPE, frame(95), timing::Nudge::new(-6));
    assert_eq!(
        live.take(&song, beats(2)).unwrap_err(),
        model::SongError::OutOfRange
    );
    assert_eq!(
        live.takes(&song, beats(2)).unwrap_err(),
        model::SongError::OutOfRange
    );
    // If the player goes on, the same input can be captured.
    let later = live.take(&song, beats(3)).unwrap();
    assert_eq!(
        sounds(&later, 0),
        [(beats(0), beats(1), vec![recording(90)])]
    );

    let mut late = Performance::new(&song);
    late.record_nudged(0, TAPE, frame(0), timing::Nudge::new(6));
    assert_eq!(
        late.take(&song, q(5, 48)).unwrap_err(),
        model::SongError::OutOfRange
    );
}
