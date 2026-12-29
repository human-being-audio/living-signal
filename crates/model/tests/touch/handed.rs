//! What another instrument would have been told before a song edit.

use super::{
    Clip, Latency, NOW, NoteEvent, Performance, Song, at, long, off, on, placed, play, q, song,
};

fn parts() -> (Song, Song) {
    let make = |clip| song(vec![clip], vec![vec![placed(0, 0, 16)]]);
    (
        make(long()),
        make(Clip::new(q(8, 1), vec![]).expect("empty")),
    )
}

fn join(live: &Performance, song: &Song, start: i64, end: i64) -> Vec<(i64, NoteEvent)> {
    play(&mut live.picked_up(&[at(start)], &[]), song, end)
}

const SONG: NoteEvent = on(50, 60_000, 1 << 20);
const HAND: NoteEvent = on(50, 22_000, 123);

#[test]
fn an_attack_drawn_in_the_past_waits_until_the_next_turn() {
    let (new, empty) = parts();
    let mut live = Performance::new(&empty);
    assert_eq!(play(&mut live, &empty, 100), []);
    live.follow(&empty, &new, at(100)).expect("draw");
    for start in [0, 49, 50, 51, 97, 100, 300, 350, 351] {
        assert_eq!(join(&live, &new, start, 500), [(450, SONG)], "join {start}");
    }
    assert_eq!(play(&mut live, &new, 500), [(450, SONG)]);
}

#[test]
fn removing_a_sounding_note_keeps_its_actual_release_in_the_history() {
    let (with, empty) = parts();
    let mut live = Performance::new(&with);
    assert_eq!(play(&mut live, &with, 150), [(50, SONG)]);
    live.follow(&with, &empty, at(150)).expect("erase");
    assert_eq!(play(&mut live, &empty, 220), [(150, off(50, 0))]);
    for start in [0, 50, 51, 140, 149] {
        assert_eq!(
            join(&live, &empty, start, 400),
            [(50.max(start), SONG), (150, off(50, 0))]
        );
    }
    for start in [150, 151, 200, 220] {
        assert_eq!(join(&live, &empty, start, 400), []);
    }
}

#[test]
fn a_hand_that_was_released_stays_up_if_its_clip_changes() {
    let (with, empty) = parts();
    for scheduled in [0, 200, 400] {
        let mut live = Performance::new(&with);
        play(&mut live, &with, scheduled);
        live.press(0, at(90), Latency::new(10), HAND);
        play(&mut live, &with, 400);
        live.follow(&with, &empty, at(400)).expect("erase");
        assert_eq!(
            join(&live, &empty, 175, 500),
            [(175, HAND), (350, off(50, 7))]
        );
        for start in [350, 351, 399, 400, 401, 500] {
            assert_eq!(
                join(&live, &empty, start, 600),
                [],
                "{start} after queuing {scheduled}"
            );
        }
        live.press(0, at(510), NOW, HAND);
        live.press(0, at(525), NOW, off(50, 19));
        let take = live.capture(&empty, q(12, 1)).expect("the hand");
        let replay = play(&mut Performance::new(&take), &take, 600);
        assert_eq!(
            replay,
            [
                (80, HAND),
                (350, off(50, 7)),
                (510, HAND),
                (525, off(50, 19))
            ]
        );
    }
}

#[test]
fn a_new_past_release_cannot_silence_a_finger_the_song_never_touched() {
    let (with, empty) = parts();
    let mut live = Performance::new(&empty);
    live.press(0, at(90), NOW, HAND);
    play(&mut live, &empty, 400);
    live.follow(&empty, &with, at(400)).expect("draw");
    for start in [10, 100, 300, 350, 375, 400, 425] {
        assert_eq!(
            join(&live, &with, start, 500),
            [(start.max(90), HAND), (450, SONG)]
        );
    }
}

#[test]
fn the_physical_release_can_still_end_a_later_written_strike() {
    let (with, _) = parts();
    let later = song(vec![long()], vec![vec![placed(0, 8, 8)]]);
    let mut live = Performance::new(&with);
    live.press(0, at(100), NOW, HAND);
    play(&mut live, &with, 400);
    live.follow(&with, &later, at(400))
        .expect("erase the first turn");
    live.press(0, at(500), NOW, off(50, 13));
    assert_eq!(
        play(&mut live, &later, 600),
        [(450, SONG), (500, off(50, 13))]
    );
    let take = live.capture(&later, q(16, 1)).expect("the hand");
    assert_eq!(
        play(&mut Performance::new(&take), &take, 800),
        [
            (100, HAND),
            (350, off(50, 7)),
            (450, SONG),
            (500, off(50, 13))
        ]
    );
}

#[test]
fn a_second_finger_on_the_release_frame_waits_for_its_own_release() {
    let (with, empty) = parts();
    for scheduled in [0, 350, 400] {
        let mut live = Performance::new(&with);
        play(&mut live, &with, scheduled);
        live.press(0, at(100), NOW, HAND);
        live.press(0, at(350), NOW, on(50, 8_000, 40));
        play(&mut live, &with, 400);
        live.follow(&with, &empty, at(400)).expect("erase");
        live.press(0, at(420), NOW, off(50, 11));
        assert_eq!(
            join(&live, &empty, 405, 450),
            [(405, on(50, 8_000, 40)), (420, off(50, 11))]
        );
        let take = live.capture(&empty, q(10, 1)).expect("the hand");
        assert_eq!(
            play(&mut Performance::new(&take), &take, 500),
            [
                (100, HAND),
                (350, off(50, 7)),
                (350, on(50, 8_000, 40)),
                (420, off(50, 11))
            ]
        );
    }
}

#[test]
fn two_attacks_still_come_in_strike_order_when_the_higher_key_was_first() {
    let mut higher = long().notes()[0];
    higher.key = 80;
    higher.at = q(0, 1);
    let active = Clip::new(q(8, 1), vec![higher, long().notes()[0]]).expect("two pitches");
    let before = song(vec![active], vec![vec![placed(0, 0, 8)]]);
    let mut live = Performance::new(&before);
    play(&mut live, &before, 200);
    let later = parts().1;
    live.follow(&before, &later, at(200)).expect("erase both");
    assert_eq!(
        join(&live, &later, 125, 175),
        [(125, on(80, 60_000, 1 << 20)), (125, SONG)]
    );
}

#[test]
fn a_long_edited_performance_keeps_the_hands_and_refuses_to_guess_a_missing_history() {
    // 32,770 turns of the same key. Older than 65,536 written events,
    // the first two turns no longer fit in the replacement's history.
    let (_, empty) = parts();
    let sustained = song(vec![long()], vec![vec![placed(0, 0, 8 * 32_770)]]);
    let mut live = Performance::new(&sustained);
    live.press(0, at(100), NOW, HAND);
    live.press(0, at(110), NOW, on(60, 18_000, 0));
    let end = 400 * 32_770;
    for until in (4000..=end).step_by(4000) {
        play(&mut live, &sustained, until);
    }
    live.follow(&sustained, &empty, at(end)).expect("erase");
    assert_eq!(
        join(&live, &empty, end - 300, end + 1),
        [
            (end - 300, on(60, 18_000, 0)),
            (end - 300, SONG),
            (end - 50, off(50, 7))
        ]
    );
    assert_eq!(
        join(&live, &empty, end, end + 10),
        [(end, on(60, 18_000, 0))]
    );
    let mut too_far = live.picked_up(&[at(0)], &[]);
    assert_eq!(too_far.play(&empty, 0, at(100)), Err(timing::OutOfRange));
    assert_eq!(live.played_to(0), at(end));
    let capture = live.capture(&empty, q(12, 1)).expect("early take");
    let held = play(&mut Performance::new(&capture), &capture, 400);
    assert_eq!(
        held,
        [(100, HAND), (110, on(60, 18_000, 0)), (350, off(50, 7))]
    );
}

#[test]
fn changing_the_score_never_changes_what_was_already_handed_over() {
    // One key. A hand before or after the attack. The edit comes on
    // each side of both edges, including the edge itself.
    let (with, empty) = parts();
    for (before, after, deleting) in [(&with, &empty, true), (&empty, &with, false)] {
        for cut in [0, 49, 50, 51, 100, 349, 350, 351, 399] {
            for press in [10, 55, 99, 340, 352] {
                for release in [None, Some(372)] {
                    let mut live = Performance::new(before);
                    live.press(0, at(press), NOW, HAND);
                    let mut sent = vec![(press, HAND)];
                    if let Some(up) = release {
                        live.press(0, at(up), NOW, off(50, 17));
                        sent.push((up, off(50, 17)));
                    }
                    if deleting == (cut > 50) {
                        sent.push((50, SONG));
                        let up = if deleting && cut <= 350 {
                            (cut, off(50, 0))
                        } else {
                            (350, off(50, 7))
                        };
                        sent.push(up);
                    }
                    sent.sort_unstable();
                    let mut heard = play(&mut live, before, cut);
                    live.follow(before, after, at(cut)).expect("one edit");
                    heard.extend(play(&mut live, after, 400));
                    assert_eq!(heard, sent, "at {cut}");
                    for start in [
                        0, 10, 49, 50, 51, 54, 55, 90, 99, 100, 101, 339, 340, 349, 350, 351, 352,
                        371, 372, 373, 399, 400,
                    ] {
                        let mut expected = vec![];
                        let here = sent.partition_point(|&(at, _)| at < start);
                        if !sent[here..].iter().any(|&(at, _)| at == start)
                            && let Some(&(_, event @ NoteEvent::On { .. })) = sent[..here].last()
                        {
                            expected.push((start, event));
                        }
                        for &(frame, event) in &sent[here..] {
                            if frame == start && (event == off(50, 0) || event == off(50, 7)) {
                                continue;
                            }
                            expected.push((frame, event));
                        }
                        assert_eq!(
                            join(&live, after, start, 401),
                            expected,
                            "deleting {deleting}, cut {cut}, join {start}, sent {sent:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_second_edit_during_warm_up_applies_at_the_first_unsent_frame() {
    let (with, empty) = parts();
    let mut live = Performance::new(&with);
    assert_eq!(play(&mut live, &with, 300), [(50, SONG)]);
    for progress in [10, 160, 299] {
        for (after, end) in [(&with, (350, off(50, 7))), (&empty, (300, off(50, 0)))] {
            let mut warming = live.picked_up(&[at(0)], &[]);
            let mut heard = play(&mut warming, &with, progress);
            warming.follow(&with, after, at(300)).expect("second edit");
            heard.extend(play(&mut warming, after, 400));
            assert_eq!(heard, [(50, SONG), end], "rendered {progress}");
        }
    }
}

#[test]
fn two_missing_releases_keep_their_places_on_the_same_frame() {
    let mut lower = long().notes()[0];
    lower.release_order = std::num::NonZeroU16::new(2);
    let mut higher = lower;
    higher.key = 70;
    higher.release_order = std::num::NonZeroU16::new(1);
    let clip = Clip::new(q(8, 1), vec![lower, higher]).expect("one chord");
    let with = song(vec![clip], vec![vec![placed(0, 0, 8)]]);
    let empty = parts().1;
    for sent in [0, 400] {
        let mut live = Performance::new(&with);
        play(&mut live, &with, sent);
        live.press(0, at(100), NOW, HAND);
        live.press(0, at(110), NOW, on(70, 11_000, 0));
        play(&mut live, &with, 400);
        live.follow(&with, &empty, at(400))
            .expect("remove the chord");
        let take = live.capture(&empty, q(8, 1)).expect("the hands");
        assert_eq!(
            play(&mut Performance::new(&take), &take, 400),
            [
                (100, HAND),
                (110, on(70, 11_000, 0)),
                (350, off(70, 7)),
                (350, off(50, 7))
            ]
        );
    }
}

fn pair_at_rate() -> (Song, Song) {
    let make = |clip| {
        Song::new(
            super::steady(48_000, 120),
            vec![clip],
            vec![vec![placed(0, 0, 8)]],
        )
        .expect("an eight-beat clip at 48 kHz")
    };
    (
        make(long()),
        make(Clip::new(q(8, 1), vec![]).expect("empty")),
    )
}

// At 120 BPM, the written note starts at frame 24,000 and ends at
// 168,000 with release speed 7. Rewind before the retained history
// while the score can still supply what went missing.
#[test]
fn a_rewind_keeps_both_a_finger_and_the_release_that_ended_it() {
    let (with, empty) = pair_at_rate();
    for (sent, from, edit) in [
        // The release precedes the new instrument's entire history.
        (216_000, 184_000, 222_000),
        // The release has not yet been handed to either instrument.
        (150_000, 137_000, 222_000),
        // The first instrument knows the release. The next is still warming up.
        (181_000, 137_000, 140_000),
    ] {
        let mut live = Performance::new(&with);
        live.press(0, at(42_000), Latency::new(352), HAND);
        play(&mut live, &with, sent);
        live.forget_written_before(at(sent - 1));
        let mut first = live.picked_up(&[at(from)], &[]);
        let mut notes = play(&mut first, &with, edit);
        first.follow(&with, &empty, at(sent.max(edit))).unwrap();
        notes.extend(play(&mut first, &empty, 224_000));
        if from < 168_000 {
            assert_eq!(notes, [(from, HAND), (168_000, off(50, 7))]);
        } else {
            assert_eq!(notes, []);
        }
        assert_eq!(join(&first, &empty, 210_000, 240_000), []);
        let take = first.capture(&empty, q(12, 1)).unwrap();
        let captured = play(&mut Performance::new(&take), &take, 288_000);
        assert_eq!(captured, [(41_648, HAND), (168_000, off(50, 7))]);
    }
}

#[test]
fn a_rebuild_between_edits_can_only_retrace_where_it_knows_the_notes() {
    let (with, empty) = pair_at_rate();
    let mut live = Performance::new(&empty);
    play(&mut live, &empty, 181_000);
    live.forget_written_before(at(160_000));
    let mut first = live.picked_up(&[at(137_000)], &[]);
    assert_eq!(play(&mut first, &empty, 222_000), []);
    first.follow(&empty, &with, at(222_000)).unwrap();
    let mut before = first.picked_up(&[at(0)], &[]);
    assert_eq!(before.play(&with, 0, at(222_000)), Err(timing::OutOfRange));
}

#[test]
fn a_waiting_replacement_cannot_backdate_a_launch_loop_or_tempo() {
    let (with, _) = pair_at_rate();
    let mut live = Performance::new(&with);
    play(&mut live, &with, 181_000);
    for trimmed in [false, true] {
        if trimmed {
            live.forget_written_before(at(160_000));
        }
        let mut first = live.picked_up(&[at(137_000)], &[]);
        assert_eq!(play(&mut first, &with, 140_000), [(137_000, SONG)]);
        let stop = super::Scene(vec![super::Action::Stop]);
        assert_eq!(first.furthest(), at(181_000));
        let change = |beat, speed| timing::TempoPoint {
            at: q(beat, 1),
            speed: q(speed, 1),
            curve: timing::Curve::Hold,
        };
        let faster = super::TempoMap::new(48_000, vec![change(0, 120), change(8, 240)]).unwrap();
        assert_eq!(
            first.change_tempo(at(144_000), &faster),
            Err(model::CannotFollow)
        );
        let region = super::Loop::new(q(2, 1), q(4, 1));
        assert_eq!(
            first.change_loop(at(144_000), region),
            Err(model::SceneError::TooLate)
        );
        assert_eq!(
            first.commit(&with, &stop, q(6, 1)),
            Err(model::SceneError::TooLate),
            "trimmed {trimmed}"
        );
        first.change_tempo(at(181_000), &faster).unwrap();
        let new = Song::new(faster, vec![long()], vec![vec![placed(0, 0, 16)]]).unwrap();
        first.follow(&with, &new, at(181_000)).unwrap();
        assert_eq!(
            play(&mut first, &new, 300_000),
            [
                (168_000, off(50, 7)),
                (204_000, SONG),
                (276_000, off(50, 7))
            ]
        );
    }
}

#[test]
fn forgetting_every_message_still_keeps_the_last_state() {
    let (with, empty) = pair_at_rate();
    for cut in [140_000, 168_000, 168_001] {
        for add in [false, true] {
            let (before, after) = if add {
                (&empty, &with)
            } else {
                (&with, &empty)
            };
            let mut live = Performance::new(before);
            live.press(0, at(42_000), NOW, HAND);
            play(&mut live, before, cut);
            live.forget_written_before(at(cut));
            live.follow(before, after, at(cut)).unwrap();
            let expected = if add { vec![(cut, HAND)] } else { vec![] };
            assert_eq!(
                join(&live, after, cut, 200_000),
                expected,
                "cut={cut}, add={add}"
            );
        }
    }
}

#[test]
fn a_later_entry_needs_the_first_release_without_queueing_every_skipped_turn() {
    let (_, empty) = pair_at_rate();
    let song = Song::new(
        super::steady(48_000, 120),
        vec![long()],
        vec![vec![placed(0, 0, 8 * 40_000)]],
    )
    .unwrap();
    let other = on(61, 29_000, 0);
    let start = 192_000_i64 * 39_999;
    for sent in [256, 43_000] {
        let mut live = Performance::new(&song);
        live.press(0, at(20), NOW, other);
        live.press(0, at(42_000), NOW, HAND);
        play(&mut live, &song, sent);
        for immediate in [true, false] {
            let mut last = live.picked_up(&[at(start)], &[]);
            let mut heard = vec![];
            if !immediate {
                heard.extend(play(&mut last, &song, start + 128));
            }
            last.follow(&song, &empty, at(start + 128)).unwrap();
            heard.extend(play(&mut last, &empty, start + 256));
            assert_eq!(heard, [(start, other)]);
            assert_eq!(
                join(&last, &empty, start + 200, start + 512),
                [(start + 200, other)]
            );
            let take = last.capture(&empty, q(12, 1)).unwrap();
            assert_eq!(
                play(&mut Performance::new(&take), &take, 288_000),
                [(20, other), (42_000, HAND), (168_000, off(50, 7))]
            );
        }
    }
}

#[test]
fn jumping_over_two_releases_keeps_only_the_first_one_after_each_real_press() {
    // The written key is down from 50 to 350 and 450 to 750.
    // A new hand pressed exactly on a release comes after it.
    let (song, empty) = parts();
    for sent in [0, 1, 48, 150, 349, 350, 351, 450, 650, 750] {
        for press in [1, 49, 50, 51, 80, 175, 349, 350, 351, 450, 749, 750, 751] {
            let mut live = Performance::new(&song);
            live.press(0, at(press), NOW, HAND);
            play(&mut live, &song, sent);
            for now in [true, false] {
                let mut jumped = live.picked_up(&[at(800)], &[]);
                let mut heard = vec![];
                if !now {
                    heard.extend(play(&mut jumped, &song, 808));
                }
                jumped.follow(&song, &empty, at(808)).unwrap();
                heard.extend(play(&mut jumped, &empty, 824));
                let expected = (press >= 750).then_some((800, HAND));
                assert!(
                    heard.iter().copied().eq(expected),
                    "sent {sent}, hand {press}, immediate {now}: {heard:?}"
                );
                jumped.press(0, at(850), NOW, off(50, 10));
                let end = match press {
                    ..350 => (350, off(50, 7)),
                    350..750 => (750, off(50, 7)),
                    _ => (850, off(50, 10)),
                };
                let take = jumped.capture(&empty, q(20, 1)).unwrap();
                assert_eq!(
                    play(&mut Performance::new(&take), &take, 900),
                    [(press, HAND), end],
                    "sent {sent}, hand {press}, immediate {now}"
                );
            }
        }
    }
}

#[test]
fn a_jump_past_a_stop_cannot_forget_where_the_written_release_was_cut() {
    use model::{Action, Scene};
    let (song, empty) = parts();
    for press in [99, 100, 101] {
        let mut live = Performance::new(&song);
        live.commit(&song, &Scene(vec![Action::Stop]), q(2, 1))
            .unwrap();
        live.press(0, at(press), NOW, HAND);
        play(&mut live, &song, 64);
        let mut jumped = live.picked_up(&[at(900)], &[]);
        jumped.follow(&song, &empty, at(900)).unwrap();
        let heard = play(&mut jumped, &empty, 928);
        assert!(
            heard
                .iter()
                .copied()
                .eq((press >= 100).then_some((900, HAND))),
            "press {press}: {heard:?}"
        );
        jumped.press(0, at(950), NOW, off(50, 11));
        let end = if press < 100 {
            (100, off(50, 7))
        } else {
            (950, off(50, 11))
        };
        let take = jumped.capture(&empty, q(20, 1)).unwrap();
        assert_eq!(
            play(&mut Performance::new(&take), &take, 1_000),
            [(press, HAND), end]
        );
    }
}

#[test]
fn a_jump_followed_by_an_immediate_edit_cannot_revisit_an_erased_past() {
    let (with, empty) = parts();
    for finger in [false, true] {
        let mut live = Performance::new(&with);
        if finger {
            live.press(0, at(100), NOW, HAND);
        }
        play(&mut live, &with, 210);
        let mut first = live.picked_up(&[at(800)], &[]);
        first.follow(&with, &empty, at(800)).unwrap();
        let mut back = first.picked_up(&[at(80)], &[]);
        assert_eq!(back.play(&empty, 0, at(210)), Err(timing::OutOfRange));
        assert_eq!(first.earliest_history(0), Some(at(800)));
    }
}

#[test]
fn moving_a_waiting_replacement_forward_does_not_shorten_the_old_deadline() {
    let (with, empty) = parts();
    let mut live = Performance::new(&with);
    live.press(0, at(100), NOW, HAND);
    play(&mut live, &with, 400);
    live.forget_written_before(at(399));
    let first = live.picked_up(&[at(70)], &[]);
    let mut second = first.picked_up(&[at(200)], &[]);
    second.follow(&with, &empty, at(200)).unwrap();
    assert_eq!(second.furthest(), at(400));
    assert_eq!(
        play(&mut second, &empty, 500),
        [(200, HAND), (350, off(50, 7))]
    );
}

#[test]
fn a_jump_preserves_repeated_presses_on_both_written_releases() {
    let (song, empty) = parts();
    let middle = on(50, 4_000, 86);
    let last = on(50, 7_000, -88);
    for sent in [0, 90, 95, 349, 350, 351, 750] {
        let mut live = Performance::new(&song);
        live.press(0, at(90), NOW, HAND);
        live.press(0, at(350), NOW, middle);
        live.press(0, at(750), NOW, last);
        live.press(0, at(850), NOW, off(50, 12));
        play(&mut live, &song, sent);
        let mut jumped = live.picked_up(&[at(800)], &[]);
        jumped.follow(&song, &empty, at(800)).unwrap();
        assert_eq!(
            play(&mut jumped, &empty, 900),
            [(800, last), (850, off(50, 12))]
        );
        let take = jumped.capture(&empty, q(20, 1)).unwrap();
        assert_eq!(
            play(&mut Performance::new(&take), &take, 900),
            [
                (90, HAND),
                (350, off(50, 7)),
                (350, middle),
                (750, off(50, 7)),
                (750, last),
                (850, off(50, 12))
            ]
        );
    }
}
