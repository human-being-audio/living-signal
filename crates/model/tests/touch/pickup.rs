//! A replacement joins in the middle. Attack order, source, touch
//! and release are all audible even when key numbers agree.

use model::{Clip, Note, NoteEvent, Performance, Song};
use touch::{Tuning, Velocity};

use super::{NOW, at, long, off, on, placed, play, q, song};

fn one() -> Song {
    song(vec![long()], vec![vec![placed(0, 0, 8)]])
}

fn join(song: &Song, live: &Performance, start: i64, end: i64) -> Vec<(i64, NoteEvent)> {
    let mut part = live.picked_up(&[at(start)], &[]);
    play(&mut part, song, end)
}

#[test]
fn a_song_release_cancels_the_hand_before_a_replacement_joins() {
    let song = one();
    for scheduled in [0, 60, 400] {
        let mut live = Performance::new(&song);
        play(&mut live, &song, scheduled);
        live.press(0, at(80), NOW, on(50, 22_000, 123));
        for start in [350, 351, 399] {
            assert_eq!(
                join(&song, &live, start, 400),
                [],
                "start {start}, queued until {scheduled}"
            );
        }
        assert_eq!(
            join(&song, &live, 240, 400),
            [(240, on(50, 22_000, 123)), (350, off(50, 7))]
        );
    }
}

#[test]
fn a_hand_release_also_cancels_a_written_note() {
    let song = one();
    let mut live = Performance::new(&song);
    live.press(0, at(10), NOW, on(50, 33_333, 9));
    live.press(0, at(80), NOW, off(50, 13));
    assert_eq!(join(&song, &live, 90, 200), []);
    assert_eq!(
        join(&song, &live, 70, 90),
        [(70, on(50, 60_000, 1 << 20)), (80, off(50, 13))]
    );
}

#[test]
fn a_new_press_on_the_release_frame_still_sounds() {
    let song = one();
    let mut live = Performance::new(&song);
    live.press(0, at(350), NOW, on(50, 33_333, 9));
    assert_eq!(join(&song, &live, 350, 380), [(350, on(50, 33_333, 9))]);
    assert_eq!(join(&song, &live, 360, 380), [(360, on(50, 33_333, 9))]);
}

#[test]
fn a_song_note_after_a_hand_and_one_before_it_keep_their_places() {
    let written = |key, beat| Note {
        key,
        at: q(beat, 1),
        length: q(3, 1),
        velocity: Velocity::new(43_210),
        tuning: Tuning::new(-7),
        ..Note::default()
    };
    let chord = Clip::new(q(8, 1), vec![written(76, 1), written(48, 2)]).expect("a chord");
    let song = song(vec![chord], vec![vec![placed(0, 0, 8)]]);
    let mut live = Performance::new(&song);
    live.press(0, at(75), NOW, on(64, 33_333, 9));
    let mut part = live.picked_up(&[at(150)], &[]);
    let (heard, hands) = part.play_with_hands(&song, 0, at(170)).unwrap();
    assert_eq!(
        heard.notes,
        [
            (at(150), on(76, 43_210, -7)),
            (at(150), on(64, 33_333, 9)),
            (at(150), on(48, 43_210, -7))
        ]
    );
    assert_eq!(hands, [1]);
}

#[test]
fn a_switch_ends_the_hand_that_was_sharing_that_key() {
    use model::{Action, Scene};
    let song = one();
    let mut live = Performance::new(&song);
    live.commit(&song, &Scene(vec![Action::Stop]), q(2, 1))
        .unwrap();
    live.press(0, at(80), NOW, on(50, 10_000, 9));
    assert_eq!(join(&song, &live, 130, 200), []);
    live.press(0, at(120), NOW, on(50, 22_000, 9));
    assert_eq!(join(&song, &live, 130, 200), [(130, on(50, 22_000, 9))]);
}

#[test]
fn the_early_release_of_a_short_tap_also_ends_the_other_strike() {
    let song = super::close_pair();
    let live = Performance::new(&song);
    for start in [51, 52, 75, 99] {
        assert_eq!(
            join(&song, &live, start, 100),
            [],
            "a release at 51, join at {start}"
        );
    }
}

/// Each complete pass has a release. At the return the hand has
/// only just begun or another release has already cancelled it.
#[test]
fn a_held_key_is_cancelled_on_the_pass_that_releases_it() {
    let song = one();
    let region = timing::Loop::new(q(0, 1), q(8, 1)).unwrap();
    for pass in [0, 1, 2, 43] {
        let mut live = Performance::new(&song).in_loop(region).unwrap();
        let start = 400 * pass;
        live.press(0, at(start + 340), NOW, on(50, 20_001, -12));
        assert_eq!(
            join(&song, &live, start + 345, start + 349),
            [(start + 345, on(50, 20_001, -12))]
        );
        assert_eq!(join(&song, &live, start + 380, start + 400), []);
        assert_eq!(
            join(&song, &live, start + 400 * 5 + 360, start + 400 * 5 + 399),
            []
        );
    }
}

#[test]
fn replacing_an_instrument_after_a_launcher_release_does_not_restrike_the_hand() {
    use model::{Action, ClipId, Scene};
    let song = one();
    let mut live = Performance::new(&song);
    live.commit(&song, &Scene(vec![Action::Launch(ClipId::new(0))]), q(0, 1))
        .unwrap();
    live.press(0, at(120), NOW, on(50, 32_222, 0));
    assert_eq!(join(&song, &live, 1_580, 1_600), []);
    live.press(0, at(1_580), NOW, on(50, 55_000, 5));
    assert_eq!(
        join(&song, &live, 1_590, 1_600),
        [(1_590, on(50, 55_000, 5))]
    );
}

/// A one-key instrument stepped by hand. No scheduling or take
/// builder supplies the expected order or sounding velocity.
#[test]
fn every_handover_inside_a_voice_shared_by_a_clip_and_a_hand() {
    let phrases = [(2, 6), (7, 9), (11, 14)];
    let notes = phrases
        .iter()
        .map(|&(start, end)| Note {
            at: q(start, 24_000),
            length: q(end - start, 24_000),
            key: 60,
            velocity: Velocity::new(30_000),
            ..Note::default()
        })
        .collect();
    let clip = Clip::new(q(4, 1), notes).expect("three taps");
    let song = Song::new(
        super::steady(48_000, 120),
        vec![clip],
        vec![vec![placed(0, 0, 4)]],
    )
    .expect("one track");
    for velocity in [15_000, 45_000] {
        for down in 0..15 {
            for up in down + 1..=16 {
                let mut live = Performance::new(&song);
                live.press(0, at(down), NOW, on(60, velocity, 0));
                live.press(0, at(up), NOW, off(60, 0));
                let mut expected = [None; 17];
                let mut state = None;
                for (frame, slot) in (0..).zip(&mut expected) {
                    if frame == up || phrases.iter().any(|p| frame == p.1) {
                        state = None;
                    }
                    let clip = phrases.iter().any(|p| frame == p.0);
                    if clip {
                        state = Some(30_000);
                    }
                    if frame == down && (!clip || velocity > 30_000) {
                        state = Some(velocity);
                    }
                    *slot = state;
                }
                for cut in 0..17 {
                    let mut told = join(&song, &live, cut, 17).into_iter().peekable();
                    let mut heard = None;
                    for (frame, &wanted) in
                        (0..).zip(&expected).skip_while(|(frame, _)| *frame < cut)
                    {
                        while let Some((_, event)) = told.next_if(|(start, _)| *start == frame) {
                            heard = match event {
                                NoteEvent::On { velocity, .. } => Some(velocity.get()),
                                NoteEvent::Off { .. } => None,
                            };
                        }
                        assert_eq!(
                            heard, wanted,
                            "{down}..{up}, {velocity}, join {cut}, frame {frame}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_muted_written_note_still_owes_its_release_to_the_next_hand() {
    let song = one();
    let mut live = Performance::new(&song);
    for (frame, event) in [
        (10, on(50, 22_222, 0)),
        (80, off(50, 7)),
        (90, on(50, 44_444, 3)),
        (380, off(50, 9)),
    ] {
        live.press(0, at(frame), NOW, event);
    }
    for cut in [85, 90, 95] {
        assert_eq!(
            join(&song, &live, cut, 370),
            [(cut.max(90), on(50, 44_444, 3)), (350, off(50, 7))],
            "join {cut}"
        );
    }
}

#[test]
fn an_intro_release_at_the_left_edge_of_a_loop_is_not_repeated() {
    let song = one();
    let region = timing::Loop::new(q(7, 1), q(8, 1)).unwrap();
    let stroke = on(50, 21_000, 16);
    for start in [349, 350, 351] {
        let mut live = Performance::new(&song).in_loop(region).unwrap();
        live.press(0, at(start), NOW, stroke);
        // This key ends on 350, exactly where the repeated slice begins.
        let expected = (start >= 350).then_some((10_000, stroke));
        assert!(join(&song, &live, 10_000, 10_016).into_iter().eq(expected));
    }
}

#[test]
fn stop_launch_and_return_each_keep_their_own_releases() {
    use model::{Action, ClipId, Scene};
    let quiet = Clip::new(q(4, 1), vec![]).unwrap();
    let song = song(vec![long(), quiet], vec![vec![placed(0, 0, 8)]]);
    let region = timing::Loop::new(q(0, 1), q(4, 1)).unwrap();
    let stroke = on(50, 21_000, 16);
    for action in [Action::Stop, Action::Launch(ClipId::new(1))] {
        for start in [99, 100, 101] {
            let mut live = Performance::new(&song).in_loop(region).unwrap();
            live.commit(&song, &Scene(vec![action]), q(2, 1)).unwrap();
            live.commit(&song, &Scene(vec![Action::BackToArrangement]), q(202, 1))
                .unwrap();
            live.commit(&song, &Scene(vec![action]), q(205, 1)).unwrap();
            live.press(0, at(start), NOW, stroke);
            // End at 100. Come back in the middle of the note at
            // 10,100 and release it at the return on 10,200.
            let expected = (start >= 100).then_some((10_000, stroke));
            assert!(join(&song, &live, 10_000, 10_016).into_iter().eq(expected));
            assert_eq!(join(&song, &live, 20_000, 20_016), []);
        }
    }
}

#[test]
fn a_changed_loop_keeps_the_release_in_its_first_partial_pass() {
    use timing::{Curve, Loop, TempoMap, TempoPoint};
    let song = one();
    let point = |beat, bpm| TempoPoint {
        at: q(beat, 1),
        speed: q(bpm, 1),
        curve: Curve::Hold,
    };
    let tempo = TempoMap::new(100, vec![point(0, 120), point(6, 240)]).unwrap();
    let region = Loop::new(q(0, 1), q(4, 1)).unwrap();
    let stroke = on(50, 19_000, 18);
    for start in [724, 725, 726] {
        let mut live = Performance::new(&song).in_loop(region).unwrap();
        // At frame 500 we are two beats into pass 2. Keep playing to
        // beat 8. After beat 6 a beat takes 25 frames. The key ends
        // at 500 + 4*50 + 25 and never plays in the new loop [7,8).
        live.change_loop(at(500), Loop::new(q(7, 1), q(8, 1)))
            .unwrap();
        live.change_tempo(at(500), &tempo).unwrap();
        live.press(0, at(start), NOW, stroke);
        let expected = (start >= 725).then_some((10_000, stroke));
        assert!(join(&song, &live, 10_000, 10_016).into_iter().eq(expected));
    }
}

#[test]
fn a_slipped_placement_can_release_a_key_after_the_clip_wraps() {
    let note = Note {
        key: 50,
        at: q(1, 1),
        length: q(1, 2),
        ..Note::default()
    };
    let clip = Clip::new(q(8, 1), vec![note]).unwrap();
    let part = model::Placement {
        offset: q(3, 1),
        ..placed(0, 0, 8)
    };
    let song = song(vec![clip], vec![vec![part]]);
    let region = timing::Loop::new(q(4, 1), q(8, 1)).unwrap();
    let mut live = Performance::new(&song).in_loop(region).unwrap();
    // The clip plays beats 7 to 8, then 0 to 3. The previous release
    // is on 9,925, well before the return at 10,000.
    live.press(0, at(9_001), NOW, on(50, 21_000, 0));
    assert_eq!(join(&song, &live, 10_020, 10_036), []);
}

#[test]
fn a_tap_missing_this_pass_can_still_have_released_the_hand() {
    // A pass lasts 50.5 frames. The last tap lands on 50..51, misses
    // the next pass, lands on 151..152 and misses again.
    let length = q(101, 100);
    let note = Note {
        key: 50,
        at: q(1, 1),
        length: q(1, 200),
        ..Note::default()
    };
    let clip = Clip::new(length, vec![note]).unwrap();
    let song = song(vec![clip], vec![vec![placed(0, 0, 2)]]);
    let region = timing::Loop::new(q(0, 1), length).unwrap();
    let mut live = Performance::new(&song).in_loop(region).unwrap();
    live.press(0, at(110), NOW, on(50, 21_000, 0));
    assert_eq!(join(&song, &live, 220, 236), []);
}

/// Step each quarter of an eight-beat clip by hand. A release can
/// come from the note, the clip ending or the loop returning.
#[test]
fn every_beat_aligned_slip_and_loop_keeps_the_last_release() {
    const BEAT: i64 = 24_000;
    let tempo = super::steady(48_000, 120);
    let mut checked = 0;
    for left in 0..8 {
        for right in left + 1..=8 {
            let note = Note {
                key: 50,
                at: q(left, 1),
                length: q(right - left, 1),
                ..Note::default()
            };
            let clip = Clip::new(q(8, 1), vec![note]).unwrap();
            for offset in 0..8 {
                let part = model::Placement {
                    offset: q(offset, 1),
                    ..placed(0, 0, 8)
                };
                let song = Song::new(tempo.clone(), vec![clip.clone()], vec![vec![part]]).unwrap();
                for start in 0..8 {
                    for end in start + 1..=8 {
                        let size = end - start;
                        let position = |beat| {
                            if beat < end {
                                beat
                            } else {
                                start + (beat - end) % size
                            }
                        };
                        let within = |beat| (position(beat) + offset) % 8;
                        let active = |beat| (left..right).contains(&within(beat));
                        let mut turn = end + 8 * size..end + 9 * size;
                        let Some(quiet) = turn.find(|&beat| !active(beat)) else {
                            continue;
                        };
                        let mut released = 0;
                        for beat in 1..=quiet {
                            let seam = beat >= end && position(beat) == start;
                            if active(beat - 1) && (seam || within(beat) == 0 || !active(beat)) {
                                released = beat * BEAT;
                            }
                        }
                        let joining = quiet * BEAT + 3_000;
                        let region = timing::Loop::new(q(start, 1), q(end, 1)).unwrap();
                        let strikes = [
                            1,
                            joining - 48_000,
                            joining - 1,
                            (released - 1).max(1),
                            released.max(1),
                            released + 1,
                        ];
                        for strike in strikes {
                            let mut live = Performance::new(&song).in_loop(region).unwrap();
                            live.press(0, at(0), NOW, NoteEvent::on(71));
                            live.press(0, at(strike), NOW, NoteEvent::on(50));
                            let mut want = vec![(joining, NoteEvent::on(71))];
                            if released <= strike {
                                want.push((joining, NoteEvent::on(50)));
                            }
                            assert_eq!(
                                join(&song, &live, joining, joining + 256),
                                want,
                                "note {left}..{right}, slip {offset}, loop {start}..{end}, strike {strike}"
                            );
                            checked += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked, 48_636);
}
